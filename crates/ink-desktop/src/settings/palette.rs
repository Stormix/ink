//! The command palette: commands, settings, script presets and pages, found by typing.

use std::{borrow::Cow, ops::Range, rc::Rc, sync::Mutex};

use ink_script::{PRESETS, Preset};
use rune::{El, GrowthSpec, Key, ScrollSpec, TextHighlight, Tx, col, el, row, text};
use rune_kit::{Dialog, search::Fold};

use super::{
    SEARCH,
    actions::{self, Action, Group, caps, perform},
    close, t, tf,
};
use crate::{
    icons::{self, icon},
    state::Ink,
    theme::{ink, kit},
    widgets::search_input,
};

pub const INPUT: &str = "palette/query";
const ROW: f32 = 36.;

/// Commands last run from here, newest first. They lead the list until something is typed.
static RECENT: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
const RECENTS: usize = 6;

enum Target {
    Action(&'static Action),
    Preset(&'static Preset),
    Page(String),
    /// Look for what was typed among the layers.
    Layers(String),
}

struct Entry {
    target: Target,
    title: String,
    group: &'static str,
    keys: Option<&'static str>,
    /// Why it can’t be used now.
    blocked: Option<&'static str>,
    /// Parts of the title that match.
    found: Vec<Range<usize>>,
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

fn entries(s: &Ink) -> Vec<Entry> {
    let query = &s.ext.settings.query.text;
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut out: Vec<(usize, Entry)> = actions::all()
        .filter(|action| action.id != "palette")
        .filter_map(|action| {
            let title = t(action.title);
            let others = [action.title, action.words, action.group.title()];
            let (rank, found) = rank(&words, title, &others)?;
            let blocked = (action.ready)(s).err().map(t);
            let entry = Entry {
                target: Target::Action(action),
                title: title.to_owned(),
                group: action.group.title(),
                keys: action.shortcut(),
                blocked,
                found,
            };
            // Among equal matches, what can be used now comes first.
            Some((rank * 2 + usize::from(blocked.is_some()), entry))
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
                group,
                keys: None,
                blocked: None,
                found,
            };
            Some((rank * 2, entry))
        }));
        out.extend(s.committed().document.pages.iter().filter_map(|page| {
            let (rank, found) = rank(&words, &page.name, &["page", t("Pages")])?;
            let entry = Entry {
                target: Target::Page(page.id.clone()),
                title: page.name.clone(),
                group: Group::Pages.title(),
                keys: None,
                blocked: (page.id == s.page_id).then(|| t("You are on this page")),
                found,
            };
            Some((rank * 2 + usize::from(entry.blocked.is_some()), entry))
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
    let mut out: Vec<Entry> = out.into_iter().map(|(_, entry)| entry).collect();
    if !words.is_empty() && !s.at_home {
        let query = query.trim();
        out.push(Entry {
            target: Target::Layers(query.to_owned()),
            title: tf("Find “{0}” in layers", &[query]),
            group: Group::Selection.title(),
            keys: Some("Ctrl+F"),
            blocked: None,
            found: vec![],
        });
    }
    out
}

fn remember(id: &'static str) {
    let mut recent = RECENT.lock().unwrap();
    recent.retain(|other| *other != id);
    recent.insert(0, id);
    recent.truncate(RECENTS);
}

fn choose(s: &mut Ink, index: usize, tx: &mut Tx) {
    let Some(entry) = entries(s).into_iter().nth(index) else {
        return;
    };
    // A blocked command stays listed with its reason, so there is nothing to close for.
    if entry.blocked.is_some() {
        return;
    }
    close(s);
    tx.blur();
    match entry.target {
        Target::Action(action) => {
            remember(action.id);
            perform(s, action, tx);
        }
        Target::Preset(preset) => crate::scripts::choose(s, preset, tx),
        Target::Layers(query) => crate::layers::find(s, &query, tx),
        Target::Page(id) => crate::tabs_pages::show(s, &id),
    }
}

fn move_cursor(s: &mut Ink, by: isize, tx: &mut Tx) {
    let count = entries(s).len();
    if count == 0 {
        return;
    }
    let state = &mut s.ext.settings;
    state.cursor = (state.cursor.min(count - 1) as isize + by).rem_euclid(count as isize) as usize;
    tx.scroll_into_view(format!("palette/{}", state.cursor));
}

fn search(s: &Ink) -> El {
    let k = &*kit();
    let placeholder = t("Search commands, presets, settings and pages");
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
    let entries = Rc::new(entries(s));
    let cursor = s.ext.settings.cursor.min(entries.len().saturating_sub(1));
    let input = search(s);
    let list = if entries.is_empty() {
        col().key("palette/empty").px(16.).py(16.).child(
            text(t("Nothing matches"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
    } else {
        let count = entries.len();
        k.scroll_bar(
            col()
                .key("palette/list")
                .grow(1.)
                .min_h(0.)
                .pb(4.)
                .scroll(ScrollSpec::default())
                .scroll_margin(8.)
                .role("listbox")
                .label(t("Commands"))
                .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(
                    count,
                    ROW,
                    |_: &Ink, i| Cow::Owned(format!("palette/{i}")),
                    move |_: &Ink, i| line(&entries[i], i, i == cursor),
                )),
        )
    };
    let body = col()
        .w_full()
        .h(430.)
        // Before the search field, which would move its caret.
        .on_key_preview(|s: &mut Ink, e, tx| {
            match e.key {
                Key::Down => move_cursor(s, 1, tx),
                Key::Up => move_cursor(s, -1, tx),
                Key::PageDown => move_cursor(s, 8, tx),
                Key::PageUp => move_cursor(s, -8, tx),
                Key::Enter => {
                    let at = s.ext.settings.cursor;
                    choose(s, at, tx);
                }
                _ => return false,
            }
            true
        })
        .child(input)
        .child(list);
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

fn line(entry: &Entry, index: usize, current: bool) -> El {
    let k = &*kit();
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
        .role("option")
        .a11y_selected(current)
        .label(entry.title.as_str())
        .disabled(entry.blocked.is_some())
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink, tx: &mut Tx| choose(s, index, tx))
        .child(icon(glyph, 16.).color(if current { color } else { k.c.icon_muted }))
        .child(title)
        .child(
            text(entry.blocked.unwrap_or(entry.group))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        )
        .child(el().grow(1.));
    if let Some(keys) = entry.keys {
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
