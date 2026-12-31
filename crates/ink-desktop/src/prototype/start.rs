//! Pick a starting screen without changing the designer's page or selection.

use ink_scene::play;
use rune::{El, Tx, row, text};
use rune_kit::{Menu, MenuItem};
use serde_json::json;

use super::{player, recording};
use crate::{
    exports,
    settings::{t, tf},
    state::{Ink, Open, patch},
    theme::{ink, kit, menu_kit},
};

pub(super) fn labels(s: &Ink, out: &mut Vec<El>) {
    let k = kit();
    let selected = s.single().and_then(|id| s.shown().ancestry(id).last());
    let screens = s.shown().document.roots.iter().filter_map(|id| {
        s.shown()
            .item(id)
            .filter(|item| item.visible && !item.node.component && s.full().is_screen(id))
    });
    let first = screens
        .clone()
        .find(|item| item.node.design.start().is_some())
        .or_else(|| screens.clone().next());
    for item in screens {
        let id = item.node.id.clone();
        let start =
            item.node.design.start().is_some() || first.is_some_and(|first| first.node.id == id);
        if !start && selected != Some(id.as_str()) {
            continue;
        }
        let [x, y, w, h] = s.view.rect(item.bounds);
        let width = if start { 62. } else { 74. };
        let label = if start { t("Start") } else { t("Start here") };
        let title = name(&item.node).to_owned();
        let action = if start {
            "Play from {0}"
        } else {
            "Set {0} as a starting point"
        };
        let color = if start { ink().canvas } else { k.c.text_base };
        out.push(
            row()
                .key(format!("prototype-start/{id}"))
                .absolute(
                    x + (w - width) * 0.5,
                    y + h
                        + if selected == Some(id.as_str()) {
                            36.
                        } else {
                            8.
                        },
                )
                .size(width, 24.)
                .gap(4.)
                .items_center()
                .justify_center()
                .fill(if start { k.c.text_base } else { ink().field })
                .children(start.then(|| crate::icons::icon(&super::PLAY, 12.).color(color)))
                .child(text(label).font(k.ty.small_medium).color(color).truncate())
                .label(tf(action, &[&title]))
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if !s.finish_drafts() {
                        return;
                    }
                    if start {
                        s.cancel_preview();
                        Intent::Play.run(s, tx, &id);
                    } else {
                        let value = json!({"prototype":{"start":{"name":title}}});
                        s.apply(
                            t("Set starting point"),
                            s.set(&id, patch([("design", value)])),
                        );
                    }
                }),
        );
    }
}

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
    crate::wet::pour_overlay(menu, &menu_kit(), layer);
}
