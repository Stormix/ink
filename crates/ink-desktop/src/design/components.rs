//! The list of components to insert, from this design and its libraries.

mod previews;

use std::{borrow::Cow, collections::HashMap, ops::Range, time::Duration};

use ink_model::{ComponentHit, Document};
use rune::{El, GrowthSpec, Key, ScrollSpec, Tx, col, row, text};

use super::{
    Found, REFRESH, RETURN, back_to_instance, can_go_back, item, menu, note, search_input, small,
};
use crate::{
    edit, icons,
    icons::icon,
    layers::Component,
    settings::{Action, shortcut_label, t, tf},
    state::{Ink, LeftTab},
    theme::space::EDGE,
    theme::{ink, kit},
    widgets::{mini, search_shell},
};

const TOP: f32 = crate::layers::FIND_HEIGHT;
const LIST: &str = "components";
const VIEW: &str = "component-view";
const SEARCH: &str = "design/search";

#[derive(Default)]
pub(super) struct State {
    gallery: Option<bool>,
    popular: bool,
    revision: Option<u64>,
    query: String,
    rows: Vec<Entry>,
    seen: Range<usize>,
    active: Option<String>,
    over_card: bool,
    pictures: previews::Cache,
}

enum Entry {
    Group(String),
    Master(ComponentHit, usize),
}

impl Entry {
    fn height(&self, gallery: bool) -> f32 {
        match self {
            Self::Group(_) => 29.,
            Self::Master(..) if gallery => 100.,
            Self::Master(..) => 34.,
        }
    }

    fn key(&self) -> String {
        match self {
            Self::Group(title) => format!("group/{title}"),
            Self::Master(hit, _) => format!("component/{}", hit.id),
        }
    }
}

impl State {
    fn gallery(&self) -> bool {
        self.gallery.unwrap_or_else(|| ink().wet.is_some())
    }

    fn refresh(&mut self, doc: &Document, query: &str) -> bool {
        if self.revision == Some(doc.revision) && self.query == query {
            return false;
        }
        let mut uses: HashMap<&str, usize> = HashMap::new();
        for node in doc.nodes.values() {
            let inside = node
                .design
                .replacements
                .values()
                .flat_map(|content| content.nodes.values())
                .filter_map(|inner| inner.master.as_deref());
            for master in node.master.as_deref().into_iter().chain(inside) {
                *uses.entry(master).or_default() += 1;
            }
        }
        let count = |hit: &ComponentHit| uses.get(hit.id.as_str()).copied().unwrap_or(0);
        let mut hits = doc.search_components(query);
        if self.popular {
            // Keep the next click in place when insertion changes the counts.
            let mut ranks = HashMap::new();
            if self.revision.is_some() && self.query == query {
                for (i, row) in self.rows.iter().enumerate() {
                    if let Entry::Master(hit, _) = row {
                        ranks.insert(hit.id.as_str(), i);
                    }
                }
            }
            hits.sort_by_key(|hit| {
                (
                    ranks.get(hit.id.as_str()).copied().unwrap_or(usize::MAX),
                    std::cmp::Reverse(count(hit)),
                )
            });
        } else {
            hits.sort_by(|a, b| a.library.cmp(&b.library));
        }
        let groups = !self.popular && hits.iter().any(|hit| hit.library.is_some());
        let mut group = None;
        self.rows.clear();
        for hit in hits {
            if groups && group.as_ref() != Some(&hit.library) {
                self.rows.push(Entry::Group(
                    hit.library
                        .clone()
                        .unwrap_or_else(|| t("This design").into()),
                ));
                group = Some(hit.library.clone());
            }
            let n = count(&hit);
            self.rows.push(Entry::Master(hit, n));
        }
        if self.query != query {
            self.dismiss();
        }
        self.query = query.to_owned();
        self.revision = Some(doc.revision);
        true
    }

    fn dismiss(&mut self) {
        self.active = None;
        self.over_card = false;
    }

    fn show(&mut self, id: &str, on: bool) {
        if on {
            self.active = Some(id.to_owned());
        } else if self.active.as_deref() == Some(id) && !self.over_card {
            self.dismiss();
        }
    }
}

