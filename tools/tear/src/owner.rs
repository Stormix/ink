use std::{fs, path::PathBuf, sync::mpsc::Receiver};

use ink_model::{Batch, Change, Command, DEFAULT_PAGE, Document, Node, Page, Presence};
use ink_owner::{ExternalChange, Owner};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::*};

const VIEWED: &str = "page-2";

fn view_second_page(owner: &Owner) {
    owner.present(Presence {
        session: "designer".into(),
        human: true,
        page_id: VIEWED.into(),
        ..Presence::default()
    });
}

#[derive(Serialize, Deserialize)]
pub enum Action {
    Rename,
    Undo,
    Redo,
    Retry,
    Reject,
    Save,
    Reopen,
    SaveAndReopen,
    OutsideEdit,
    ApproveOverwrite,
}

struct Rename {
    revision: u64,
    before: String,
    after: String,
    undone: bool,
}

pub struct Board {
    owner: Option<Owner>,
    subscribers: [Receiver<Change>; 2],
    path: PathBuf,
    _folder: tempfile::TempDir,
    live: Document,
    disk: Document,
    saved: u64,
    outside: Option<usize>,
    approval: Option<(usize, ExternalChange)>,
    receipt: Option<(Batch, Change)>,
    history: Vec<Rename>,
    redo: Vec<usize>,
    opened: u64,
}

fn storage(err: impl std::fmt::Display) -> Failure {
    Failure::assert("storage", err.to_string())
}

impl Board {
    fn owner(&self) -> &Owner {
        self.owner.as_ref().unwrap()
    }

    fn save(&mut self, approve: bool) -> Result<&'static str, Failure> {
        let (expected, result) = if approve {
            let (version, change) = self.approval.take().unwrap();
            (Some(version), self.owner().save_over(&change))
        } else {
            (None, self.owner().save_revision())
        };
        if self.outside != expected {
            let Err(err) = result else {
                return Err(Failure::assert("outside-write", "unexpected overwrite"));
            };
            let change = err.downcast::<ExternalChange>().map_err(storage)?;
            self.approval = Some((self.outside.unwrap(), change));
            return Ok(if approve {
                "stale approval blocked"
            } else {
                "outside edit detected"
            });
        }
        let revision = result.map_err(storage)?;
        expect_eq!("saved-revision", revision, self.live.revision);
        self.disk = self.live.clone();
        self.saved = revision;
        self.outside = None;
        self.approval = None;
        Ok(if approve {
            "approved overwrite"
        } else {
            "saved"
        })
    }
}

