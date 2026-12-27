//! Frames as an ordered deck: the slide list, presenting and PDF export.
//!
//! The deck covers every page, so it is read from the owner and not from the page on screen.

mod export;
mod list;
mod show;
mod thumbs;

use std::{cell::Cell, sync::Arc};

use ink_model::{Command, Document, Kind};
use ink_scene::{Scene, deck};
use rune::{Cx, El, Icon, Key, KeyEvent, Tx};
use serde_json::json;

use crate::state::{Ink, patch};

pub use export::{all as export_all, selected as export_selected};
pub use list::panel;

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-slides-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

icons! {
    PLAY "M7 4.5L19 12L7 19.5Z"
    EXPORT "M12 4V15M7.5 10.5L12 15L16.5 10.5M4 19.5H20"
    PREVIOUS "M15 6L9 12L15 18"
    NEXT "M9 6L15 12L9 18"
    FIT "M4 9V4H9M15 4H20V9M20 15V20H15M9 20H4V15"
    ACTUAL "M6 8L8.5 6V18M15.5 8L18 6V18M12 9.5V9.6M12 14.5V14.6"
}

#[derive(Default)]
pub struct State {
    /// The tab everything here belongs to. Two open files can carry the same document ID.
    tab: u64,
    deck: Option<Deck>,
    /// Slides chosen in the list, which export and reordering act on.
    picked: Vec<String>,
    /// The slide a drag would land next to, and whether it lands after it.
    drop: Option<(String, bool)>,
    thumbs: thumbs::Thumbs,
    show: Option<show::Show>,
    exporting: bool,
    /// Set when the list is built, so thumbnails are only drawn while someone can see them.
    watched: Cell<bool>,
    full_screen: Cell<bool>,
}

/// The deck at one revision.
struct Deck {
    document: Arc<Document>,
    scene: Arc<Scene>,
    slides: Vec<Slide>,
}

struct Slide {
    id: String,
    name: String,
    /// Named only when the document has more than one page.
    page: Option<String>,
    size: [f32; 2],
    /// Hidden frames, and ones without a size, keep their place but are left out of the show and
    /// the PDF.
    visible: bool,
}

impl Deck {
    fn new(document: Arc<Document>, scene: Arc<Scene>) -> Self {
        let slides = deck::order(&document)
            .into_iter()
            .filter_map(|id| {
                let item = scene.get(&id)?;
                let mut root = item;
                while let Some(parent) = &root.parent {
                    root = scene.get(parent)?;
                }
                let page = document
                    .pages
                    .iter()
                    .find(|page| document.pages.len() > 1 && page.id == root.node.page_id);
                Some(Slide {
                    name: item.node.name.clone(),
                    page: page.map(|page| page.name.clone()),
                    size: [item.local.width, item.local.height].map(|side| side.max(1.)),
                    visible: item.visible && item.local.width > 0. && item.local.height > 0.,
                    id,
                })
            })
            .collect();
        Self {
            document,
            scene,
            slides,
        }
    }

    fn get(&self, id: &str) -> Option<&Slide> {
        self.slides.iter().find(|slide| slide.id == id)
    }

    fn ids(&self) -> Vec<String> {
        self.slides.iter().map(|slide| slide.id.clone()).collect()
    }

    /// What is presented and exported.
    fn visible(&self) -> Vec<String> {
        let shown = self.slides.iter().filter(|slide| slide.visible);
        shown.map(|slide| slide.id.clone()).collect()
    }
}

impl State {
    fn slides(&self) -> &[Slide] {
        self.deck.as_ref().map_or(&[], |deck| &deck.slides)
    }
}

pub fn count(s: &Ink) -> usize {
    s.ext.slides.slides().len()
}

/// Brings the deck up to the owner's document. True when it changed.
fn refresh(s: &mut Ink) -> bool {
    if s.ext.slides.tab != s.tab_id {
        s.ext.slides = State {
            tab: s.tab_id,
            ..State::default()
        };
    }
    let revision = s.owner.revision();
    let state = &mut s.ext.slides;
    let current = state.deck.as_ref();
    if current.is_some_and(|deck| deck.document.revision == revision) {
        return false;
    }
    let snapshot = s.owner.snapshot();
    let deck = Deck::new(snapshot.document, snapshot.scene);
    state.picked.retain(|id| deck.get(id).is_some());
    if let Some(previous) = state.deck.replace(deck) {
        s.renderer.discard(previous);
    }
    true
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    if s.ext.slides.tab != s.tab_id {
        show::stop(s, tx);
    }
    let refreshed = refresh(s);
    let presented = show::poll(s, refreshed, now, tx);
    thumbs::request(s, tx.scale());
    refreshed || presented
}

pub fn presenting(s: &Ink) -> bool {
    s.ext.slides.show.is_some()
}

