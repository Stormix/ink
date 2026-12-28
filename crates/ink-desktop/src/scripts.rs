//! Scripts that generate or edit layers: presets, files, their inputs and explicit runs.
//!
//! Nothing here runs by itself. Opening a document, choosing a script and changing an input only
//! read the script's header.

mod form;
mod panel;
mod run;
mod shelf;

use std::cell::Cell;

use rune::{El, Icon, TextEdit, Tx};

use crate::state::Ink;
use form::Form;

pub use panel::{panel, section};
pub use shelf::{choose, open_file};

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        static $name: Icon = Icon {
            name: concat!("ink-scripts-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

icons! {
    SCRIPT "M6 3H15L19 7V21H6ZM10 11L8 13.5L10 16M14 11L16 13.5L14 16"
    BACK "M15 6L9 12L15 18"
    RELOAD "M19 12A7 7 0 1 1 16.5 6.6M17 3V7H13"
    KEEP "M7 4H17V20L12 16L7 20Z"
}

/// Where a script's inputs are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A script chosen in the panel.
    Panel,
    /// The script behind the selected frame, in the inspector.
    Layer,
}

#[derive(Default)]
pub struct State {
    /// The tab the forms belong to.
    tab: u64,
    chosen: Option<Form>,
    layer: Option<Form>,
    running: Option<Box<Form>>,
    other: Option<Other>,
    reveal: bool,
    shelf: shelf::Shelf,
    /// Set when the panel is built, so previews are only made once someone looks.
    watched: Cell<bool>,
    /// Takes keys that arrive for a field that is already gone.
    spare: TextEdit,
}

enum Other {
    Result(Box<Form>),
    Draft(Box<Form>),
}

impl State {
    fn swap(&mut self, tx: &mut Tx) {
        let Some(other) = self.other.take() else {
            return;
        };
        tx.blur();
        self.other = match other {
            Other::Result(form) => self.chosen.replace(*form).map(Box::new).map(Other::Draft),
            Other::Draft(form) => self.chosen.replace(*form).map(Box::new).map(Other::Result),
        };
        tx.scroll_to_instant("scripts", 0., 0.);
    }

    fn form_mut(&mut self, place: Place) -> Option<&mut Form> {
        match place {
            Place::Panel => self.chosen.as_mut(),
            Place::Layer => self.layer.as_mut(),
        }
    }
}

/// Follows the tab and the selection. True when something on screen changed.
pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    let mut changed = false;
    let state = &mut s.ext.scripts;
    if state.tab != s.tab_id {
        state.tab = s.tab_id;
        changed = state.chosen.take().is_some() | state.layer.take().is_some();
        state.running = None;
        state.other = None;
        state.reveal = false;
    }
    // The owner snapshot is adopted after the script completion callback.
    if std::mem::take(&mut state.reveal) {
        s.zoom_to(Some(&s.selection.clone()), 1.);
        changed = true;
    }
    if s.ext.scripts.watched.replace(false) {
        shelf::fill(s, tx.scale());
    }
    changed | follow(s)
}

/// Shows the inputs behind the selected frame.
fn follow(s: &mut Ink) -> bool {
    let found = s.single().and_then(|id| {
        let node = s.committed().document.nodes.get(id)?;
        Some((id.to_owned(), node.script.clone()?))
    });
    let state = &mut s.ext.scripts;
    let Some((id, generated)) = found else {
        return state.layer.take().is_some();
    };
    if state
        .layer
        .as_ref()
        .is_some_and(|form| form.is_for(&id, &generated))
    {
        return false;
    }
    let before = state.layer.take();
    state.layer = Some(Form::behind(id, generated, before));
    true
}

fn note(message: impl Into<String>) -> El {
    let k = &*crate::theme::kit();
    rune::text(message.into())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}
