use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ink_model::{Command as Edit, DEFAULT_PAGE, Document, Kind};
use ink_owner::{ExternalChange, Library, Owner, Place, RecoveryOriginal, Reopen};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::*};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Action {
    Autosave,
    ProtectPages,
    ProtectLayers,
    Restore,
    MoveOriginal,
    HoldOriginal,
    ChangeOriginal,
    Discard,
    LoseHistory,
}

pub struct Recovery {
    folder: tempfile::TempDir,
    library: Library,
    checkpoint: Option<Action>,
    lost_history: bool,
    finished: bool,
}

fn io_failure(e: impl std::fmt::Display) -> Failure {
    Failure::assert("recovery-io", e.to_string())
}

pub fn checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    let action: Action =
        serde_json::from_str(&std::env::args().nth(2).ok_or("missing checkpoint action")?)?;
    serde_json::to_writer(fs::File::create_new("board.ink")?, &blank())?;
    let library = Library::at(Path::new("library"))?;
    let owner = library.open(&Place::file(Path::new("board.ink"))?)?;
    owner.set_autosave(matches!(action, Action::Autosave));
    let mut edits = vec![Edit::RenamePage {
        id: DEFAULT_PAGE.into(),
        name: "Recovered".into(),
    }];
    if matches!(action, Action::ProtectLayers) {
        edits.push(create("card", Kind::Rectangle, None));
    }
    owner.apply(batch("editor", 1, 0, edits))?;
    // The parent kills this process at a durable checkpoint. EOF also releases it if the parent exits.
    io::stdin().read_line(&mut String::new())?;
    Ok(())
}

impl Recovery {
    fn disk(&self) -> Result<Document, Failure> {
        serde_json::from_slice(&fs::read(self.folder.path().join("board.ink")).map_err(io_failure)?)
            .map_err(io_failure)
    }