/// The show, which takes the whole window while it runs.
pub fn view(s: &Ink, cx: &mut Cx<Ink>) -> Option<El> {
    s.ext.slides.full_screen.set(cx.is_full_screen());
    show::view(s)
}

/// Runs before every other shortcut. Takes F5 to start, and everything while presenting.
pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.ext.slides.show.is_some() {
        return show::key(s, e, tx);
    }
    let starts = e.key == Key::Function(5) && !e.mods.cmd && !e.mods.alt;
    if !starts || s.confirm.is_some() {
        return false;
    }
    if e.mods.shift {
        present_here(s, tx);
    } else {
        present(s, tx);
    }
    true
}

/// Presents from the first slide.
pub fn present(s: &mut Ink, tx: &mut Tx) {
    show::start(s, None, tx);
}

/// Presents from the slide picked in the list, or the one the canvas selection is in.
pub fn present_here(s: &mut Ink, tx: &mut Tx) {
    refresh(s);
    let state = &s.ext.slides;
    let from = state.picked.first().cloned().or_else(|| {
        let deck = state.deck.as_ref()?;
        let selected = s.selection.first()?;
        s.shown()
            .ancestry(selected)
            .find(|id| deck.get(id).is_some())
            .map(str::to_owned)
    });
    show::start(s, from, tx);
}

/// Commits a new order as one undo step.
fn arrange(s: &mut Ink, label: &str, slides: Vec<String>) {
    let same = s.ext.slides.deck.as_ref().is_some_and(|deck| {
        let explicit = !deck.document.slides.is_empty();
        deck.ids() == slides || (!explicit && slides.is_empty())
    });
    if same || !s.finish_drafts() {
        return;
    }
    let patch = patch([("slides", json!(slides))]);
    s.apply(label, vec![Command::SetDocument { patch }]);
    refresh(s);
}

/// Puts `moved` next to `target`, in the order they already have.
fn relocate(order: &[String], moved: &[String], target: &str, after: bool) -> Vec<String> {
    let Some(at) = order.iter().position(|id| id == target) else {
        return order.to_vec();
    };
    let (before, behind) = order.split_at(at + usize::from(after));
    let stays = |id: &&String| !moved.contains(id);
    before
        .iter()
        .filter(stays)
        .chain(order.iter().filter(|id| moved.contains(id)))
        .chain(behind.iter().filter(stays))
        .cloned()
        .collect()
}

fn move_next_to(s: &mut Ink, moved: &[String], target: &str, after: bool) {
    let Some(deck) = &s.ext.slides.deck else {
        return;
    };
    let order = relocate(&deck.ids(), moved, target, after);
    arrange(s, "Reorder slides", order);
}

/// Moves the picked slides one place up or down.
fn step(s: &mut Ink, down: bool) {
    let state = &s.ext.slides;
    let slides = state.slides();
    let mut picked = (0..slides.len()).filter(|&i| state.picked.contains(&slides[i].id));
    let edge = if down {
        picked.next_back().map(|last| last + 1)
    } else {
        picked.next().and_then(|first| first.checked_sub(1))
    };
    let Some(target) = edge.and_then(|at| slides.get(at)) else {
        return;
    };
    let (target, picked) = (target.id.clone(), state.picked.clone());
    move_next_to(s, &picked, &target, down);
}

fn remove(s: &mut Ink) {
    let state = &s.ext.slides;
    if state.picked.is_empty() {
        return;
    }
    let Some(deck) = &state.deck else { return };
    let mut left = deck.ids();
    left.retain(|id| !state.picked.contains(id));
    if left.is_empty() {
        s.say(
            "A deck keeps at least one slide",
            "Hide a frame to leave it out of the show and the PDF",
        );
        return;
    }
    arrange(s, "Remove from deck", left);
}

/// Frames selected on the canvas that aren't slides yet.
fn addable(s: &Ink) -> Vec<String> {
    let Some(deck) = &s.ext.slides.deck else {
        return vec![];
    };
    let frame = |id: &str| {
        let node = deck.document.nodes.get(id);
        node.is_some_and(|node| node.kind == Kind::Frame)
    };
    s.selection
        .iter()
        .filter(|id| frame(id) && deck.get(id).is_none())
        .cloned()
        .collect()
}

/// Adds the frames selected on the canvas after the picked slides, or at the end.
fn add(s: &mut Ink) {
    let added = addable(s);
    let state = &s.ext.slides;
    let (Some(deck), false) = (&state.deck, added.is_empty()) else {
        return;
    };
    let mut order = deck.ids();
    let at = order
        .iter()
        .rposition(|id| state.picked.contains(id))
        .map_or(order.len(), |at| at + 1);
    order.splice(at..at, added.iter().cloned());
    arrange(s, "Add to deck", order);
    s.ext.slides.picked = added;
}