fn focus_row(s: &Ink, from: Option<usize>, down: bool, tx: &mut Tx) {
    let rows = &s.ext.design.components.rows;
    let start = from.map_or(0, |i| if down { i + 1 } else { i });
    let master = |row: &&Entry| matches!(row, Entry::Master(..));
    let next = if down {
        rows.iter().skip(start).find(master)
    } else {
        rows.iter().take(start).rev().find(master)
    };
    if let Some(row) = next {
        tx.scroll_into_view(row.key());
        tx.focus(row.key(), true);
    } else if !down {
        tx.focus(SEARCH, true);
    }
}

pub(super) fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    if !s.layers_open || s.left_tab != LeftTab::Components || s.at_home {
        let state = &mut s.ext.design.components;
        state.dismiss();
        state.revision = None;
        return false;
    }
    let doc = s.full().clone();
    let design = &mut s.ext.design;
    let state = &mut design.components;
    let changed = state.refresh(&doc, design.search.text.trim());
    if design.menu.is_some()
        || !super::manager::dialogs_closed(s)
        || s.open.is_some()
        || s.confirm.is_some()
        || crate::settings::is_open(s)
    {
        s.ext.design.components.dismiss();
    }
    previews::request(s, tx.scale());
    changed
}

fn view(s: &Ink, layer: &mut Vec<El>) -> El {
    let state = &s.ext.design.components;
    let (gallery, popular) = (state.gallery(), state.popular);
    let label = t("Component view");
    let mut trigger = small(&icons::IMAGE, label);
    if gallery {
        trigger = trigger.fill(kit().c.hover);
    }
    menu(s, layer, VIEW.into(), label, trigger, |mut menu| {
        for (name, on) in [("List", false), ("Previews", true)] {
            menu = menu.item(
                item(t(name), move |s, tx| {
                    let state = &mut s.ext.design.components;
                    if on != state.gallery() {
                        let top = state
                            .rows
                            .iter()
                            .take(state.seen.start)
                            .map(|row| row.height(on))
                            .sum();
                        state.gallery = Some(on);
                        tx.scroll_to_instant(LIST, 0., top);
                    }
                })
                .checked(gallery == on),
            );
        }
        menu.separator().item(
            item(t("Most used"), move |s, tx| {
                let state = &mut s.ext.design.components;
                state.popular = !popular;
                state.revision = None;
                tx.scroll_to_instant(LIST, 0., 0.);
            })
            .checked(popular),
        )
    })
}

pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let state = &s.ext.design;
    state.watched.set(true);
    let changed = state
        .libraries
        .values()
        .any(|found| matches!(found, Found::Known { pending: true, .. }));
    let mut bar = row()
        .h(TOP)
        .px(EDGE)
        .pt(12.)
        .pb(8.)
        .gap(4.)
        .items_center()
        .child(
            search_shell(
                search_input(&state.search, SEARCH, t("Find a component"), |s| {
                    &mut s.ext.design.search
                })
                .on_input_key(|s: &mut Ink, e, tx| {
                    if e.key != Key::Down {
                        return false;
                    }
                    focus_row(s, None, true, tx);
                    true
                })
                .label(t("Find a component")),
            )
            .grow(1.)
            .min_w(0.),
        );
    bar = bar.child(view(s, layer)).child(mini(
        "manage-variables".into(),
        &super::BOUND,
        "Variables and styles",
        super::manager::open,
    ));
    if can_go_back(s) {
        bar = bar.child(mini(
            "back-to-instance".into(),
            &RETURN,
            t("Back to instance"),
            back_to_instance,
        ));
    }
    if changed {
        bar = bar.child(mini(
            "load-libraries".into(),
            &REFRESH,
            t("A library changed. Refresh"),
            super::refresh_libraries,
        ));
    }

    let browser = &state.components;
    let list = if browser.rows.is_empty() {
        let query = state.search.text.trim();
        let empty = note(if query.is_empty() {
            let keys = shortcut_label(Action::binding("make-component"));
            if keys.is_empty() {
                t("Select a layer and choose Create component.").to_owned()
            } else {
                tf(
                    "Select a layer and press {0} to make a component you can reuse.",
                    &[&keys],
                )
            }
        } else {
            tf("Nothing matches {0}.", &[query])
        });
        col().px(EDGE).py(4.).child(empty.font(k.ty.ui))
    } else {
        col()
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                browser.rows.len(),
                if browser.gallery() { 100. } else { 34. },
                |s: &Ink, i| Cow::Owned(s.ext.design.components.rows[i].key()),
                |s: &Ink, i| match &s.ext.design.components.rows[i] {
                    Entry::Master(hit, count) => line(s, i, hit, *count),
                    Entry::Group(title) => row().h(29.).px(EDGE).pt(8.).pb(4.).child(
                        text(title.clone())
                            .font(kit().ty.small_medium)
                            .color(kit().c.text_muted)
                            .help_when_truncated(title)
                            .truncate(),
                    ),
                },
            )
            .virtual_row_estimates(|s: &Ink, i| {
                let state = &s.ext.design.components;
                state.rows[i].height(state.gallery())
            })
            .on_visible_rows(|s: &mut Ink, range| {
                let state = &mut s.ext.design.components;
                if state.seen == range {
                    return false;
                }
                state.seen = range;
                true
            })
    };
    previews::overlay(s, layer);
    col().w_full().grow(1.).min_h(0.).child(bar).child(
        k.scroll_bar(
            col()
                .key(LIST)
                .focus_group()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .pt(4.)
                .pb(12.)
                .scroll(ScrollSpec::default())
                .child(list),
        ),
    )
}