    fn crash(&mut self, action: Action) -> Result<&'static str, Failure> {
        let root = self.folder.path();
        let mut child = Command::new(std::env::current_exe().map_err(io_failure)?)
            .current_dir(root)
            .arg("--checkpoint")
            .arg(serde_json::to_string(&action).unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(io_failure)?;
        let autosave = matches!(action, Action::Autosave);
        let deadline = Instant::now() + Duration::from_secs(12);
        let ready = loop {
            let ready = if autosave {
                self.disk().is_ok_and(|doc| doc.revision == 1)
            } else {
                // Undo history lands last. LoseHistory covers a crash before it.
                fs::read_dir(root.join("library/recovery")).is_ok_and(|entries| {
                    entries
                        .flatten()
                        .any(|e| e.path().extension().is_some_and(|ext| ext == "history"))
                })
            };
            if ready
                || Instant::now() >= deadline
                || child.try_wait().map_err(io_failure)?.is_some()
            {
                break ready;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        let active = self.library.recoveries();
        let stopped = child.kill();
        let status = child.wait().map_err(io_failure)?;
        if !ready {
            return Err(Failure::assert(
                "checkpoint",
                format!("no durable write before exit {status}"),
            ));
        }
        stopped.map_err(io_failure)?;
        expect_eq!("live-copy-hidden", active.map_err(io_failure)?.len(), 0);
        let copies = self.library.recoveries().map_err(io_failure)?;
        self.checkpoint = Some(action);
        if autosave {
            expect_eq!("autosave-copy", copies.len(), 0);
            let owner = self
                .library
                .open(&Place::File(root.join("board.ink")))
                .map_err(io_failure)?;
            expect_eq!(
                "autosaved-page",
                owner.snapshot().document.pages[0].name,
                "Recovered"
            );
            self.finished = true;
            return Ok("autosaved before crash");
        }
        expect_eq!("recovery-count", copies.len(), 1);
        expect_eq!("recovered-revision", copies[0].revision, 1);
        let details = self.library.recovery_details(&copies[0]);
        expect_eq!(
            "original-found",
            details.original == RecoveryOriginal::Unchanged,
            true
        );
        expect_eq!(
            "kept-edit-count",
            details
                .changes
                .map(|authors| authors.iter().map(|author| author.count).sum::<usize>()),
            Some(1)
        );
        expect_eq!("unsaved-original", self.disk()?, blank());
        Ok("recovery after crash")
    }

    fn resume(&mut self, action: Action) -> Result<&'static str, Failure> {
        self.finished = true;
        let path = self.folder.path().join("board.ink");
        let mut disk = self.disk()?;
        let mut held = None;
        match action {
            Action::MoveOriginal => {
                fs::rename(&path, path.with_extension("moved")).map_err(io_failure)?
            }
            Action::HoldOriginal => held = Some(Owner::open(&path).map_err(io_failure)?),
            Action::ChangeOriginal => {
                disk.name = "Changed elsewhere".into();
                fs::write(&path, serde_json::to_vec(&disk).unwrap()).map_err(io_failure)?;
            }
            _ => {}
        }
        let copies = self.library.recoveries().map_err(io_failure)?;
        expect_eq!("pending-copy", copies.len(), 1);
        let original = match action {
            Action::MoveOriginal => RecoveryOriginal::Missing,
            Action::HoldOriginal => RecoveryOriginal::Busy,
            Action::ChangeOriginal => RecoveryOriginal::Changed,
            _ => RecoveryOriginal::Unchanged,
        };
        let details = self.library.recovery_details(&copies[0]);
        expect_eq!(
            "original-state",
            format!("{:?}", details.original),
            format!("{original:?}")
        );
        expect_eq!(
            "attribution-only-on-matching-base",
            details.changes.is_some(),
            original == RecoveryOriginal::Unchanged
        );
        expect_eq!(
            "inspection-keeps-copy",
            self.library.recoveries().map_err(io_failure)? == copies,
            true
        );
        let id = &copies[0].id;
        if matches!(action, Action::Discard) {
            self.library.discard_recovery(id).map_err(io_failure)?;
            expect_eq!("discard-original", self.disk()?, disk);
            return Ok("discarded");
        }
        let restored = self.library.restore(id).map_err(io_failure)?;
        let separate = matches!(action, Action::MoveOriginal | Action::HoldOriginal);
        expect_eq!("restore-destination", restored.separate, separate);
        let owner = restored.owner;
        let activity = owner.activity().map_err(io_failure)?;
        expect_eq!("recovered-edit-count", activity.events.len(), 1);
        expect_eq!("recovered-edit-revision", activity.events[0].revision, 1);
        expect_eq!(
            "recovered-page-change",
            activity.events[0].pages_changed,
            true
        );
        let snapshot = owner.snapshot();
        let layers = matches!(self.checkpoint, Some(Action::ProtectLayers));
        expect_eq!(
            "recovered-page",
            snapshot.document.pages[0].name,
            "Recovered"
        );
        expect_eq!(
            "recovered-layers",
            snapshot.document.nodes.contains_key("card"),
            layers
        );
        if separate {
            let reopen = owner.close_for_restart().map_err(io_failure)?;
            drop(owner);
            let Reopen::Stored(place @ Place::Draft(_)) = reopen else {
                return Err(Failure::assert(
                    "draft-lost",
                    "Recovered page has no saved draft after restart",
                ));
            };
            let next = self.library.open(&place).map_err(io_failure)?;
            expect_eq!(
                "recovered-activity-in-draft",
                next.activity().map_err(io_failure)?.events,
                activity.events
            );
            expect_eq!(
                "draft-reopened",
                *next.snapshot().document,
                *snapshot.document
            );
            drop(held);
            return Ok("restored as draft");
        }
        expect_eq!("restored-dirty", owner.dirty(), true);
        owner.set_autosave(true);
        owner.close().map_err(io_failure)?;
        expect_eq!("restored-autosave-paused", self.disk()?, disk);
        if matches!(action, Action::ChangeOriginal) {
            let result = owner.save();
            expect_eq!(
                "protect-external",
                result.is_err_and(|e| e.is::<ExternalChange>()),
                true
            );
            expect_eq!("external-file", self.disk()?, disk);
            owner.discard().map_err(io_failure)?;
            Ok("protected external version")
        } else {
            owner.save().map_err(io_failure)?;
            expect_eq!("saved-restoration", self.disk()?, *snapshot.document);
            Ok("saved recovered edits")
        }
    }
}

impl Scenario for Recovery {
    const ID: &'static str = "ink-recovery";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        let folder = tempfile::tempdir().map_err(io_failure)?;
        let library = Library::at(&folder.path().join("library")).map_err(io_failure)?;
        Ok(Self {
            folder,
            library,
            checkpoint: None,
            lost_history: false,
            finished: false,
        })
    }

    fn choices(&self) -> Vec<Action> {
        if self.finished {
            vec![]
        } else if self.checkpoint.is_none() {
            vec![
                Action::Autosave,
                Action::ProtectPages,
                Action::ProtectLayers,
            ]
        } else {
            let mut actions = vec![
                Action::Restore,
                Action::MoveOriginal,
                Action::HoldOriginal,
                Action::ChangeOriginal,
                Action::Discard,
            ];
            if !self.lost_history {
                actions.push(Action::LoseHistory);
            }
            actions
        }
    }

    fn apply(&mut self, action: Action, _: usize) -> Result<&'static str, Failure> {
        if self.checkpoint.is_none() {
            return self.crash(action);
        }
        if matches!(action, Action::LoseHistory) {
            // A crash can land between the recovery write and the optional undo history write.
            for entry in
                fs::read_dir(self.folder.path().join("library/recovery")).map_err(io_failure)?
            {
                let path = entry.map_err(io_failure)?.path();
                if path.extension().is_some_and(|ext| ext == "history") {
                    fs::remove_file(path).map_err(io_failure)?;
                }
            }
            self.lost_history = true;
            return Ok("missing undo history");
        }
        self.resume(action)
    }

    fn observe(&self) -> Value {
        json!({"checkpoint": self.checkpoint, "lost_history":self.lost_history, "finished": self.finished})
    }

    fn check(&self) -> Result<(), Failure> {
        if self.finished {
            expect_eq!(
                "copy-retired",
                self.library.recoveries().map_err(io_failure)?.len(),
                0
            );
        }
        Ok(())
    }
}
