//! Pick a starting screen without changing the designer's page or selection.

use ink_scene::play;
use rune::{El, Tx};
use rune_kit::{Menu, MenuItem};

use super::{player, recording};
use crate::{
    exports,
    settings::t,
    state::{Ink, Open},
    theme::menu_kit,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Intent {
    Play,
    Export,
    Record,
}

fn selected(s: &Ink) -> Option<String> {
    let scene = &s.committed().scene;
    let mut ids = s.selection.iter();
    let screen = play::screen_of(scene, ids.next()?)?;
    ids.all(|id| play::screen_of(scene, id).as_ref() == Some(&screen))
        .then_some(screen)
}

pub(crate) fn selected_name(s: &Ink) -> Option<&str> {
    let screen = s.committed().scene.get(&selected(s)?)?;
    Some(name(&screen.node))
}

fn name(node: &ink_model::Node) -> &str {
    if node.name.trim().is_empty() {
        &node.id
    } else {
        &node.name
    }
}

impl Intent {
    fn key(self) -> &'static str {
        match self {
            Self::Play => "play-from",
            Self::Export => "export-from",
            Self::Record => "record-from",
        }
    }

    pub(crate) fn begin(self, s: &mut Ink, tx: &mut Tx) {
        if !s.finish_drafts() {
            return;
        }
        if self != Self::Export {
            s.cancel_preview();
        }
        if let Some(id) = selected(s) {
            self.run(s, tx, &id);
        } else {
            s.open = Some(Open::Select(self.key()));
        }
    }

    fn run(self, s: &mut Ink, tx: &mut Tx, id: &str) {
        s.open = None;
        let snapshot = s.owner.snapshot();
        if !play::shows(&snapshot.scene, id) {
            s.say(
                t("Screen unavailable"),
                t("Show the frame and give it a size"),
            );
            return;
        }
        if self == Self::Export {
            exports::export_clickable(s, tx, snapshot, id.to_owned());
            return;
        }
        if self == Self::Record && !snapshot.document.roots.iter().any(|root| root == id) {
            s.say(
                t("Can’t record this screen"),
                t("Choose a frame directly on the canvas"),
            );
            return;
        }
        player::open(s, id, tx, snapshot);
        if self == Self::Record {
            recording::record(s, tx);
        }
    }
}

pub(super) fn chooser(s: &Ink, layer: &mut Vec<El>) {
    use Intent::*;
    let Some(intent) = [Play, Export, Record]
        .into_iter()
        .find(|intent| s.open == Some(Open::Select(intent.key())))
    else {
        return;
    };
    let title = t(match intent {
        Play => "Play prototype from…",
        Export => "Export clickable HTML from…",
        Record => "Record a test from…",
    });
    let [width, height] = s.view.size;
    let mut menu = Menu::new(intent.key())
        .label(title)
        .group_label(title)
        .open(true)
        .min_width(300.)
        .max_width(400.)
        .at((width - 300.) / 2., height * 0.2)
        .on_close(|s: &mut Ink| s.open = None);
    let snapshot = s.owner.snapshot();
    let doc = &snapshot.document;
    let scene = &snapshot.scene;
    let mut screens: Vec<_> = doc
        .roots
        .iter()
        .filter(|id| play::shows(scene, id))
        .filter_map(|id| doc.nodes.get(id))
        .collect();
    screens.sort_by_key(|node| {
        (
            node.page_id != s.page_id,
            node.component,
            node.design.start().is_none(),
        )
    });
    if screens.is_empty() {
        menu = menu.group_label(t("Show a frame and give it a size"));
    }
    for node in screens {
        let id = node.id.clone();
        let page = doc.pages.iter().find(|p| p.id == node.page_id);
        let page = page.map_or("", |p| p.name.as_str());
        let item = MenuItem::new(name(node))
            .key(format!("start/{id}"))
            .description(page)
            .on_select_tx(move |s: &mut Ink, tx| intent.run(s, tx, &id));
        menu = menu.item(item);
    }
    menu.build_overlay(&menu_kit(), layer);
}
