//! Ready marks belong to a local project, independently of its undo history.
//! Only the index changes. Each frozen reference and submission is immutable.

mod folder;
mod storage;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, ensure};
use ink_review::handoff::{Target, report::Report};
use ink_scene::screenshot::{Comparison, Settings};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Owner;
use folder::AssetFile;
pub use folder::read_folder;
pub(super) use storage::{Archive, moved, new_file};
use storage::{Blob, Pending};

const MAX_REPORT: u64 = 1 << 20;
const MAX_SHOT: u64 = 24 << 20;
const MAX_REFERENCE: u64 = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    DifferencesFound,
    Verified,
    DesignChanged,
}

#[derive(Clone, Debug)]
pub struct Record {
    pub target: Arc<Target>,
    pub active: bool,
    pub status: Status,
    pub proofs: usize,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    target: Arc<Target>,
    active: bool,
    reference: Blob,
    assets: Vec<AssetFile>,
    proofs: Vec<Proof>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Proof {
    report: Blob,
    screenshot: Blob,
    // Never trust a saved verdict. Recheck the pixels once per owner.
    #[serde(skip)]
    passed: Arc<OnceLock<bool>>,
}

impl Proof {
    fn compare(&self, entry: &Entry, root: Option<&Path>) -> Result<Comparison> {
        let report: Report = serde_json::from_slice(&self.report.read(root, MAX_REPORT)?)?;
        let reference = entry.reference.read(root, MAX_REFERENCE)?;
        let shot = self.screenshot.read(root, MAX_SHOT)?;
        let comparison = report
            .recompute(&entry.target, &reference, &shot)
            .map_err(anyhow::Error::msg)?;
        let _ = self.passed.set(comparison.matches());
        Ok(comparison)
    }
}

impl Entry {
    fn status(&self, root: Option<&Path>, snapshot: &crate::Snapshot) -> Result<Status> {
        if !self.target.current(&snapshot.document, &snapshot.scene) {
            return Ok(Status::DesignChanged);
        }
        let Some(proof) = self.proofs.last() else {
            return Ok(Status::Ready);
        };
        let passed = match proof.passed.get() {
            Some(passed) => *passed,
            None => proof.compare(self, root)?.matches(),
        };
        Ok(if passed {
            Status::Verified
        } else {
            Status::DifferencesFound
        })
    }
}

impl Owner {
    /// Freeze on a worker. Save As and a concurrent edit both invalidate the result.
    pub fn mark_ready(
        &self,
        page: &str,
        frame: &str,
        revision: u64,
        settings: Settings,
    ) -> Result<Arc<Target>> {
        let mut store = self.store.lock();
        let snapshot = self.snapshot();
        let doc = &snapshot.document;
        ensure!(
            doc.revision == revision,
            "The design changed. Mark the frame ready again."
        );
        let generation = store.ready(&doc.id)?.generation.clone();
        drop(store);
        let (target, png) = Target::freeze(
            doc,
            &snapshot.scene,
            page,
            frame,
            Uuid::new_v4().to_string(),
            settings,
        )
        .map_err(anyhow::Error::msg)?;
        target.validate().map_err(anyhow::Error::msg)?;
        let target = Arc::new(target);
        let mut store = self.store.lock();
        let archive = store.ready(&doc.id)?;
        ensure!(
            Arc::ptr_eq(&archive.generation, &generation),
            "The ready list changed. Mark the frame ready again."
        );
        let mut files = Pending::new(archive.root.as_deref())?;
        let reference = files.write(&png, MAX_REFERENCE)?;
        let assets = folder::freeze(&target, doc, &mut files)?;
        let mut entries = archive.entries.clone();
        for entry in &mut entries {
            if entry.target.page == page && entry.target.frame == frame {
                entry.active = false;
            }
        }
        entries.push(Entry {
            target: target.clone(),
            active: true,
            reference,
            assets,
            proofs: vec![],
        });
        let engine = self.engine.lock();
        ensure!(
            engine.document().revision == revision,
            "The design changed. Mark the frame ready again."
        );
        archive.commit(entries)?;
        files.keep();
        Ok(target)
    }