impl Scenario for Board {
    const ID: &'static str = "ink-owner";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        let folder = tempfile::tempdir().map_err(storage)?;
        let path = folder.path().join("board.ink");
        let mut live = blank();
        live.pages.push(Page {
            id: VIEWED.into(),
            name: "Page 2".into(),
        });
        for (page, id) in [(DEFAULT_PAGE, "other"), (VIEWED, "photo")] {
            live.roots.push(id.into());
            live.nodes.insert(
                id.into(),
                Node {
                    id: id.into(),
                    page_id: page.into(),
                    ..Node::default()
                },
            );
        }
        let owner = Owner::new(live.clone()).map_err(storage)?;
        view_second_page(&owner);
        owner.save_as(&path).map_err(storage)?;
        Ok(Self {
            subscribers: [owner.subscribe(), owner.subscribe()],
            owner: Some(owner),
            path,
            _folder: folder,
            disk: live.clone(),
            live,
            saved: 0,
            outside: None,
            approval: None,
            receipt: None,
            history: vec![],
            redo: vec![],
            opened: 0,
        })
    }

    fn choices(&self) -> Vec<Action> {
        let mut choices = vec![
            Action::Rename,
            Action::Reject,
            Action::OutsideEdit,
            Action::Save,
        ];
        if self.receipt.is_some() {
            choices.push(Action::Retry);
        }
        if self.approval.is_some() {
            choices.push(Action::ApproveOverwrite);
        }
        if self.history.iter().any(|edit| !edit.undone) {
            choices.push(Action::Undo);
        }
        if !self.redo.is_empty() {
            choices.push(Action::Redo);
        }
        if self.saved == self.live.revision {
            choices.push(Action::Reopen);
        } else if self.outside.is_none() {
            choices.push(Action::SaveAndReopen);
        }
        choices
    }

    fn apply(&mut self, action: Action, step: usize) -> Result<&'static str, Failure> {
        let mut expected = Vec::new();
        let outcome = match action {
            Action::Rename | Action::Reject => {
                let name = format!("page-{step}");
                let mut commands = vec![Command::RenamePage {
                    id: DEFAULT_PAGE.into(),
                    name: name.clone(),
                }];
                if matches!(action, Action::Reject) {
                    commands.push(Command::DeletePage {
                        id: "missing".into(),
                    });
                }
                let request = batch("editor", step, self.live.revision, commands);
                let result = self.owner().apply_on(DEFAULT_PAGE, request.clone());
                if matches!(action, Action::Reject) {
                    expect_eq!("rejected-batch", result.is_err(), true);
                    "rejected"
                } else {
                    let change = result.map_err(storage)?;
                    self.live.revision += 1;
                    self.history.push(Rename {
                        revision: self.live.revision,
                        before: self.live.pages[0].name.clone(),
                        after: name.clone(),
                        undone: false,
                    });
                    self.redo.clear();
                    self.live.pages[0].name = name;
                    expect_eq!("change-revision", change.revision, self.live.revision);
                    expect_eq!("change-id", change.request_id, request.request_id);
                    expected.push(change.clone());
                    self.receipt = Some((request, change));
                    "published"
                }
            }
            Action::Undo | Action::Redo => {
                let undo = matches!(action, Action::Undo);
                let request = format!("replay-{step}");
                let (index, result) = if undo {
                    let index = self.history.iter().rposition(|edit| !edit.undone).unwrap();
                    self.redo.push(index);
                    (index, self.owner().undo("editor", &request, None, true))
                } else {
                    (
                        self.redo.pop().unwrap(),
                        self.owner().redo("editor", &request, None, true),
                    )
                };
                let change = result.map_err(storage)?;
                let edit = &mut self.history[index];
                edit.undone = undo;
                self.live.revision += 1;
                self.live.pages[0]
                    .name
                    .clone_from(if undo { &edit.before } else { &edit.after });
                expect_eq!("replay-revision", change.revision, self.live.revision);
                expected.push(change);
                match (undo, edit.revision <= self.opened) {
                    (true, true) => "undo after reopen",
                    (false, true) => "redo after reopen",
                    (true, false) => "undo",
                    (false, false) => "redo",
                }
            }
            Action::Retry => {
                let (request, first) = self.receipt.as_ref().unwrap();
                let change = self
                    .owner()
                    .apply_on(DEFAULT_PAGE, request.clone())
                    .map_err(storage)?;
                expect_eq!("owner-receipt", change, first);
                "silent retry"
            }
            Action::OutsideEdit => {
                // Vary file size even on filesystems with coarse modification times.
                self.disk.name = format!("external-{}", "x".repeat(step));
                fs::write(&self.path, serde_json::to_vec(&self.disk).map_err(storage)?)
                    .map_err(storage)?;
                self.outside = Some(step);
                "outside edit"
            }
            Action::Save => self.save(false)?,
            Action::ApproveOverwrite => self.save(true)?,
            Action::Reopen | Action::SaveAndReopen => {
                if matches!(action, Action::SaveAndReopen) {
                    self.save(false)?;
                }
                drop(self.owner.take());
                let owner = Owner::open(&self.path).map_err(storage)?;
                view_second_page(&owner);
                self.subscribers = [owner.subscribe(), owner.subscribe()];
                self.owner = Some(owner);
                self.receipt = None;
                self.opened = self.saved;
                self.approval = None;
                if self.outside.take().is_some() {
                    self.live = self.disk.clone();
                    self.history.clear();
                    self.redo.clear();
                    "outside history ignored"
                } else {
                    "reopened"
                }
            }
        };
        for subscriber in &self.subscribers {
            expect_eq!(
                "subscriber-events",
                subscriber.try_iter().collect::<Vec<_>>(),
                expected
            );
        }
        Ok(outcome)
    }

    fn observe(&self) -> Value {
        let owner = self.owner();
        json!({"revision": owner.revision(), "dirty": owner.dirty(), "saved": self.saved,
               "outside": self.outside, "approval": self.approval.as_ref().map(|(v, _)| v)})
    }

    fn check(&self) -> Result<(), Failure> {
        let owner = self.owner();
        let reviewer = owner.for_request(None);
        expect_eq!(
            "checkpoints-are-local",
            reviewer.freeze_checkpoint().is_err(),
            true
        );
        let snapshot = owner.snapshot();
        expect_eq!("live-snapshot", *snapshot.document, self.live);
        let page = snapshot.page(VIEWED).map_err(storage)?;
        expect_eq!(
            "viewed-revision",
            page.document.revision,
            self.live.revision
        );
        expect_eq!("viewed-pages", page.document.pages, self.live.pages);
        expect_eq!("viewed-layer", page.scene.get("photo").is_some(), true);
        expect_eq!("other-page-hidden", page.scene.get("other").is_none(), true);
        let history: Vec<_> = owner
            .history()
            .iter()
            .map(|e| (e.revision, e.undone))
            .collect();
        let expected: Vec<_> = self
            .history
            .iter()
            .map(|e| (e.revision, e.undone))
            .collect();
        expect_eq!("edit-history", history, expected);
        expect_eq!("unsaved", owner.dirty(), self.saved != self.live.revision);
        let contents = fs::read(&self.path).map_err(storage)?;
        let stored: Document = serde_json::from_slice(&contents).map_err(storage)?;
        expect_eq!("file-contents", stored, self.disk);
        let inspected = ink_owner::read_saved(&self.path).map_err(storage)?;
        expect_eq!("saved-snapshot", inspected, self.disk);
        Ok(())
    }
}