fn line(s: &Ink, index: usize, hit: &ComponentHit, uses: usize) -> El {
    let k = &*kit();
    let gallery = s.ext.design.components.gallery();
    let (insert, show) = (hit.id.clone(), hit.id.clone());
    let mut caption = row()
        .items_center()
        .gap(8.)
        .h(if gallery { 26. } else { 34. });
    if !gallery {
        caption = caption.child(icon(&icons::COMPONENT, 16.).color(ink().component));
    }
    let caption = caption
        .child(
            text(hit.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(
            text(uses.to_string())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .help(t("Instances")),
        )
        .child(mini(
            format!("show/{show}"),
            &super::SOURCE,
            t("Go to component"),
            move |s, _| {
                s.ext.design.components.dismiss();
                let from = (s.tab_id, s.single().map(str::to_owned));
                if s.reveal_layer(&show)
                    && let (tab, Some(id)) = from
                {
                    super::remember(s, tab, id);
                }
            },
        ));
    let mut content = col()
        .mx(8.)
        .px(8.)
        .radius(k.radius.sm)
        .role("button")
        .label(tf("Insert {0}", &[&hit.name]))
        .focusable(true)
        .focus_ring(1., -1., k.c.border_focus)
        .keyboard_focus_only()
        .press_on_return()
        .on_key(move |s: &mut Ink, e, tx| {
            if !matches!(e.key, Key::Up | Key::Down) {
                return false;
            }
            focus_row(s, Some(index), e.key == Key::Down, tx);
            true
        })
        .cursor(rune::Cursor::Grab)
        .drag_payload(Component(hit.id.clone()))
        .on_payload_drag_start(|s: &mut Ink, _, _| s.ext.design.components.dismiss())
        .hover_delays(Duration::from_millis(300), Duration::from_millis(140))
        .on_hover_change({
            let id = hit.id.clone();
            move |s: &mut Ink, on, _| s.ext.design.components.show(&id, on)
        })
        .on_focus_change({
            let id = hit.id.clone();
            move |s: &mut Ink, on, _| s.ext.design.components.show(&id, on)
        })
        .on_press(move |s: &mut Ink| {
            s.ext.design.components.dismiss();
            let at = s.view.to_world(s.view.size.map(|side| side / 2.));
            edit::instantiate(s, &insert, at);
        });
    if gallery {
        content = content.h(100.).py(4.).child(previews::tile(s, &hit.id));
    }
    let content = content.child(caption);
    if ink().wet.is_none() {
        return content
            .hover(k.c.hover)
            .drag_preview_label(hit.name.as_str());
    }
    let id = hit.id.clone();
    let name = hit.name.clone();
    let content = content.drag_preview(move |s: &Ink| previews::drag(s, &id, &name));
    let key = format!("component/{}/{}", s.tab_id, hit.id);
    if gallery {
        crate::wet::edged_row(key, |edge| content.children(edge))
    } else {
        crate::wet::row(key, k.c.bg_base, k.c.text_base, content)
    }
}