    pub fn unmark_ready(&self, handoff_id: &str) -> Result<()> {
        let mut store = self.store.lock();
        let document = self.live.lock().document.id.clone();
        let archive = store.ready(&document)?;
        let mut entries = archive.entries.clone();
        let entry = entries
            .iter_mut()
            .find(|e| e.active && e.target.handoff_id == handoff_id)
            .context("This handoff is no longer active. Choose a ready frame.")?;
        entry.active = false;
        archive.commit(entries)
    }

    pub fn ready_frames(&self, page: &str) -> Result<Vec<Record>> {
        self.records(|e| e.active && e.target.page == page)
    }

    pub fn ready_history(&self, page: &str, frame: &str) -> Result<Vec<Record>> {
        self.records(|e| e.target.page == page && e.target.frame == frame)
    }

    fn records(&self, include: impl Fn(&Entry) -> bool) -> Result<Vec<Record>> {
        let mut store = self.store.lock();
        let snapshot = self.snapshot();
        let archive = store.ready(&snapshot.document.id)?;
        let root = archive.root.clone();
        let entries: Vec<_> = archive
            .entries
            .iter()
            .filter(|e| include(e))
            .cloned()
            .collect();
        drop(store);
        entries
            .into_iter()
            .map(|entry| {
                let status = entry.status(root.as_deref(), &snapshot)?;
                Ok(Record {
                    target: entry.target,
                    active: entry.active,
                    status,
                    proofs: entry.proofs.len(),
                })
            })
            .collect()
    }

    fn ready_entry(&self, handoff_id: &str) -> Result<(Entry, Option<PathBuf>)> {
        let mut store = self.store.lock();
        let document = self.live.lock().document.id.clone();
        let archive = store.ready(&document)?;
        Ok((archive.entry(handoff_id)?.clone(), archive.root.clone()))
    }

    pub fn handoff(&self, handoff_id: &str) -> Result<(Arc<Target>, Vec<u8>)> {
        let (entry, root) = self.ready_entry(handoff_id)?;
        let reference = entry.reference.read(root.as_deref(), MAX_REFERENCE)?;
        Ok((entry.target, reference))
    }

    /// Keep a late submission with its original handoff, even after another mark.
    pub fn record_proof(&self, report: &Report, screenshot: &[u8]) -> Result<Comparison> {
        let id = report
            .handoff_id
            .as_deref()
            .context("Choose a comparison for a ready frame.")?;
        ensure!(
            screenshot.len() as u64 <= MAX_SHOT,
            "Choose a screenshot up to 24 MiB."
        );
        ensure!(
            serde_json::to_vec(report)?.len() as u64 <= MAX_REPORT,
            "Choose a comparison report up to 1 MiB."
        );
        let (target, png) = self.handoff(id)?;
        let comparison = report
            .recompute(&target, &png, screenshot)
            .map_err(anyhow::Error::msg)?;
        let bytes = serde_json::to_vec(&Report::frozen(&target, &comparison))?;
        let mut store = self.store.lock();
        let archive = store.ready(&target.document)?;
        let mut entries = archive.entries.clone();
        let entry = entries
            .iter_mut()
            .find(|e| Arc::ptr_eq(&e.target, &target))
            .context("The handoff changed. Open the comparison again.")?;
        let mut files = Pending::new(archive.root.as_deref())?;
        entry.proofs.push(Proof {
            report: files.write(&bytes, MAX_REPORT)?,
            screenshot: files.write(screenshot, MAX_SHOT)?,
            passed: Arc::new(OnceLock::from(comparison.matches())),
        });
        archive.commit(entries)?;
        files.keep();
        Ok(comparison)
    }

    pub fn ready_proof(&self, handoff_id: &str) -> Result<Option<Comparison>> {
        let (entry, root) = self.ready_entry(handoff_id)?;
        entry
            .proofs
            .last()
            .map(|proof| proof.compare(&entry, root.as_deref()))
            .transpose()
    }

    pub fn export_handoff(&self, handoff_id: &str, folder: &Path) -> Result<()> {
        let (entry, root) = self.ready_entry(handoff_id)?;
        folder::export(&entry, root.as_deref(), folder)
    }
}
