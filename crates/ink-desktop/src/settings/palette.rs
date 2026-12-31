//! The command palette searches both the editor and the current design.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::{Arc, Mutex, Weak},
};

use ink_model::Document;
use ink_script::{PRESETS, Preset};
use rune::{
    Chord, ChordKey, ChordMod, El, GrowthSpec, Icon, Key, Pixels, ScrollSpec, SurfaceFit, TextEdit,
    TextHighlight, Tx, col, el, row, text,
};
use rune_kit::{Dialog, search::Fold};

use super::{
    SEARCH,
    actions::{self, Action, Group, caps, perform},
    close, t, tf, tn,
};
use crate::{
    chat,
    icons::{self, icon},
    layers,
    state::{Ink, LeftTab},
    theme::{ink, kit},
    wet,
    widgets::search_input,
};

pub const INPUT: &str = "palette/query";
const ROW: f32 = 36.;
const PREVIEW: f32 = 218.;

/// Commands last run from here, newest first. They lead the list until something is typed.
static RECENT: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
const RECENTS: usize = 6;

impl Ink {
    pub fn search_design(&mut self, query: String, tx: &mut Tx) {
        super::open(self, super::Panel::Palette, tx);
        self.ext.settings.query = TextEdit::new(query);
        tx.scroll_into_view("palette/0");
    }
}

