//! An immutable cut of the undo window. Activity supplies the sequence, including
//! replays that never created a new edit record.

use super::*;
use crate::{record::Moved, stamps::OrderChange};

pub enum HistoryStep<'a> {
    Edit,
    Undo(&'a [u64]),
    Redo(&'a [u64]),
}

pub struct HistoryReader {
    session: Arc<()>,
    head: Arc<Document>,
    edits: VecDeque<Arc<Record>>,
    orders: Vec<Arc<OrderChange>>,
    roots: VecDeque<Option<Arc<[String]>>>,
}

pub struct Historical {
    session: Arc<()>,
    head: Arc<Document>,
    edits: VecDeque<Arc<Record>>,
    document: Arc<Document>,
}

impl Historical {
    pub fn document(&self) -> &Arc<Document> {
        &self.document
    }

    pub fn head(&self) -> u64 {
        self.head.revision
    }
}

impl HistoryReader {
    /// Oldest first, from the selected event through the captured head, inclusive.
    /// Keep a single working document even for long sequences of task replays.
    pub fn rebuild(self, events: &[(u64, HistoryStep<'_>)]) -> Option<Historical> {
        let target = events.first()?.0;
        if target == 0
            || target >= self.head.revision
            || self.head.revision - target + 1 != events.len() as u64
        {
            return None;
        }
        let mut doc = (*self.head).clone();
        let mut roots = self.roots.into_iter().rev();
        let mut undone: Vec<_> = self
            .edits
            .iter()
            .map(|r| r.undone.as_ref().map(|(at, _)| *at))
            .collect();
        let mut orders = self.orders.as_slice();
        for (revision, step) in events.iter().rev() {
            if *revision != doc.revision {
                return None;
            }
            let edit = self.edits.binary_search_by_key(revision, |r| r.revision);
            let (older, mut logged) =
                orders.split_at(orders.partition_point(|o| o.revision < *revision));
            orders = older;
            let apply = *revision != target;
            match step {
                HistoryStep::Edit => {
                    let i = edit.ok()?;
                    if undone[i].is_some() || (!apply && !self.edits[i].matches_values(&doc, true))
                    {
                        return None;
                    }
                    if apply {
                        self.edits[i].rewind(&mut doc, Direction::Undo, &mut logged)?;
                    }
                }
                HistoryStep::Undo(ids) | HistoryStep::Redo(ids) => {
                    let undo = matches!(step, HistoryStep::Undo(_));
                    if edit.is_ok()
                        || ids.is_empty()
                        || !ids.windows(2).all(|pair| {
                            if undo {
                                pair[0] > pair[1]
                            } else {
                                pair[0] < pair[1]
                            }
                        })
                    {
                        return None;
                    }
                    for id in ids.iter().rev() {
                        let i = self.edits.binary_search_by_key(id, |r| r.revision).ok()?;
                        if id >= revision
                            || undone[i].is_some() != undo
                            || undone[i].is_some_and(|at| at != 0 && at != *revision)
                        {
                            return None;
                        }
                        // A redo erased the date of the preceding undo.
                        undone[i] = (!undo).then_some(0);
                        if apply {
                            let inverse = if undo {
                                Direction::Redo
                            } else {
                                Direction::Undo
                            };
                            self.edits[i].rewind(&mut doc, inverse, &mut logged)?;
                        }
                    }
                    if apply && !logged.is_empty() {
                        return None;
                    }
                }
            }
            if apply {
                match roots.next() {
                    Some(Some(ids)) => doc.roots = ids.to_vec(),
                    None if doc.pages.len() > 1 && lists::by_page(&doc).len() > 1 => return None,
                    _ => {}
                }
                doc.revision -= 1;
            }
        }
        doc.version = doc.file_version();
        doc.validate().ok()?;
        if !broken_links(&doc).is_empty() {
            return None;
        }
        Some(Historical {
            session: self.session,
            document: Arc::new(doc),
            head: self.head,
            edits: self.edits,
        })
    }
}

impl Engine {
    pub fn history_reader(&self) -> HistoryReader {
        HistoryReader {
            session: self.session.clone(),
            head: self.shared_document(),
            edits: self.history.clone(),
            orders: self.stamps.orders.clone(),
            roots: self
                .changes
                .iter()
                .map(|commit| commit.roots.clone())
                .collect(),
        }
    }

    /// Restore as a new edit. The original edits, task membership and undo flags survive.
    pub fn restore_revision(
        &mut self,
        past: &Historical,
        author: &str,
        request_id: &str,
    ) -> Result<Change, Failure> {
        if !Arc::ptr_eq(&self.session, &past.session)
            || !Arc::ptr_eq(&self.doc, &past.head)
            || self.doc.id != past.document.id
            || self.history.len() != past.edits.len()
            || !self
                .history
                .iter()
                .zip(&past.edits)
                .all(|(a, b)| Arc::ptr_eq(a, b))
        {
            return Err(self.failure("The design changed. Review the current version first."));
        }
        let next = &past.document;
        let revision = self.doc.revision + 1;
        let mut record =
            Record::between(&self.doc, next, &Moved::default(), &self.stamps, revision);
        if record.is_empty() {
            return Err(self.failure("This version already matches the design."));
        }
        if revision == u64::MAX || !record.reversible(&self.doc, next, &self.stamps) {
            return Err(self.failure("Ink can’t restore this version in one undoable edit."));
        }
        let key = fingerprint(&("restore", self.doc.revision, next.revision));
        self.once(author, request_id, None, key, |engine, _| {
            record.page.clone_from(&next.pages[0].id);
            record.author = author.into();
            record.label = format!("Restore revision {}", next.revision);
            let label = record.label.clone();
            let change = engine.advance(
                (**next).clone(),
                &mut record,
                Direction::Redo,
                author,
                request_id,
                label,
            );
            engine.push_edit(record);
            Ok(change)
        })
    }
}
