//! Paste HTML has an explicit entry point. Ordinary paste still goes through edit::paste.

mod destination;
mod ui;
pub use ui::dialog;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use ink_agent::web::{
    canvas::{Edit, Finalized},
    paste,
};
use ink_model::{Batch, Command, Document, Rect};
use rune::{ClipboardContent, Pixels, TextEdit, Tx};

use crate::{
    browser::{self, chromium},
    files, link,
    state::{HUMAN, Ink, new_id},
    tabs,
};
use destination::Destination;

const VIEWPORT: [u32; 2] = [1280, 800];
const INPUT: &str = "paste-html/markup";

#[derive(Default)]
pub struct State {
    input: TextEdit,
    destination: Option<Destination>,
    job: Option<Job>,
    review: Option<Review>,
    error: Option<String>,
    clipboard: u64,
    needs_browser: bool,
}

struct Job(Arc<AtomicBool>);

impl Drop for Job {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Review {
    edit: Finalized,
    image: Pixels,
    area: Rect,
}

impl Destination {
    fn capture(s: &Ink) -> Self {
        Self {
            home: s.at_home,
            tab: s.tab_id,
            document: s.full().id.clone(),
            page: s.page_id.clone(),
            revision: s.revision(),
        }
    }
}

pub fn open(s: &mut Ink, tx: &mut Tx) {
    if !s.at_home && !s.finish_drafts() {
        return;
    }
    s.open = None;
    s.ext.paste_html = State {
        destination: Some(Destination::capture(s)),
        needs_browser: chromium::program().is_none(),
        clipboard: s.ext.paste_html.clipboard.wrapping_add(1),
        ..Default::default()
    };
    tx.focus_when_shown(INPUT, false);
}

pub fn close(s: &mut Ink) {
    let state = &mut s.ext.paste_html;
    if state.destination.is_some() {
        *state = State {
            clipboard: state.clipboard.wrapping_add(1),
            ..Default::default()
        };
    }
}

pub fn poll(s: &mut Ink) -> bool {
    let Some(target) = &s.ext.paste_html.destination else {
        return false;
    };
    if !target.same_place(&Destination::capture(s)) {
        close(s);
        return true;
    }
    if s.ext.paste_html.needs_browser
        && s.ext.chromium.transfer.is_none()
        && chromium::program().is_some()
    {
        s.ext.paste_html.needs_browser = false;
        return true;
    }
    false
}

fn clipboard(s: &mut Ink, tx: &mut Tx) {
    let state = &mut s.ext.paste_html;
    state.clipboard = state.clipboard.wrapping_add(1);
    let request = state.clipboard;
    tx.read_clipboard(
        move |s: &mut Ink, content: &ClipboardContent, tx: &mut Tx| {
            let state = &mut s.ext.paste_html;
            if state.clipboard != request
                || state.destination.is_none()
                || state.job.is_some()
                || state.review.is_some()
            {
                return;
            }
            let markup = destination::fragment(content.text(), content.html());
            if markup.trim().is_empty() {
                state.error = Some("Copy HTML or select part of a web page first.".into());
                return;
            }
            state.input = TextEdit::new(markup);
            state.error = None;
            tx.focus_when_shown(INPUT, false);
        },
    );
}

fn preview(s: &mut Ink, tx: &mut Tx) {
    let destination = Destination::capture(s);
    let state = &mut s.ext.paste_html;
    if state.job.is_some()
        || state.review.is_some()
        || state.input.text.trim().is_empty()
        || !state
            .destination
            .as_ref()
            .is_some_and(|target| target.same_place(&destination))
    {
        return;
    }
    let Some(program) = chromium::program() else {
        state.needs_browser = true;
        return;
    };
    tx.blur();
    let raw = state.input.text.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    state.job = Some(Job(cancel.clone()));
    state.error = None;
    state.destination = Some(destination.clone());
    let document = (!destination.home).then(|| s.full().clone());
    let check = cancel.clone();
    s.link.run(
        move || {
            let (page, base) = destination.address();
            link::guard(|| {
                Ok(paste::preview(
                    program,
                    &raw,
                    VIEWPORT,
                    page,
                    base,
                    document.as_deref(),
                    &cancel,
                ))
            })
            .unwrap_or_else(|error| Err(error.to_string()))
        },
        move |s, result, _| {
            if check.load(Ordering::Relaxed) {
                return;
            }
            s.ext.paste_html.job = None;
            match result.and_then(|edit| review(s, edit)) {
                Ok(review) => s.ext.paste_html.review = Some(review),
                Err(error) => s.ext.paste_html.error = Some(error),
            }
        },
    );
}

const CHANGED: &str = "The destination changed. Preview the HTML again before adding layers.";

fn review(s: &Ink, mut edit: Edit) -> Result<Review, String> {
    let destination = s.ext.paste_html.destination.as_ref().ok_or(CHANGED)?;
    if !destination.current(&Destination::capture(s))
        || destination.address() != (&*edit.page, edit.base)
    {
        return Err(CHANGED.into());
    }
    let image = edit.preview.take().ok_or("Chromium returned no preview.")?;
    let image = Pixels::from_rgba(image.width, image.height, image.rgba);
    let empty;
    let doc = if destination.home {
        empty = Document::default();
        &empty
    } else {
        s.full().as_ref()
    };
    let mut edit = edit.finalize(&doc.design.variables);
    let root = edit
        .commands
        .iter_mut()
        .find_map(|command| match command {
            Command::Create { node, .. } if node.id == edit.root => Some(node),
            _ => None,
        })
        .ok_or("No visible layers to add.")?;
    let mut area = Rect {
        x: 0.,
        y: 0.,
        width: root.width,
        height: root.height,
    };
    if !destination.home {
        area = browser::free_space(s, area);
        root.x = area.x;
        root.y = area.y;
    }
    Ok(Review { edit, image, area })
}

fn back(s: &mut Ink, tx: &mut Tx) {
    s.ext.paste_html.review = None;
    s.ext.paste_html.error = None;
    tx.focus_when_shown(INPUT, false);
}

fn confirm(s: &mut Ink, tx: &mut Tx) {
    let Some(destination) = s.ext.paste_html.destination.clone() else {
        return;
    };
    let Some(review) = s.ext.paste_html.review.take() else {
        return;
    };
    if !destination.current(&Destination::capture(s)) {
        s.ext.paste_html.error = Some(CHANGED.into());
        tx.focus_when_shown(INPUT, false);
        return;
    }
    let (page, base_revision) = destination.address();
    let edit = review.edit;
    if destination.home {
        let batch = Batch {
            author: HUMAN.into(),
            request_id: new_id("paste-html"),
            base_revision,
            label: edit.label,
            commands: edit.commands,
        };
        // Publish the draft only after the complete undoable edit succeeds.
        let result = files::create(&s.library, Document::default()).and_then(|owner| {
            owner
                .apply_current(page, batch, None)
                .map_err(|error| error.message)?;
            Ok(owner)
        });
        let owner = match result {
            Ok(owner) => owner,
            Err(error) => {
                s.ext.paste_html.error = Some(error);
                return;
            }
        };
        close(s);
        let id = tabs::add(
            s,
            files::Loaded {
                owner,
                notes: vec![],
            },
        );
        if s.tab_id != id {
            return;
        }
    } else if !s.commit_exact(base_revision, &edit.label, edit.commands) {
        s.ext.paste_html.error = Some(CHANGED.into());
        return;
    }
    close(s);
    tx.blur();
    s.select(vec![edit.root]);
    if let Some(area) = s.bounds(&s.selection) {
        s.set_camera(s.view.fit(area, s.insets(), 1.));
    }
}