enum Target {
    Action(&'static Action),
    Preset(&'static Preset),
    Page(String),
    Layer(String, &'static Icon),
    Chat(u64),
    Ask(String),
    /// Look for what was typed among the layers.
    Layers(String),
}

struct Entry {
    target: Target,
    title: String,
    group: Cow<'static, str>,
    keys: Option<String>,
    /// Why it can’t be used now.
    blocked: Option<&'static str>,
    /// Parts of the title that match.
    found: Vec<Range<usize>>,
}

#[derive(Default)]
pub(super) struct Preview {
    busy: Cell<bool>,
    pointing: bool,
    image: Option<Picture>,
}

struct Picture {
    document: Weak<Document>,
    id: String,
    page: bool,
    pixels: Option<Pixels>,
}

impl Preview {
    pub(super) fn opened(&mut self) {
        self.pointing = false;
        self.image = None;
    }

    fn image(&self, s: &Ink, entry: &Entry) -> Option<El> {
        let (id, page) = match &entry.target {
            Target::Layer(id, _) => (id, false),
            Target::Page(id) => (id, true),
            _ => return None,
        };
        if let Some(picture) = &self.image
            && &picture.id == id
            && picture.page == page
            && std::ptr::eq(picture.document.as_ptr(), Arc::as_ptr(s.full()))
        {
            return Some(
                el().size(190., 276.)
                    .pixels_fit(picture.pixels.as_ref()?, SurfaceFit::Fit),
            );
        }
        // A fast sweep through the list needs at most one worker. Its completion
        // refreshes the view, which requests whichever row is current by then.
        if self.busy.get() {
            return None;
        }
        let snapshot = s.owner.snapshot();
        if snapshot.document.revision != s.revision() {
            return None;
        }
        let document = Arc::downgrade(s.full());
        let key = id.clone();
        let id = id.clone();
        self.busy.set(true);
        s.link.run(
            move || {
                if page {
                    let doc = snapshot.document.page_view(&id).ok()?;
                    let scene = ink_scene::resolve(&doc);
                    let area = scene.extent()?;
                    let scale = (380. / area.width).min(552. / area.height);
                    let data = ink_scene::raster(&doc, &scene, area, scale).ok()?;
                    let side = |n: f32| (f64::from(n) * f64::from(scale)).round() as u32;
                    return Some(Pixels::from_shared(
                        side(area.width),
                        side(area.height),
                        data.into(),
                    ));
                }
                let picture = ink_scene::thumbnail(&snapshot.scene, &id, [190., 276.], 2.).ok()?;
                Some(Pixels::from_shared(
                    picture.width,
                    picture.height,
                    picture.rgba,
                ))
            },
            move |s, pixels, _| {
                let preview = &mut s.ext.settings.preview;
                preview.busy.set(false);
                preview.image = Some(Picture {
                    document,
                    id: key,
                    page,
                    pixels,
                });
            },
        );
        None
    }
}

struct LayerMatches {
    document: Weak<Document>,
    query: String,
    rows: Vec<(usize, Rc<Entry>)>,
}

thread_local! {
    static LAYERS: RefCell<Option<LayerMatches>> = const { RefCell::new(None) };
}

fn layer_matches(s: &Ink, query: &str, words: &[&str]) -> LayerMatches {
    let doc = s.expanded_document();
    let mut rows = vec![];
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for node in s.full().nodes.values() {
        let nested = node
            .design
            .replacements
            .values()
            .flat_map(|slot| slot.nodes.values());
        for id in std::iter::once(node)
            .chain(nested)
            .filter_map(|n| n.master.as_deref())
        {
            *uses.entry(id).or_default() += 1;
        }
    }
    // Only roots store the page they belong to. Walk each tree once, including instances.
    let pages: HashMap<_, _> = doc.pages.iter().map(|p| (&p.id, p.name.as_str())).collect();
    let mut stack = vec![];
    for root in doc.roots.iter().rev() {
        let Some(page) = doc.nodes.get(root).and_then(|n| pages.get(&n.page_id)) else {
            continue;
        };
        stack.push(root);
        while let Some(id) = stack.pop() {
            let Some(node) = doc.nodes.get(id) else {
                continue;
            };
            stack.extend(&node.children);
            let title = if node.name.is_empty() { id } else { &node.name };
            let Some((score, found)) = rank(words, title, &[&node.id, &node.text]) else {
                continue;
            };
            let group = if node.component {
                let count = uses.get(id.as_str()).copied().unwrap_or(0);
                tn(count, "Component, used once", "Component, used {0} times")
            } else {
                tf("Layer in {0}", &[page])
            };
            let entry = Entry {
                target: Target::Layer(id.clone(), layers::glyph(s.committed(), node)),
                title: title.clone(),
                group: group.into(),
                keys: None,
                blocked: None,
                found,
            };
            rows.push((score * 2, Rc::new(entry)));
        }
    }
    LayerMatches {
        document: Arc::downgrade(doc),
        query: query.into(),
        rows,
    }
}

/// How well `words` match, lower being better, and where they are in the title.
fn rank(words: &[&str], title: &str, others: &[&str]) -> Option<(usize, Vec<Range<usize>>)> {
    let fold = Fold::default();
    let mut rank = 0;
    let mut found = vec![];
    for word in words {
        let hits = fold.find(title, word);
        let starts = |hit: &&Range<usize>| {
            let before = title[..hit.start].chars().next_back();
            before.is_none_or(|c| !c.is_alphanumeric())
        };
        let best = hits.iter().find(starts).or(hits.first());
        let alias = |other: &&str| {
            other
                .split_whitespace()
                .any(|alias| alias.eq_ignore_ascii_case(word))
        };
        rank += match best {
            Some(hit) if hit.start == 0 => 0,
            Some(hit) if starts(&hit) => 1,
            _ if others.iter().any(alias) => 2,
            Some(_) => 3,
            None if others.iter().any(|other| fold.contains(other, word)) => 5,
            None => return None,
        };
        found.extend(best.cloned());
    }
    // “export” finds “Export…” before the longer titles that start with it.
    let name = title.trim_end_matches('…').to_lowercase();
    let exact = name == words.join(" ").to_lowercase();
    Some((if exact { 0 } else { rank + 1 }, found))
}

fn entries(s: &Ink) -> Vec<Rc<Entry>> {
    let query = s.ext.settings.query.text.trim();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut out: Vec<_> = actions::all()
        .filter(|action| action.id != "palette")
        .filter_map(|action| {
            let title = t(action.title);
            let others = [action.title, action.words, action.group.title()];
            let (rank, found) = rank(&words, title, &others)?;
            let blocked = (action.ready)(s).err().map(t);
            let entry = Entry {
                target: Target::Action(action),
                title: title.to_owned(),
                group: action.group.title().into(),
                keys: action.shortcut(),
                blocked,
                found,
            };
            // Among equal matches, what can be used now comes first.
            Some((rank * 2 + usize::from(blocked.is_some()), Rc::new(entry)))
        })
        .collect();
    // Keep the unfiltered list focused on commands.
    if !words.is_empty() && !s.at_home {
        out.extend(PRESETS.iter().filter_map(|preset| {
            let title = t(preset.name);
            let group = t(preset.category);
            let others = [
                preset.id,
                preset.name,
                preset.category,
                group,
                "scripts presets",
            ];
            let (rank, found) = rank(&words, title, &others)?;
            let entry = Entry {
                target: Target::Preset(preset),
                title: title.to_owned(),
                group: group.into(),
                keys: None,
                blocked: None,
                found,
            };
            Some((rank * 2, Rc::new(entry)))
        }));
        out.extend(s.committed().document.pages.iter().filter_map(|page| {
            let (rank, found) = rank(&words, &page.name, &["page", t("Pages")])?;
            let entry = Entry {
                target: Target::Page(page.id.clone()),
                title: page.name.clone(),
                group: Group::Pages.title().into(),
                keys: None,
                blocked: (page.id == s.page_id).then(|| t("You are on this page")),
                found,
            };
            Some((
                rank * 2 + usize::from(entry.blocked.is_some()),
                Rc::new(entry),
            ))
        }));
        LAYERS.with_borrow_mut(|cache| {
            if cache.as_ref().is_none_or(|hits| {
                hits.query != query
                    || !std::ptr::eq(hits.document.as_ptr(), Arc::as_ptr(s.expanded_document()))
            }) {
                *cache = Some(layer_matches(s, query, &words));
            }
            if let Some(hits) = cache {
                out.extend(hits.rows.iter().cloned());
            }
        });
        out.extend(s.chat.search_chats().filter_map(|(id, title, agent)| {
            let (rank, found) = rank(&words, &title, &[t("Chat"), agent])?;
            let entry = Entry {
                target: Target::Chat(id),
                title,
                group: tf("Chat with {0}", &[agent]).into(),
                keys: None,
                blocked: None,
                found,
            };
            Some((rank * 2, Rc::new(entry)))
        }));
    }
    if words.is_empty() {
        let recent = RECENT.lock().unwrap();
        out.sort_by_key(|(rank, entry)| {
            let Target::Action(action) = entry.target else {
                return (recent.len(), *rank);
            };
            let at = recent.iter().position(|id| *id == action.id);
            (at.unwrap_or(recent.len()), *rank)
        });
    } else {
        out.sort_by_key(|(rank, _)| *rank);
    }
    let mut out: Vec<_> = out.into_iter().map(|(_, entry)| entry).collect();
    if !words.is_empty() && !s.at_home {
        out.push(Rc::new(Entry {
            target: Target::Layers(query.to_owned()),
            title: tf("Find “{0}” in layers", &[query]),
            group: Group::Selection.title().into(),
            keys: Action::find("find-layer").and_then(Action::shortcut),
            blocked: None,
            found: vec![],
        }));
        if let Some(agent) = s.chat.ask_agent() {
            out.push(Rc::new(Entry {
                target: Target::Ask(query.to_owned()),
                title: tf("Ask {0}: {1}", &[agent, query]),
                group: t("Starts a new chat").into(),
                keys: Some("Ctrl+Enter".into()),
                blocked: None,
                found: vec![],
            }));
        }
    }
    out
}

fn remember(id: &'static str) {
    let mut recent = RECENT.lock().unwrap();
    recent.retain(|other| *other != id);
    recent.insert(0, id);
    recent.truncate(RECENTS);
}

fn choose(s: &mut Ink, entry: &Entry, tx: &mut Tx) {
    // A blocked command stays listed with its reason, so there is nothing to close for.
    if entry.blocked.is_some() {
        return;
    }
    close(s);
    tx.blur();
    match &entry.target {
        Target::Action(action) => {
            remember(action.id);
            perform(s, action, tx);
        }
        Target::Preset(preset) => crate::scripts::choose(s, preset, tx),
        Target::Layers(query) => layers::find(s, query, tx),
        Target::Page(id) => crate::tabs_pages::show(s, id),
        Target::Layer(id, _) => {
            if s.reveal_layer(id) {
                layers::clear_find(s);
                super::show_tab(s, LeftTab::Layers);
            }
        }
        Target::Chat(id) => chat::open_chat(s, *id, tx),
        Target::Ask(query) => chat::draft_query(s, query, tx),
    }
}

fn move_cursor(s: &mut Ink, count: usize, by: isize, tx: &mut Tx) {
    if count == 0 {
        return;
    }
    let state = &mut s.ext.settings;
    state.preview.pointing = false;
    state.cursor = (state.cursor.min(count - 1) as isize + by).rem_euclid(count as isize) as usize;
    tx.scroll_into_view(format!("palette/{}", state.cursor));
}

fn search(s: &Ink) -> El {
    let k = &*kit();
    let wet = ink().wet.is_some();
    let placeholder = t(if s.at_home {
        "Search commands and settings"
    } else {
        "Search commands, layers, pages, chats, presets and settings"
    });
    row()
        .h(if wet { 58. } else { 48. })
        .shrink_by(0.)
        .px(if wet { 22. } else { 16. })
        .gap(8.)
        .items_center()
        .children((!wet).then(|| icon(&SEARCH, 16.).color(k.c.icon_muted)))
        .child(
            search_input(&s.ext.settings.query, INPUT, placeholder)
                .font(if wet {
                    rune::TextStyle {
                        size: k.text_size(16.),
                        ..k.ty.ui
                    }
                } else {
                    k.ty.ui
                })
                .on_edit(|s: &mut Ink| &mut s.ext.settings.query)
                .on_input_change(|s: &mut Ink, tx| {
                    s.ext.settings.cursor = 0;
                    s.ext.settings.preview.pointing = false;
                    tx.scroll_into_view("palette/0");
                }),
        )
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let rows = entries(s);
    let count = rows.len();
    let cursor = s.ext.settings.cursor.min(count.saturating_sub(1));
    let wide = ink().wet.is_some() && s.view.size[0] >= 680.;
    let preview = wide.then(|| {
        let picture = rows.get(cursor).map(|entry| {
            s.ext
                .settings
                .preview
                .image(s, entry)
                .unwrap_or_else(|| icon(glyph(entry), 60.).color(k.c.icon_base))
        });
        row()
            .key("palette/preview")
            .w(PREVIEW)
            .shrink_by(0.)
            .center()
            .fill(k.c.bg_base)
            .a11y_hidden()
            .children(picture)
    });
    let ask = rows
        .last()
        .filter(|entry| matches!(entry.target, Target::Ask(_)));
    let direct = wide && !s.ext.settings.query.text.trim().is_empty();
    let has_matches = rows
        .iter()
        .any(|entry| !matches!(entry.target, Target::Ask(_) | Target::Layers(_)));
    let footer_ask = ask.filter(|_| !direct || count > 8);
    let scroll_count = count - usize::from(footer_ask.is_some());
    let footer = footer_ask.map(|entry| {
        col()
            .w_full()
            .pt(7.)
            .pb(4.)
            .shrink_by(0.)
            .child(line(s, entry, scroll_count, cursor).key(format!("palette/{scroll_count}")))
    });
    let input = search(s);
    let list = if direct && !has_matches {
        let query = s.ext.settings.query.text.trim();
        let empty = text(tf("Nothing fits “{0}”", &[query]))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .truncate()
            .px(12.)
            .h(ROW);
        k.scroll_bar(
            col()
                .key("palette/list")
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .role("listbox")
                .label(t("Commands"))
                .child(empty)
                .children(rows.iter().enumerate().map(|(i, entry)| {
                    line(s, entry, i, cursor)
                        .key(format!("palette/{i}"))
                        .shrink_by(0.)
                })),
        )
    } else if rows.is_empty() {
        col().key("palette/empty").px(16.).py(16.).child(
            text(t("Nothing matches"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
    } else {
        k.scroll_bar(
            col()
                .key("palette/list")
                .grow(1.)
                .min_h(0.)
                .pb(if footer.is_some() { 0. } else { 4. })
                .scroll(ScrollSpec::default())
                .scroll_margin(8.)
                .role("listbox")
                .label(t("Commands"))
                .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(
                    scroll_count,
                    ROW,
                    |_: &Ink, i| Cow::Owned(format!("palette/{i}")),
                    move |s: &Ink, i| line(s, &rows[i], i, cursor),
                )),
        )
    };
    let results = col()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .child(list)
        .children(footer);
    let results = if let Some(preview) = preview {
        row()
            .w_full()
            .min_h(0.)
            .grow(1.)
            .px(8.)
            .pb(8.)
            .child(results)
            .child(preview)
    } else {
        results
    };
    let height = if wide { 370. } else { 430. };
    let body = col()
        .w_full()
        .h(height)
        // Before the search field, which would move its caret.
        .on_key_preview(move |s: &mut Ink, e, tx| {
            if s.ext.settings.query.is_composing() {
                return false;
            }
            if Chord::new(ChordKey::Char('f'))
                .with(ChordMod::Primary)
                .matches_tx(e, tx)
                && let Some(find) = entries(s)
                    .iter()
                    .find(|row| matches!(row.target, Target::Layers(_)))
            {
                choose(s, find, tx);
                return true;
            }
            match e.key {
                Key::Down => move_cursor(s, count, 1, tx),
                Key::Up => move_cursor(s, count, -1, tx),
                Key::PageDown => move_cursor(s, count, 8, tx),
                Key::PageUp => move_cursor(s, count, -8, tx),
                Key::Enter => {
                    let rows = entries(s);
                    let selected = if e.mods.cmd && !e.mods.alt && !e.mods.shift {
                        rows.last()
                            .filter(|entry| matches!(entry.target, Target::Ask(_)))
                    } else {
                        rows.get(s.ext.settings.cursor.min(rows.len().saturating_sub(1)))
                    };
                    if let Some(entry) = selected {
                        choose(s, entry, tx);
                    }
                }
                _ => return false,
            }
            true
        })
        .child(input)
        .child(results);
    Dialog::new("palette", t("Search commands"))
        .open(true)
        .header(false)
        .width(if wide { 640. } else { 560. })
        .fit()
        .body_padded(false)
        .child(body)
        .on_close(close)
        .build(k, layer);
    if wide && let Some(container) = layer.last_mut() {
        let top = (s.view.size[1] * 0.15).min((s.view.size[1] - height - 16.).max(16.));
        *container = std::mem::replace(container, col()).justify_start().pt(top);
    }
}

fn glyph(entry: &Entry) -> &'static Icon {
    match &entry.target {
        Target::Action(action) if action.id == "update-images" => &icons::IMPORT,
        Target::Action(action) => super::toolbar::glyph(action.id).unwrap_or(match action.group {
            Group::Settings => &icons::SETTINGS,
            Group::Components => &icons::COMPONENT,
            Group::Agents => &icons::AGENT,
            Group::Text => &icons::TEXT,
            Group::Pages => &icons::PANELS,
            Group::Selection => &icons::SELECT,
            Group::Prototype => &icons::PLAY,
            _ => &icons::KEYBOARD,
        }),
        Target::Preset(_) => &icons::CODE,
        Target::Page(_) => &icons::PANELS,
        Target::Layers(_) => &SEARCH,
        Target::Layer(_, glyph) => *glyph,
        Target::Chat(_) => &icons::MESSAGE,
        Target::Ask(_) => &icons::PLUS,
    }
}

fn line(s: &Ink, entry: &Rc<Entry>, index: usize, cursor: usize) -> El {
    let k = &*kit();
    let current = index == cursor;
    let wet = ink().wet;
    let active =
        wet.filter(|_| current && entry.blocked.is_none() && !s.ext.settings.preview.pointing);
    let detail = active.map_or(k.c.text_muted, |ink| ink.pale);
    let ask = matches!(entry.target, Target::Ask(_));
    let glyph = glyph(entry);
    let color = if entry.blocked.is_some() {
        k.c.text_faint
    } else if active.is_some() {
        k.c.white
    } else if current {
        ink().on_row
    } else {
        k.c.text_base
    };
    let title = text(entry.title.as_str())
        .font(if current && wet.is_none() {
            k.ty.ui_medium
        } else {
            k.ty.ui
        })
        .color(color)
        .min_w(0.)
        .truncate()
        .text_highlights(
            entry
                .found
                .iter()
                .filter(|_| wet.is_none())
                .map(|hit| TextHighlight::new(hit.clone(), ink().found)),
        );
    let mut content = row()
        .key("choice")
        .grow(1.)
        .h(ROW)
        .px(12.)
        .gap(8.)
        .items_center()
        .radius(k.radius.sm)
        .role(if ask { "button" } else { "option" })
        .a11y_selected(current)
        .label(entry.title.as_str())
        .disabled(entry.blocked.is_some())
        .keyboard_focus_only()
        .on_press({
            let entry = entry.clone();
            move |s: &mut Ink, tx: &mut Tx| choose(s, &entry, tx)
        })
        .child(icon(glyph, 16.).color(if current { color } else { k.c.icon_muted }))
        .child(title)
        .children(wet.map(|_| el().grow(1.)))
        .child(
            text(entry.blocked.unwrap_or(entry.group.as_ref()))
                .font(k.ty.small)
                .color(detail)
                .shrink_by(if ask { 0. } else { 1. })
                .truncate(),
        )
        .children(wet.is_none().then(|| el().grow(1.)));
    let open = current && matches!(entry.target, Target::Layer(..) | Target::Chat(_));
    if let Some(keys) = entry.keys.as_deref().or(open.then_some("Enter"))
        && !(wet.is_some() && (ask || open))
    {
        content = content.child(
            text(caps(keys).join(" "))
                .font(k.ty.mono)
                .color(detail)
                .shrink_by(0.),
        );
    }
    content = if let Some(ink) = wet {
        let base = if current { ink.chosen } else { k.c.layer_01 };
        let row = content.on_pointer_move_local(move |s: &mut Ink, _, tx| {
            if s.ext.settings.cursor == index && s.ext.settings.preview.pointing {
                tx.live_only();
            } else {
                s.ext.settings.cursor = index;
                s.ext.settings.preview.pointing = true;
            }
        });
        let row = if let Some(active) = active {
            row.linear_gradient(
                std::f32::consts::FRAC_PI_4,
                [(0., active.deep), (0.62, active.blue), (1., active.edge)],
            )
        } else {
            row.fill(base)
        };
        if entry.blocked.is_some() {
            row
        } else {
            wet::row(format!("palette/{index}"), base, color, row)
        }
    } else if current {
        content.fill(ink().row)
    } else {
        content.hover(k.c.hover)
    };
    row()
        .w_full()
        .h(ROW)
        .px(if wet.is_some() { 0. } else { 4. })
        .items_center()
        .child(content)
}
