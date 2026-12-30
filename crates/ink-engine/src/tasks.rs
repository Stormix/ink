use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Task {
    pub author: String,
    // Keep the entire list even when the oldest member falls out of the undo window.
    pub revisions: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskMembership {
    pub id: Arc<str>,
    pub count: usize,
}

#[derive(Clone, Copy, Hash)]
pub enum TaskAction {
    Undo,
    Redo,
}

#[derive(Serialize)]
pub struct TaskPreview {
    pub revision: u64,
    pub revisions: Vec<u64>,
    pub undone: Vec<u64>,
    pub affected: Vec<String>,
    pub layers: Vec<String>,
}

impl Engine {
    pub fn begin_task(
        &mut self,
        author: &str,
        request_id: &str,
        id: String,
    ) -> Result<Arc<str>, Failure> {
        let key = (author.to_owned(), request_id.to_owned());
        if let Some(issued) = self.issued.get(&key) {
            return Ok(issued.clone());
        }
        if author.is_empty()
            || request_id.is_empty()
            || id.is_empty()
            || self.tasks.contains_key(id.as_str())
            || self.requests.contains_key(&key)
        {
            return Err(self.failure("Start the task with a new request ID"));
        }
        let id: Arc<str> = id.into();
        self.issued.insert(key, id.clone());
        self.tasks.insert(
            id.clone(),
            Task {
                author: author.into(),
                revisions: Vec::new(),
            },
        );
        Ok(id)
    }

    pub fn apply_task(
        &mut self,
        page: &str,
        batch: Batch,
        id: &str,
        root: Option<&str>,
    ) -> Result<Change, Failure> {
        self.submit(Some(page), &batch, root, Some(id))
    }

    fn task(&self, id: &str, author: &str, human: bool) -> Result<&Task, Failure> {
        self.tasks
            .get(id)
            .filter(|task| human || task.author == author)
            .ok_or_else(|| {
                self.failure(
                    "This task belongs to another document or session, or has left the history",
                )
            })
    }

    pub(super) fn members(&self, task: &Task) -> Result<Vec<usize>, Failure> {
        task.revisions
            .iter()
            .map(|revision| {
                self.history
                    .binary_search_by_key(revision, |record| record.revision)
                    .ok()
                    .filter(|&i| self.history[i].author == task.author)
                    .ok_or_else(|| self.failure(format!(
                        "Revision {revision} is missing from this task. Use individual edits instead."
                    )))
            })
            .collect()
    }

    pub(super) fn check_append(&self, id: &str, author: &str) -> Result<(), Failure> {
        let task = self.task(id, author, false)?;
        if task.revisions.len() >= HISTORY_LIMIT
            || (self.history.len() == HISTORY_LIMIT
                && task.revisions.first() == self.history.front().map(|record| &record.revision))
            || self
                .members(task)?
                .into_iter()
                .any(|i| self.history[i].undone.is_some())
        {
            return Err(
                self.failure("Start a new task. This task is full or contains undone edits.")
            );
        }
        Ok(())
    }

    pub fn task_preview(&self, id: &str, author: &str) -> Result<TaskPreview, Failure> {
        let task = self.task(id, author, false)?;
        let mut affected = BTreeSet::new();
        let mut layers = BTreeSet::new();
        let mut undone = Vec::new();
        for index in self.members(task)? {
            let record = &self.history[index];
            affected.extend(record.affected());
            layers.extend(record.layers.iter().cloned());
            if record.undone.is_some() {
                undone.push(record.revision);
            }
        }
        Ok(TaskPreview {
            revision: self.doc.revision,
            revisions: task.revisions.clone(),
            undone,
            affected: affected.into_iter().collect(),
            layers: layers.into_iter().collect(),
        })
    }

    pub fn replay_task(
        &mut self,
        author: &str,
        request_id: &str,
        id: &str,
        base: u64,
        action: TaskAction,
        human: bool,
        root: Option<&str>,
    ) -> Result<Change, Failure> {
        let fingerprint = fingerprint(&("task", id, base, action));
        self.once(author, request_id, None, fingerprint, |engine, _| {
            if engine.doc.revision != base {
                return Err(engine.failure("The document changed. Review the task again."));
            }
            let task = engine.task(id, author, human)?;
            let mut members = engine.members(task)?;
            let Some(&last) = members.last() else {
                return Err(engine.failure("This task has no edits yet"));
            };
            let (direction, verb) = match action {
                TaskAction::Undo => {
                    members.reverse();
                    (Direction::Undo, "Undo")
                }
                TaskAction::Redo => (Direction::Redo, "Redo"),
            };
            let mut staged = Engine::resume(engine.shared_document());
            staged.stamps = engine.stamps.clone();
            let revision = base + 1;
            let mut affected = BTreeSet::new();
            for &index in &members {
                let record = &engine.history[index];
                let next = staged.checked_replay(record, author, human, direction, root)?;
                affected.extend(record.affected());
                record.log_orders(&staged.doc, &mut staged.stamps, revision);
                record.stamp(&mut staged.stamps, direction, revision);
                staged.doc = Arc::new(next);
            }
            if root.is_some_and(|root| !work::within_frame(&engine.doc, &staged.doc, root)) {
                return Err(engine.failure("This task reaches outside the assigned variation"));
            }

            let next = Arc::make_mut(&mut staged.doc);
            next.revision = revision;
            next.version = next.file_version();
            engine.stamps = staged.stamps;
            for index in members {
                Arc::make_mut(&mut engine.history[index]).undone =
                    (direction == Direction::Undo).then(|| (revision, author.into()));
            }
            Ok(engine.record_change(
                staged.doc,
                Change {
                    revision,
                    page_id: engine.history[last].page.clone(),
                    author: author.into(),
                    request_id: request_id.into(),
                    label: format!("{verb} task"),
                    affected: affected.into_iter().collect(),
                },
            ))
        })
    }
}
