//! A review is bound to an edit (or a complete task). A preview is also bound to
//! the exact live document used to draw it. Only a new preview can cross an edit.

use super::*;
use crate::record::{Moved, Selection};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    Created,
    Changed,
    Removed,
}

#[derive(Clone, Debug)]
pub struct PropertyChange {
    pub field: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct LayerChange {
    pub id: String,
    pub name: String,
    pub kind: LayerKind,
    pub properties: Vec<PropertyChange>,
    /// Direct dependencies. The preview includes their transitive closure.
    pub dependencies: Vec<String>,
    pub shared: Vec<String>,
    pub conflicts: Vec<Conflict>,
}

#[derive(Clone)]
enum Source {
    Edit,
    Task(String),
    Proposal { request: String, fingerprint: u64 },
}

#[derive(Clone)]
pub struct ChangeSet {
    session: Arc<()>,
    source: Source,
    records: Vec<Arc<Record>>,
    selection: Arc<Selection>,
}

impl ChangeSet {
    pub fn layers(&self) -> impl ExactSizeIterator<Item = &LayerChange> {
        self.selection.layers.values()
    }

    pub fn revisions(&self) -> impl Iterator<Item = u64> + '_ {
        self.records.iter().map(|record| record.revision)
    }

    /// The values in each row are in the original edit's order, even when reversing it.
    pub fn reversing(&self) -> bool {
        !matches!(self.source, Source::Proposal { .. }) && self.records[0].undone.is_none()
    }
}

#[derive(Clone)]
pub struct ChangePreview {
    changes: ChangeSet,
    selected: Vec<String>,
    before: Arc<Document>,
    after: Arc<Document>,
    edit: Arc<Record>,
}

impl ChangePreview {
    pub fn before(&self) -> &Arc<Document> {
        &self.before
    }
    pub fn after(&self) -> &Arc<Document> {
        &self.after
    }
    /// Includes every dependency added to the requested layers.
    pub fn selected(&self) -> &[String] {
        &self.selected
    }

    pub fn proposal_request(&self) -> Option<(&str, &str)> {
        match &self.changes.source {
            Source::Proposal { request, .. } => Some((&self.edit.author, request)),
            _ => None,
        }
    }
}

impl Engine {
    pub fn edit_changes(&self, revision: u64) -> Result<ChangeSet, Failure> {
        let edit = self
            .history
            .iter()
            .find(|r| r.revision == revision)
            .ok_or_else(|| self.failure("This edit has left the history."))?;
        self.changes(Source::Edit, vec![edit.clone()])
    }

    pub fn task_changes(&self, id: &str) -> Result<ChangeSet, Failure> {
        let task = self
            .tasks
            .get(id)
            .ok_or_else(|| self.failure("This task has left the history."))?;
        let records = self
            .members(task)?
            .into_iter()
            .map(|i| self.history[i].clone())
            .collect();
        self.changes(Source::Task(id.into()), records)
    }

    /// Execute once on a scratch copy. Keep the actual placements and live slot origins.
    pub fn propose(
        &self,
        page: &str,
        batch: &Batch,
    ) -> Result<(ChangeSet, Arc<Document>), Failure> {
        if batch.base_revision != self.doc.revision {
            return Err(self.failure("The design changed. Read it again before proposing edits."));
        }
        let mut scratch = Engine::resume(self.shared_document());
        scratch.stamps = self.stamps.for_replay();
        scratch.apply_on(page, batch.clone())?;
        let mut record = scratch
            .history
            .pop_back()
            .ok_or_else(|| self.failure("This proposal would not change the design."))?;
        Arc::make_mut(&mut record).proposal_inputs(&self.stamps);
        let source = Source::Proposal {
            request: batch.request_id.clone(),
            fingerprint: fingerprint(&json!(batch).to_string()),
        };
        Ok((self.changes(source, vec![record])?, scratch.doc))
    }

    fn changes(&self, source: Source, records: Vec<Arc<Record>>) -> Result<ChangeSet, Failure> {
        let first = records
            .first()
            .ok_or_else(|| self.failure("This task has no edits yet."))?;
        if records
            .iter()
            .any(|r| r.undone.is_some() != first.undone.is_some())
        {
            return Err(self
                .failure("Some edits in this task are undone. Review individual edits instead."));
        }
        let undo = !matches!(source, Source::Proposal { .. }) && first.undone.is_none();
        let selection = Selection::new(&self.doc, &self.stamps, &records, undo);
        Ok(ChangeSet {
            source,
            records,
            selection: Arc::new(selection),
            session: self.session.clone(),
        })
    }

    fn check_source(&self, changes: &ChangeSet) -> Result<(), Failure> {
        let stale = || self.failure("The edit changed or left the history. Review it again.");
        if !Arc::ptr_eq(&self.session, &changes.session) {
            return Err(stale());
        }
        match &changes.source {
            Source::Proposal { .. } => return Ok(()),
            Source::Task(id) => {
                let task = self.tasks.get(id.as_str()).ok_or_else(stale)?;
                if !task.revisions.iter().copied().eq(changes.revisions()) {
                    return Err(stale());
                }
            }
            Source::Edit => {}
        }
        for r in &changes.records {
            let i = self
                .history
                .binary_search_by_key(&r.revision, |edit| edit.revision)
                .map_err(|_| stale())?;
            if !Arc::ptr_eq(r, &self.history[i]) {
                return Err(stale());
            }
        }
        Ok(())
    }

