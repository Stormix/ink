//! The command palette searches both the editor and the current design.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::{Arc, Mutex, Weak},
};

use ink_model::Document;
use ink_script::{PRESETS, Preset};
use rune::{
    Chord, ChordKey, ChordMod, El, GrowthSpec, Icon, Key, ScrollSpec, TextEdit, TextHighlight, Tx,
    col, el, row, text,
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
    widgets::search_input,
};

pub const INPUT: &str = "palette/query";
const ROW: f32 = 36.;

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
    state.cursor = (state.cursor.min(count - 1) as isize + by).rem_euclid(count as isize) as usize;
    tx.scroll_into_view(format!("palette/{}", state.cursor));
}

fn search(s: &Ink) -> El {
    let k = &*kit();
    let placeholder = t(if s.at_home {
        "Search commands and settings"
    } else {
        "Search commands, layers, pages, chats, presets and settings"
    });
    row()
        .h(48.)
        .shrink_by(0.)
        .px(16.)
        .gap(8.)
        .items_center()
        .child(icon(&SEARCH, 16.).color(k.c.icon_muted))
        .child(
            search_input(&s.ext.settings.query, INPUT, placeholder)
                .on_edit(|s: &mut Ink| &mut s.ext.settings.query)
                .on_input_change(|s: &mut Ink, tx| {
                    s.ext.settings.cursor = 0;
                    tx.scroll_into_view("palette/0");
                }),
        )
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let rows = entries(s);
    let count = rows.len();
    let cursor = s.ext.settings.cursor.min(count.saturating_sub(1));
    let ask = rows
        .last()
        .filter(|entry| matches!(entry.target, Target::Ask(_)));
    let scroll_count = count - usize::from(ask.is_some());
    let footer = ask.map(|entry| {
        col()
            .w_full()
            .pt(7.)
            .pb(4.)
            .shrink_by(0.)
            .child(line(entry, cursor == scroll_count).key(format!("palette/{scroll_count}")))
    });
    let input = search(s);
    let list = if rows.is_empty() {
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
                    move |_: &Ink, i| line(&rows[i], i == cursor),
                )),
        )
    };
    let body = col()
        .w_full()
        .h(430.)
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
        .child(list)
        .children(footer);
    Dialog::new("palette", t("Search commands"))
        .open(true)
        .header(false)
        .width(560.)
        .fit()
        .body_padded(false)
        .child(body)
        .on_close(close)
        .build(k, layer);
}

fn line(entry: &Rc<Entry>, current: bool) -> El {
    let k = &*kit();
    let ask = matches!(entry.target, Target::Ask(_));
    let glyph = match &entry.target {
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
    };
    let color = if entry.blocked.is_some() {
        k.c.text_faint
    } else if current {
        ink().on_row
    } else {
        k.c.text_base
    };
    let title = text(entry.title.as_str())
        .font(if current { k.ty.ui_medium } else { k.ty.ui })
        .color(color)
        .min_w(0.)
        .truncate()
        .text_highlights(
            entry
                .found
                .iter()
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
        .child(
            text(entry.blocked.unwrap_or(entry.group.as_ref()))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .shrink_by(if ask { 0. } else { 1. })
                .truncate(),
        )
        .child(el().grow(1.));
    let open = current && matches!(entry.target, Target::Layer(..) | Target::Chat(_));
    if let Some(keys) = entry.keys.as_deref().or(open.then_some("Enter")) {
        content = content.child(
            text(caps(keys).join(" "))
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .shrink_by(0.),
        );
    }
    content = if current {
        content.fill(ink().row)
    } else {
        content.hover(k.c.hover)
    };
    row().w_full().h(ROW).px(4.).items_center().child(content)
}
