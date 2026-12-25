//! Prototypes: links between screens on the canvas and in the inspector, and playing them.

mod inspect;
mod links;
mod player;

use ink_model::{CLICK, Document, Interaction, NodeDesign, Open as Entry};
use rune::Icon;
use serde_json::json;

use crate::{
    settings::{Action, Group, ready},
    state::{Ink, patch},
};

pub use inspect::section;
pub use links::{End, hover, is_over_handle, labels, overlay, pointer, wires};
pub use player::{capture, full, is_drawn, panel, poll};

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-prototype-", stringify!($name)),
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
    LINK "M4 5H10V11H4ZM14 13H20V19H14ZM10 8H15Q17 8 17 10V13"
    PLAY "M7 4.5L19 12L7 19.5Z"
    BACK "M15 6L9 12L15 18"
    RESTART "M5 5V10H10M5.5 10A8 8 0 1 1 4.5 14"
    LOCATE "M12 3V7M12 17V21M3 12H7M17 12H21M12 8.5A3.5 3.5 0 1 1 12 15.5A3.5 3.5 0 1 1 12 8.5Z"
    SHRINK "M9 4V9H4M20 9H15V4M15 20V15H20M4 15H9V20"
    MOTION "M3 8H12M3 12H9M3 16H12M17 7A5 5 0 1 1 17 17A5 5 0 1 1 17 7Z"
}

#[derive(Default)]
pub struct State {
    /// Links show on the canvas and can be drawn there.
    shown: bool,
    wire: Option<links::Wire>,
    /// The pointer is over the handle that starts a link.
    near: bool,
    player: Option<player::Player>,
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
        run: player::start,
    },
];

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

/// What a click on a layer does, counting what an instance gets from its component.
fn click(design: &NodeDesign) -> Option<&Entry<Interaction>> {
    design.interactions.get(CLICK)
}

/// Sets what a click on a layer does, or removes it. The edit began at `base`, so a link someone
/// else made since then conflicts with it.
fn set_click(s: &mut Ink, base: u64, id: &str, label: &str, interaction: Option<Interaction>) {
    let design = json!({ "interactions": { CLICK: interaction } });
    let commands = s.set(id, patch([("design", design)]));
    s.apply_from(base, label, commands);
}