    pub fn refresh_changes(&self, changes: &ChangeSet) -> Result<ChangeSet, Failure> {
        self.check_source(changes)?;
        self.changes(changes.source.clone(), changes.records.clone())
    }

    pub fn preview_changes(
        &self,
        changes: &ChangeSet,
        layers: &[String],
    ) -> Result<ChangePreview, Failure> {
        self.check_source(changes)?;
        let selection = &changes.selection;
        let selected = selection
            .expand(layers)
            .ok_or_else(|| self.failure("Choose layers from this edit."))?;
        let undo = changes.reversing();
        let direction = if undo {
            Direction::Undo
        } else {
            Direction::Redo
        };
        let mut stamps = self.stamps.for_replay();
        let mut next = self.shared_document();
        let revision = self.doc.revision + 1;
        let mut moved = Moved::default();
        for index in 0..changes.records.len() {
            let index = if undo {
                changes.records.len() - 1 - index
            } else {
                index
            };
            let record = changes.records[index].subset(selection, &selected, &mut moved);
            if record.is_empty() {
                continue;
            }
            let doc = record
                .replay(&next, &stamps, direction)
                .map_err(|conflicts| Failure {
                    message: format!(
                        "Later edits depend on {}. Review those layers again.",
                        self.names(&conflicts)
                    ),
                    revision: self.doc.revision,
                    conflicts,
                })?;
            record.stamp(&mut stamps, direction, revision);
            next = Arc::new(doc);
        }
        let (mut broken, valid) = check_links_and_validity(&self.doc, &next);
        let previous = self.doc.design_issues();
        for issue in next.design_issues() {
            if !previous.contains(&issue) {
                broken.push(Conflict {
                    id: issue.id,
                    field: issue.property,
                    current: json!(issue.message),
                    revision: None,
                });
            }
        }
        if !broken.is_empty() {
            return Err(Failure {
                message: format!("This selection breaks links on {}.", self.names(&broken)),
                revision: self.doc.revision,
                conflicts: broken,
            });
        }
        valid.map_err(|message| self.failure(message))?;
        let mut edit = Record::between(&self.doc, &next, &moved, &self.stamps, revision);
        if edit.affected().iter().any(|id| !selected.contains(id)) {
            return Err(self.failure("This selection would also move other layers."));
        }
        if edit.is_empty() {
            return Err(self.failure("These layers have no changes to apply."));
        }
        let last = changes.records.last().unwrap();
        edit.page.clone_from(&last.page);
        edit.author.clone_from(&last.author);
        edit.label = match changes.source {
            Source::Proposal { .. } => last.label.clone(),
            _ if undo => format!("Revert layers from {}", last.label),
            _ => format!("Restore layers from {}", last.label),
        };
        let doc = Arc::make_mut(&mut next);
        doc.revision = revision;
        doc.version = doc.file_version();
        Ok(ChangePreview {
            changes: changes.clone(),
            selected: selected.into_iter().collect(),
            before: self.shared_document(),
            after: next,
            edit: Arc::new(edit),
        })
    }

    /// Commit the reviewed result without toggling any original edit's undo flag.
    pub fn apply_changes(
        &mut self,
        author: &str,
        request_id: &str,
        preview: &ChangePreview,
        human: bool,
        root: Option<&str>,
    ) -> Result<Change, Failure> {
        let changes = &preview.changes;
        let proposal = match &changes.source {
            Source::Proposal {
                request,
                fingerprint,
            } => {
                if request != request_id || author != preview.edit.author || root.is_some() {
                    return Err(self.failure("This proposal belongs to another request."));
                }
                Some(*fingerprint)
            }
            _ => None,
        };
        let key = fingerprint(&(
            "layers",
            proposal,
            changes.revisions().collect::<Vec<_>>(),
            changes.reversing(),
            preview.before.revision,
            preview.selected(),
        ));
        self.once(author, request_id, None, key, |engine, _| {
            engine.check_source(changes)?;
            if !Arc::ptr_eq(&engine.doc, &preview.before) {
                return Err(engine.failure("The design changed. Review these layers again."));
            }
            if !human
                && changes.records.iter().any(|r| {
                    r.author != author || r.undone.as_ref().is_some_and(|(_, by)| by != author)
                })
            {
                return Err(engine.failure("Agents can only reverse their own edits."));
            }
            if root.is_some_and(|root| !within_frame(&engine.doc, &preview.after, root)) {
                return Err(engine.failure("This edit reaches outside the assigned variation."));
            }
            let mut edit = (*preview.edit).clone();
            edit.author = author.into();
            let label = edit.label.clone();
            let change = engine.advance(
                (*preview.after).clone(),
                &mut edit,
                Direction::Redo,
                author,
                request_id,
                label,
            );
            engine.push_edit(edit);
            Ok(change)
        })
    }
}
