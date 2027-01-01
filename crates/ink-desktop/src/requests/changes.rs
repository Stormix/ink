mod panel;
mod pictures;
mod selection;
mod values;
mod wipe;

use crate::{
    chat::previews,
    chrome, link,
    settings::t,
    state::{HUMAN, Ink, new_id},
    theme,
};
use anyhow::ensure;
use ink_engine::{ChangePreview, ChangeSet, Entry};
use ink_model::{Camera, Document, Rect};
use ink_review::lint::{self, Report};
use rune::{El, Tx};
use selection::Selection;
use std::sync::Arc;

pub(super) use panel::panel;
pub(crate) use wipe::overlay;

pub(crate) struct Review {
    page: String,
    author: String,
    slot: Option<usize>,
    time: Option<String>,
    title: String,
    set: ChangeSet,
    choices: Selection,
    source: Arc<Document>,
    fit_from: Option<Camera>,
    job: Arc<()>,
    ready: Option<Ready>,
    error: Option<String>,
    checks: bool,
    expanded: std::collections::BTreeSet<String>,
    inspecting: Option<String>,
    locations: std::collections::BTreeMap<String, Rect>,
    split: f32,
    thumbnails: pictures::Thumbnails,
}

struct Ready {
    /// What undoing the selection would make. It expires with the next change.
    preview: ChangePreview,
    report: Report,
    pictures: pictures::Pictures,
}

impl Review {
    fn mark(&self) -> El {
        self.slot
            .and_then(|i| theme::ink().presence.get(i).copied())
            .map_or_else(theme::unassigned, |pair| theme::stripe(pair).size(26., 8.))
            .help(&self.author)
    }

    fn current(&self, s: &Ink) -> bool {
        Arc::ptr_eq(&self.source, s.full()) && self.source.revision == s.owner.revision()
    }
}

pub(crate) fn active(s: &Ink) -> Option<&Review> {
    s.request_review.as_ref()?.changes.as_ref()
}

fn edit(s: &mut Ink) -> Option<&mut Review> {
    s.request_review.as_mut()?.changes.as_mut()
}

pub(crate) fn close(s: &mut Ink, tx: &mut Tx) {
    chrome::show_design(s);
    tx.blur();
}

pub(crate) fn applied(s: &mut Ink, tx: &mut Tx, entry: &Entry, task: bool) {
    if !s.finish_drafts() {
        return;
    }
    let changes = match entry.task.as_ref().filter(|_| task) {
        Some(task) => s.owner.task_changes(&task.id),
        None => s.owner.edit_changes(entry.revision),
    };
    let set = match changes {
        Ok(set) if set.reversing() && set.layers().len() > 0 => set,
        Ok(_) => {
            return s.fail(
                t("No applied layers"),
                t("Use History to review this edit."),
            );
        }
        Err(e) => return s.fail(t("Can’t open changes"), e.message),
    };
    let page = set
        .layers()
        .find_map(|row| s.full().page_of(&row.id))
        .unwrap_or(&s.page_id)
        .to_owned();
    let mut author = chrome::name(s, &entry.author).to_owned();
    let mut slot = s.owner.session_slot(&entry.author);
    let mut time = None;
    if let Ok(log) = s.owner.activity()
        && let Some(event) = log
            .events
            .iter()
            .find(|e| e.lineage == log.lineage && e.revision == entry.revision)
    {
        author.clone_from(&event.author);
        slot = event.slot;
        time = Some(previews::clock(event.time_ms));
    }
    if !s.show_page(&page) {
        return;
    }
    chrome::show_requests(s, tx);
    let choices = Selection::new(&set, None);
    let source = s.full().clone();
    let Some(panel) = &mut s.request_review else {
        return;
    };
    panel.changes = Some(Review {
        page,
        author,
        slot,
        time,
        title: entry.label.clone(),
        set,
        choices,
        source,
        fit_from: Some(s.view.camera),
        job: Arc::new(()),
        ready: None,
        error: None,
        checks: false,
        expanded: Default::default(),
        inspecting: None,
        locations: Default::default(),
        split: 0.5,
        thumbnails: Default::default(),
    });
    check(s);
}

fn location(s: &Ink, review: &Review, id: &str) -> Option<Rect> {
    s.committed()
        .item(id)
        .map(|item| item.bounds)
        .or_else(|| review.locations.get(id).copied())
}

