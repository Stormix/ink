//! Transactions, conflicts and history for one Ink document.
//!
//! Every commit records which slots it changed. A batch based on an older revision succeeds when
//! nothing it read or wrote has changed since. Undo and redo are checked the same way: they apply
//! as new commits and refuse to disturb later work that depends on the edit.

mod alone;
mod changes;
pub mod cutout;
mod document;
mod history;
mod instances;
mod lists;
mod record;
mod stamps;
mod tasks;
mod timeline;
mod work;

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

pub use alone::alone;
pub use changes::{ChangePreview, ChangeSet, LayerChange, LayerKind, PropertyChange};
pub use history::History;
use ink_model::{Batch, Change, Command, Conflict, Document, Failure};
use serde_json::json;
pub use tasks::{TaskAction, TaskMembership, TaskPreview};
pub use timeline::{FrameEdit, Historical, HistoryReader, HistoryStep};
pub use work::within_frame;

use lists::{List, members};
use record::{Direction, Record, asset_conflict, broken_links, conflict, dedupe};
use stamps::{DOCUMENT, Slot, Stamps};
use work::{Input, Work};

const HISTORY_LIMIT: usize = 2000;

pub struct Engine {
    session: Arc<()>,
    doc: Arc<Document>,
    /// Old client reads and requests are invalid even when undo history was restored.
    opened: u64,
    stamps: Stamps,
    history: VecDeque<Arc<Record>>,
    changes: VecDeque<Commit>,
    requests: HashMap<(String, String), Request>,
    tasks: HashMap<Arc<str>, tasks::Task>,
    issued: HashMap<(String, String), Arc<str>>,
}

struct Commit {
    change: Change,
    /// The per-page undo lists omit the order between roots on different pages.
    roots: Option<Arc<[String]>>,
}

struct Request {
    /// The page a batch was for. Undo and redo have none.
    page: Option<String>,
    fingerprint: u64,
    result: Result<Change, Failure>,
}

/// One edit in the history.
#[derive(Clone, Debug)]
pub struct Entry {
    pub revision: u64,
    pub author: String,
    pub label: String,
    /// Names at commit time, including layers that have since been renamed or removed.
    pub layers: Arc<[String]>,
    /// A layer to locate on the canvas, identified independently of its display name.
    pub target: Option<String>,
    /// Solid fill before and after a single-layer edit.
    pub fill_change: Option<(String, String)>,
    /// Pinned request associated with this edit by the live document owner.
    pub request: Option<Arc<str>>,
    pub task: Option<TaskMembership>,
    pub undone: bool,
    pub shared_appearance: bool,
}

impl Engine {
    pub fn new(mut document: Document) -> Result<Self, String> {
        document.validate()?;
        document.version = document.file_version();
        Ok(Self::resume(Arc::new(document)))
    }

