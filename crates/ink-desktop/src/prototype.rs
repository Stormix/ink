//! Prototypes: links between screens on the canvas and in the inspector, and playing them.

mod button;
mod fold;
mod inspect;
mod links;
mod player;
pub mod posing;
mod recording;
mod start;

use ink_model::{Document, Interaction};
use rune::Icon;
use serde_json::json;

use crate::{
    settings::{Action, Group, ready},
    state::{Ink, patch},
};

pub use crate::icons::PLAY;
pub(crate) use button::insert::new_button;
pub use inspect::{
    checkbox, finish as finish_typing, section, states::is_set as has_states, text_box,
};
pub use links::{End, cancel_drag, hover, is_over_handle, labels, overlay, pointer, wires};
pub use player::{capture, full, is_drawn, is_full, panel, ready as can_play};
pub use recording::watch;
pub(crate) use start::{Intent, selected_name};

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-prototype-", stringify!($name)),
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
    BACK "M15 6L9 12L15 18"
    RESTART "M5 5V10H10M5.5 10A8 8 0 1 1 4.5 14"
    LOCATE "M12 3V7M12 17V21M3 12H7M17 12H21M12 8.5A3.5 3.5 0 1 1 12 15.5A3.5 3.5 0 1 1 12 8.5Z"
    SHRINK "M9 4V9H4M20 9H15V4M15 20V15H20M4 15H9V20"
    OPTIONS "M4 7H10M14 7H20M12 5V9M4 17H8M12 17H20M10 15V19"
}

#[derive(Default)]
pub struct State {
    /// Links show on the canvas and can be drawn there.
    shown: bool,
    wire: Option<links::Wire>,
    links: links::Animation,
    fold: Option<fold::DragFold>,
    button: button::Preview,
    /// The pointer is over the handle that starts a link.
    near: bool,
    player: Option<player::Player>,
    /// How the recorded tests do.
    tests: recording::Tests,
    /// The state whose look is being edited.
    posing: Option<posing::Posing>,
    /// The place of the step being added in the inspector.
    adding: Option<String>,
    /// The trigger being added, and the layer it is for.
    more: Option<(String, String)>,
    /// What is typed in the inspector.
    field: Option<inspect::Editing>,
    /// Takes stray typing after the player closed.
    spare: rune::TextEdit,
}

pub const ACTIONS: &[Action] = &[
    Action {
        id: "prototype-links",
        title: "Show prototype links",
        group: Group::Prototype,
        keys: "Shift+E",
        words: "interaction connect connector arrow noodle wire flow navigate",
        ready: ready::document,
        run: |s, _| toggle_links(s),
    },
    Action {
        id: "play-prototype",
        title: "Play prototype",
        group: Group::Prototype,
        keys: "Ctrl+Alt+Enter",
        words: "preview run present interactive click through flow",
        ready: player::ready,
        run: |s, tx| Intent::Play.begin(s, tx),
    },
    Action {
        id: "record-test",
        title: "Record a test",
        group: Group::Prototype,
        keys: "",
        words: "recording another tests interaction player replay",
        ready: recording::ready,
        run: |s, tx| Intent::Record.begin(s, tx),
    },
];

pub fn poll(s: &mut Ink, now: f64, tx: &mut rune::Tx) -> bool {
    button::poll(s, now, tx)
        | player::poll(s, now, tx)
        | recording::poll(s, now, tx)
        | links::poll(s, now, tx)
}

/// Whether links are switched on.
pub fn links_shown(s: &Ink) -> bool {
    s.ext.prototype.shown
}

fn toggle_links(s: &mut Ink) {
    let state = &mut s.ext.prototype;
    state.shown = !state.shown;
    state.wire = None;
    state.near = false;
    if state.shown {
        links::shown(s);
    }
}

/// What a variant is called in lists.
fn variant_name(document: &Document, component: &str) -> Option<String> {
    let node = document
        .nodes
        .get(component)
        .filter(|node| node.component)?;
    let family = document.family_of(component);
    let label = family.and_then(|(_, family)| family.label(component));
    Some(label.unwrap_or_else(|| node.name.clone()))
}

/// Sets what a layer does on a trigger, or removes it. The edit began at `base`, so one that
/// someone else made since then conflicts with it.
fn set_trigger(
    s: &mut Ink,
    base: u64,
    (id, trigger): (&str, &str),
    label: &str,
    interaction: Option<Interaction>,
) {
    let design = json!({ "interactions": { trigger: interaction } });
    let commands = s.set(id, patch([("design", design)]));
    s.apply_from(base, label, commands);
}