fn inspect(s: &mut Ink, id: &str, tx: &mut Tx) {
    let area = active(s).and_then(|r| location(s, r, id));
    let Some(review) = edit(s) else { return };
    if review.inspecting.as_deref() == Some(id) {
        review.inspecting = None;
        return;
    }
    review.inspecting = Some(id.to_owned());
    if let Some(area) = area {
        review.fit_from = None;
        let page = review.page.clone();
        previews::go_to(s, &page, area, tx);
    }
}

fn toggle(s: &mut Ink, id: &str) {
    if let Some(review) = edit(s)
        && review.choices.toggle(id)
    {
        review.checks = false;
        check(s);
    }
}

pub(crate) fn poll(s: &mut Ink) -> bool {
    if active(s).is_none_or(|review| Arc::ptr_eq(&review.source, s.full())) {
        return false;
    }
    refresh(s);
    true
}

fn refresh(s: &mut Ink) {
    let Some(review) = active(s) else { return };
    let updated = s.owner.refresh_changes(&review.set);
    let source = s.full().clone();
    let Some(review) = edit(s) else { return };
    review.source = source;
    review.thumbnails.clear();
    match updated {
        Ok(set) => {
            review.choices = Selection::new(&set, Some(&review.choices));
            review.set = set;
            check(s);
        }
        Err(error) => {
            review.job = Arc::new(());
            review.ready = None;
            review.error = Some(error.message);
        }
    }
}

fn check(s: &mut Ink) {
    let Some(review) = edit(s) else { return };
    review.job = Arc::new(());
    review.error = None;
    // The preview has to match the checked rows.
    review.ready = None;
    let mut ids = review.choices.ids();
    let initial = ids.is_empty();
    if initial && review.locations.is_empty() {
        ids = review
            .set
            .layers()
            .filter(|row| !review.choices.blocked.contains(&row.id))
            .map(|row| row.id.clone())
            .collect();
    }
    if ids.is_empty() {
        return;
    }
    let job = Arc::downgrade(&review.job);
    let current = job.clone();
    let set = review.set.clone();
    let page = review.page.clone();
    let owner = s.owner.clone();
    let zoom = s.view.camera.zoom;
    s.link.run(
        move || {
            link::guard(|| {
                ensure!(job.upgrade().is_some(), "Review closed");
                let preview = owner.preview_changes(&set, &ids)?;
                let report = lint::check(preview.after(), &[], &[]).compared(&lint::check(
                    preview.before(),
                    &[],
                    &[],
                ));
                ensure!(job.upgrade().is_some(), "Selection changed");
                ensure!(
                    preview.selected() == ids,
                    "The required layers changed. Check the selection again."
                );
                let rendered = pictures::render(&preview, &page, zoom)?;
                Ok((preview, report, rendered))
            })
        },
        move |s, result, tx| {
            if !active(s).is_some_and(|r| current.ptr_eq(&Arc::downgrade(&r.job)) && r.current(s)) {
                return;
            }
            let ready = result.map(|(preview, report, rendered)| {
                let (pictures, thumbnails) = rendered.load(s.chat.images(&s.link));
                (
                    Ready {
                        preview,
                        report,
                        pictures,
                    },
                    thumbnails,
                )
            });
            let camera = s.view.camera;
            let Some(review) = edit(s) else { return };
            match ready {
                Ok((ready, thumbnails)) => {
                    let fit = review.fit_from.take() == Some(camera);
                    let mut area = ready.pictures.area;
                    review.thumbnails.extend(thumbnails);
                    if initial {
                        review.locations = ready.pictures.marks.into_iter().collect();
                        if let Some(bounds) = review
                            .inspecting
                            .as_ref()
                            .and_then(|id| review.locations.get(id))
                        {
                            area = *bounds;
                        }
                    } else {
                        review.ready = Some(ready);
                    }
                    if fit {
                        let page = review.page.clone();
                        if page == s.page_id {
                            previews::go_to(s, &page, area, tx);
                        }
                    }
                }
                Err(error) => review.error = Some(error.to_string()),
            }
        },
    );
}

fn commit(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let Some(review) = active(s) else { return };
    let Some(ready) = &review.ready else { return };
    if !review.current(s)
        || review.choices.selected.is_empty()
        || ready.preview.selected() != review.choices.ids()
    {
        refresh(s);
        return;
    }
    match s
        .owner
        .apply_changes(HUMAN, &new_id("revert"), &ready.preview)
    {
        Ok(_) => {
            close(s, tx);
            s.reload();
        }
        Err(error) => {
            if let Some(review) = edit(s) {
                review.ready = None;
                review.error = Some(error.message);
            }
        }
    }
}