    /// Starts from a revision that another engine committed, which was validated there.
    pub fn resume(document: Arc<Document>) -> Self {
        Self {
            session: Arc::new(()),
            opened: document.revision,
            doc: document,
            stamps: Stamps::default(),
            history: VecDeque::new(),
            changes: VecDeque::new(),
            requests: HashMap::new(),
            tasks: HashMap::new(),
            issued: HashMap::new(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The current revision, to keep without copying it. Later edits leave it as it is.
    pub fn shared_document(&self) -> Arc<Document> {
        Arc::clone(&self.doc)
    }

    /// Edits that can still be undone or redone, oldest first.
    pub fn history(&self) -> impl DoubleEndedIterator<Item = Entry> + '_ {
        let membership: HashMap<_, _> = self
            .tasks
            .iter()
            .flat_map(|(id, task)| {
                task.revisions.iter().map(move |revision| {
                    (
                        *revision,
                        TaskMembership {
                            id: id.clone(),
                            count: task.revisions.len(),
                        },
                    )
                })
            })
            .collect();
        self.history.iter().map(move |record| Entry {
            revision: record.revision,
            author: record.author.clone(),
            label: record.label.clone(),
            layers: record.layers.clone(),
            target: record.target().map(str::to_owned),
            fill_change: record.fill_change(),
            request: None,
            task: membership.get(&record.revision).cloned(),
            undone: record.undone.is_some(),
            shared_appearance: record.shared_appearance(),
        })
    }

    /// Commits after `revision`, or `None` when they are no longer retained and the client needs a
    /// fresh snapshot.
    pub fn changes_since(&self, revision: u64) -> Option<Vec<Change>> {
        let oldest = self
            .changes
            .front()
            .map_or(self.doc.revision, |commit| commit.change.revision - 1);
        (oldest..=self.doc.revision).contains(&revision).then(|| {
            self.changes
                .iter()
                .map(|commit| &commit.change)
                .filter(|change| change.revision > revision)
                .cloned()
                .collect()
        })
    }

    /// The edit that `undo` would reverse without a target.
    pub fn next_undo(&self, author: &str, human: bool) -> Option<u64> {
        self.history
            .iter()
            .rev()
            .find(|record| record.undone.is_none() && (human || record.author == author))
            .map(|record| record.revision)
    }

    /// The edit that `redo` would repeat without a target. A new edit by the author clears it.
    pub fn next_redo(&self, author: &str) -> Option<u64> {
        let latest = self
            .history
            .iter()
            .rev()
            .find(|record| record.undone.is_none() && record.author == author)
            .map_or(0, |record| record.revision);
        self.history
            .iter()
            .filter_map(|record| {
                let (at, by) = record.undone.as_ref()?;
                (by == author && *at > latest).then_some((*at, record.revision))
            })
            .max()
            .map(|(_, revision)| revision)
    }

    /// Commits a batch to the only page. A document with several needs `apply_on`.
    pub fn apply(&mut self, batch: Batch) -> Result<Change, Failure> {
        self.submit(None, &batch, None, None)
    }

    /// Commits a batch as one step, or changes nothing.
    ///
    /// Layers without a parent go on `page_id`, and the batch may only name layers on it or on a
    /// page it creates. With `DocumentScope` it may name layers on every page.
    ///
    /// Repeating a request returns its first result. A batch without a net effect succeeds at the
    /// current revision and leaves no history.
    pub fn apply_on(&mut self, page_id: &str, batch: Batch) -> Result<Change, Failure> {
        self.submit(Some(page_id), &batch, None, None)
    }

    pub fn apply_in_frame(
        &mut self,
        page: &str,
        batch: Batch,
        root: &str,
    ) -> Result<Change, Failure> {
        self.submit(Some(page), &batch, Some(root), None)
    }

    fn submit(
        &mut self,
        page: Option<&str>,
        batch: &Batch,
        root: Option<&str>,
        task: Option<&str>,
    ) -> Result<Change, Failure> {
        let text = serde_json::to_string(batch).expect("commands hold only JSON-safe values");
        let fingerprint = fingerprint(&(text, task));
        self.once(
            &batch.author,
            &batch.request_id,
            page,
            fingerprint,
            |engine, page| match page {
                Some(page) => {
                    if let Some(id) = task {
                        engine.check_append(id, &batch.author)?;
                    }
                    let before = engine.doc.revision;
                    let change = engine.commit(page, batch, root)?;
                    if let Some(id) = task
                        && change.revision > before
                    {
                        engine
                            .tasks
                            .get_mut(id)
                            .unwrap()
                            .revisions
                            .push(change.revision);
                    }
                    Ok(change)
                }
                None => {
                    let pages: Vec<_> = engine
                        .doc
                        .pages
                        .iter()
                        .map(|page| format!("{} ({})", page.id, page.name))
                        .collect();
                    Err(engine.failure(format!(
                        "This document has several pages. Name one: {}",
                        pages.join(", ")
                    )))
                }
            },
        )
    }

    /// Reverses an edit as a new commit. Agents reach their own edits, a human reaches any.
    pub fn undo(
        &mut self,
        author: &str,
        request_id: &str,
        target: Option<u64>,
        human: bool,
    ) -> Result<Change, Failure> {
        self.undo_in_frame(author, request_id, target, human, None)
    }

    pub fn undo_in_frame(
        &mut self,
        author: &str,
        request_id: &str,
        target: Option<u64>,
        human: bool,
        root: Option<&str>,
    ) -> Result<Change, Failure> {
        let fingerprint = fingerprint(&("undo", target));
        self.once(author, request_id, None, fingerprint, |engine, _| {
            let target = target
                .or_else(|| engine.next_undo(author, human))
                .ok_or_else(|| engine.failure("There is nothing to undo"))?;
            engine.replay(author, request_id, target, human, Direction::Undo, root)
        })
    }

    /// Repeats an undone edit as a new commit.
    pub fn redo(
        &mut self,
        author: &str,
        request_id: &str,
        target: Option<u64>,
        human: bool,
    ) -> Result<Change, Failure> {
        self.redo_in_frame(author, request_id, target, human, None)
    }

    pub fn redo_in_frame(
        &mut self,
        author: &str,
        request_id: &str,
        target: Option<u64>,
        human: bool,
        root: Option<&str>,
    ) -> Result<Change, Failure> {
        let fingerprint = fingerprint(&("redo", target));
        self.once(author, request_id, None, fingerprint, |engine, _| {
            let target = target
                .or_else(|| engine.next_redo(author))
                .ok_or_else(|| engine.failure("There is nothing to redo"))?;
            engine.replay(author, request_id, target, human, Direction::Redo, root)
        })
    }

    fn once(
        &mut self,
        author: &str,
        request_id: &str,
        page: Option<&str>,
        fingerprint: u64,
        run: impl FnOnce(&mut Self, Option<&str>) -> Result<Change, Failure>,
    ) -> Result<Change, Failure> {
        if author.is_empty() || request_id.is_empty() {
            return Err(self.failure("An edit needs an author and a request ID"));
        }
        let key = (author.to_owned(), request_id.to_owned());
        if self.issued.contains_key(&key) {
            return Err(self.failure("This request ID already started a task. Use a new ID"));
        }
        if let Some(request) = self.requests.get(&key) {
            let same_page = page.is_none() || request.page.as_deref() == page;
            if request.fingerprint == fingerprint && same_page {
                return request.result.clone();
            }
            if request.result.is_ok() {
                return Err(self.failure(format!(
                    "Request {request_id} was already used for a different edit. Use a new ID"
                )));
            }
        }
        let page = match (page, self.doc.pages.as_slice()) {
            (None, [only]) => Some(only.id.clone()),
            (page, _) => page.map(str::to_owned),
        };
        let result = run(self, page.as_deref());
        let request = Request {
            page,
            fingerprint,
            result: result.clone(),
        };
        // A busy peer must not evict another session's receipt and make a retry run twice.
        self.requests.insert(key, request);
        result
    }

    fn commit(&mut self, page: &str, batch: &Batch, root: Option<&str>) -> Result<Change, Failure> {
        let base = batch.base_revision;
        if batch.commands.is_empty() {
            return Err(self.failure("The batch has no commands"));
        }
        if base > self.doc.revision {
            return Err(self.failure(format!("Revision {base} does not exist yet")));
        }
        if base < self.opened {
            return Err(self.failure(format!(
                "Revision {base} predates this session. Read the document again"
            )));
        }

        let creates = |command: &Command| match command {
            Command::CreatePage { id, .. } => id == page,
            Command::DuplicatePage { new_id, .. } => new_id == page,
            _ => false,
        };
        if !self.doc.has_page(page) && !batch.commands.iter().any(creates) {
            let slot = Slot::page(page);
            let removed = self.stamps.changed(DOCUMENT, &slot) > base;
            return Err(Failure {
                conflicts: removed
                    .then(|| conflict(&self.doc, &self.stamps, DOCUMENT, &slot))
                    .into_iter()
                    .collect(),
                ..self.failure(format!("There is no page {page}"))
            });
        }

        let mut work = Work::new(&self.doc, page, &batch.commands);
        let mut conflicts = Vec::new();
        for (index, command) in batch.commands.iter().enumerate() {
            if let Some((id, other)) = work.out_of_scope(command) {
                let moved = work
                    .ancestors(Some(id))
                    .into_iter()
                    .filter(|id| self.stamps.changed(id, &Slot::Parent) > base)
                    .map(|id| conflict(&self.doc, &self.stamps, id, &Slot::Parent));
                conflicts.extend(moved);
                if conflicts.is_empty() {
                    return Err(self.failure(format!(
                        "Command {}: {id} is on page {other}, not {page}",
                        index + 1
                    )));
                }
                break;
            }
            if base < self.doc.revision {
                for input in work.inputs(command) {
                    self.check(input, base, &mut conflicts);
                }
            }
            if let Err(message) = work.run(command) {
                if conflicts.is_empty() {
                    return Err(self.failure(format!("Command {}: {message}", index + 1)));
                }
                break;
            }
        }
        if !conflicts.is_empty() {
            return Err(self.stale(base, conflicts));
        }
        work.finish(&self.doc)
            .map_err(|message| self.failure(message))?;
        cutout::release_masks(&self.doc, &mut work.doc, &batch.commands);

        let revision = self.doc.revision + 1;
        // Each of these reads the whole document.
        let ((broken, valid), mut record) = std::thread::scope(|scope| {
            let record = scope.spawn(|| {
                Record::between(&self.doc, &work.doc, &work.moved, &self.stamps, revision)
            });
            let checked = check_links_and_validity(&self.doc, &work.doc);
            let record = record
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (checked, record)
        });
        if !broken.is_empty() {
            let message = format!(
                "{} still needs a component, layer, page or image this edit removes or lacks",
                self.names(&broken)
            );
            return Err(Failure {
                conflicts: broken,
                ..self.failure(message)
            });
        }
        valid.map_err(|message| self.failure(message))?;

        if let Some(root) = root
            && !work::within_frame(&self.doc, &work.doc, root)
        {
            return Err(self.failure("Only the assigned variation and its contents can change"));
        }

        for cell in &record.cells {
            if self.stamps.changed(&cell.id, &cell.slot) > base {
                conflicts.push(conflict(&self.doc, &self.stamps, &cell.id, &cell.slot));
            }
        }
        if !conflicts.is_empty() {
            return Err(self.stale(base, conflicts));
        }
        let label = match batch.label.trim() {
            "" => record.describe(&work.doc),
            label => label.to_owned(),
        };
        if record.is_empty() {
            return Ok(Change {
                revision: self.doc.revision,
                page_id: page.into(),
                author: batch.author.clone(),
                request_id: batch.request_id.clone(),
                label,
                affected: Vec::new(),
            });
        }
        record.author.clone_from(&batch.author);
        record.page = page.into();
        record.label.clone_from(&label);
        let change = self.advance(
            work.doc,
            &mut record,
            Direction::Redo,
            &batch.author,
            &batch.request_id,
            label,
        );
        self.push_edit(record);
        Ok(change)
    }

    fn push_edit(&mut self, record: Record) {
        self.history.push_back(Arc::new(record));
        if self.history.len() > HISTORY_LIMIT
            && let Some(expired) = self.history.pop_front()
        {
            self.tasks
                .retain(|_, task| task.revisions.last() != Some(&expired.revision));
        }
    }

    fn replay(
        &mut self,
        author: &str,
        request_id: &str,
        target: u64,
        human: bool,
        direction: Direction,
        root: Option<&str>,
    ) -> Result<Change, Failure> {
        let undo = direction == Direction::Undo;
        let index = self
            .history
            .iter()
            .position(|record| record.revision == target)
            .ok_or_else(|| {
                self.failure(format!("Revision {target} is not an edit in the history"))
            })?;
        let record = &self.history[index];
        let next = self.checked_replay(record, author, human, direction, root)?;
        let label = format!("{} {}", if undo { "Undo" } else { "Redo" }, record.label);
        let Some(mut record) = self.history.remove(index) else {
            return Err(self.failure("The edit left the history"));
        };
        let edit = Arc::make_mut(&mut record);
        let change = self.advance(next, edit, direction, author, request_id, label);
        edit.undone = undo.then(|| (change.revision, author.to_owned()));
        self.history.insert(index, record);
        Ok(change)
    }

    fn checked_replay(
        &self,
        record: &Record,
        author: &str,
        human: bool,
        direction: Direction,
        root: Option<&str>,
    ) -> Result<Document, Failure> {
        let undo = direction == Direction::Undo;
        if !human && record.author != author {
            return Err(self.failure("Agents can only undo and redo their own edits"));
        }
        if undo == record.undone.is_some() {
            let state = if undo { "already undone" } else { "not undone" };
            return Err(self.failure(format!("“{}” is {state}", record.label)));
        }
        if let Some((_, by)) = &record.undone
            && !human
            && by != author
        {
            return Err(self.failure(format!("“{}” was undone by {by}", record.label)));
        }
        let verb = if undo { "undo" } else { "redo" };
        let depended_on = |conflicts: Vec<Conflict>| Failure {
            message: format!(
                "Cannot {verb} “{}” because later work depends on {}",
                record.label,
                self.names(&conflicts)
            ),
            revision: self.doc.revision,
            conflicts,
        };
        let next = record
            .replay(&self.doc, &self.stamps, direction)
            .map_err(depended_on)?;
        if root.is_some_and(|root| !within_frame(&self.doc, &next, root)) {
            return Err(self.failure("This edit reaches outside the assigned variation"));
        }
        let (broken, valid) = check_links_and_validity(&self.doc, &next);
        if !broken.is_empty() {
            return Err(depended_on(broken));
        }
        valid.map_err(|message| {
            self.failure(format!("Cannot {verb} “{}”: {message}", record.label))
        })?;
        Ok(next)
    }

    fn advance(
        &mut self,
        mut next: Document,
        record: &mut Record,
        direction: Direction,
        author: &str,
        request_id: &str,
        label: String,
    ) -> Change {
        let revision = self.doc.revision + 1;
        next.revision = revision;
        next.version = next.file_version();
        let affected = record.affected();
        if revision == record.revision {
            record.layers = affected
                .iter()
                .filter_map(|id| next.nodes.get(id).or_else(|| self.doc.nodes.get(id)))
                .map(|node| node.name.trim())
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect();
        }
        record.log_orders(&self.doc, &mut self.stamps, revision);
        record.stamp(&mut self.stamps, direction, revision);
        let change = Change {
            revision,
            page_id: record.page.clone(),
            author: author.into(),
            request_id: request_id.into(),
            label,
            affected,
        };
        self.record_change(Arc::new(next), change)
    }

    fn record_change(&mut self, next: Arc<Document>, change: Change) -> Change {
        let roots = (self.doc.pages.len() > 1
            && (self.doc.roots != next.roots
                || self
                    .stamps
                    .orders
                    .iter()
                    .rev()
                    .take_while(|order| order.revision == change.revision)
                    .any(|order| matches!(order.list, List::Page(_)))))
        .then(|| Arc::from(self.doc.roots.as_slice()));
        self.doc = next;
        self.changes.push_back(Commit {
            change: change.clone(),
            roots,
        });
        if self.changes.len() > HISTORY_LIMIT {
            self.changes.pop_front();
        }
        change
    }

    fn check(&self, input: Input, base: u64, conflicts: &mut Vec<Conflict>) {
        let stamps = &self.stamps;
        match input {
            Input::Slot(id, slot) => {
                if stamps.changed(&id, &slot) > base {
                    conflicts.push(conflict(&self.doc, &self.stamps, &id, &slot));
                }
            }
            Input::Whole(id) => {
                let changed = stamps
                    .changed_since(&id, base)
                    .filter(|slot| **slot != Slot::Index);
                conflicts.extend(changed.map(|slot| conflict(&self.doc, &self.stamps, &id, slot)));
            }
            Input::Overrides(id, target) => {
                let changed =
                    stamps
                        .changed_since(&id, base)
                        .filter(|slot| match (slot, &target) {
                            (Slot::Override { .. }, None) => true,
                            (Slot::Override { target: key, .. }, Some(target)) => {
                                work::within(key, target)
                            }
                            _ => false,
                        });
                conflicts.extend(changed.map(|slot| conflict(&self.doc, &self.stamps, &id, slot)));
            }
            Input::Asset(id) => {
                if stamps.asset(&id).changed > base {
                    conflicts.push(asset_conflict(&self.doc, stamps, &id));
                }
            }
            Input::Members(list) => {
                if stamps.order_changed_since(&list, base) {
                    conflicts.push(self.order_conflict(&list));
                }
            }
            Input::Leading(list, count) => {
                let current = members(&self.doc, &list).unwrap_or_default();
                let head = |list: &[String]| list[..count.min(list.len())].to_vec();
                let same = stamps.order_known(base)
                    && stamps
                        .order_at(&list, base)
                        .is_none_or(|seen| head(seen) == head(&current));
                if !same {
                    conflicts.push(self.order_conflict(&list));
                }
            }
        }
    }

    fn order_conflict(&self, list: &List) -> Conflict {
        let (id, field) = match list {
            List::Page(page) => (page, "roots"),
            List::Layer(id) => (id, "children"),
            List::Document(name) => (&self.doc.id, name.as_str()),
        };
        Conflict {
            id: id.clone(),
            field: field.into(),
            current: json!(members(&self.doc, list)),
            revision: self.stamps.order_latest(list),
        }
    }

    fn stale(&self, base: u64, mut conflicts: Vec<Conflict>) -> Failure {
        dedupe(&mut conflicts);
        let message = format!("{} changed since revision {base}", self.names(&conflicts));
        Failure {
            conflicts,
            ..self.failure(message)
        }
    }

    /// The first few conflicts as “id (field)”.
    fn names(&self, conflicts: &[Conflict]) -> String {
        let mut names: Vec<_> = conflicts
            .iter()
            .take(3)
            .map(|conflict| {
                if conflict.id == self.doc.id {
                    conflict.field.clone()
                } else {
                    format!("{} ({})", conflict.id, conflict.field)
                }
            })
            .collect();
        if conflicts.len() > 3 {
            names.push(format!("{} more", conflicts.len() - 3));
        }
        names.join(", ")
    }

    fn failure(&self, message: impl Into<String>) -> Failure {
        Failure {
            message: message.into(),
            revision: self.doc.revision,
            conflicts: Vec::new(),
        }
    }
}

/// Links that no longer resolve in `after`, and whether it is valid. Both read the whole document.
fn check_links_and_validity(
    before: &Document,
    after: &Document,
) -> (Vec<Conflict>, Result<(), String>) {
    std::thread::scope(|scope| {
        let broken = scope.spawn(|| broken_links(after));
        let valid = alone::validate(before, after);
        let broken = broken
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (broken, valid)
    })
}

fn fingerprint(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}
