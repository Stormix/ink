use std::{borrow::Cow, ops::Range, rc::Rc};

use anyhow::{Context, Result};
use rune::{El, Key, KeyEvent, PillStyle, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::{Placement, TextArea, popover};

use super::{COMPOSER, Chat, Layer, Thread, next_id, open};
use crate::{layers, settings::t, state::Ink, theme::kit};

const LIST: &str = "chat/mentions";
const ROW: f32 = 42.;

#[derive(Default)]
pub(super) struct Draft {
    // Undo can restore a deleted pill. Only pills still in the text are sent.
    pub layers: Vec<Layer>,
    cursor: usize,
    dismissed: Option<usize>,
}

impl Draft {
    pub fn resolve(&self, edit: &TextEdit) -> Result<Vec<Layer>> {
        let mut refs: Vec<Layer> = Vec::new();
        for (_, token) in edit.pills() {
            let layer = self
                .layers
                .iter()
                .find(|l| l.token == token)
                .context("Choose the layer again with @ to share it in this chat.")?;
            if !refs.iter().any(|l| l.token == token) {
                refs.push(layer.clone());
            }
        }
        Ok(refs)
    }
}

fn label(node: &ink_model::Node) -> &str {
    if node.name.trim().is_empty() {
        &node.id
    } else {
        &node.name
    }
}

fn capture(s: &mut Ink, id: &str, preview: bool) -> Option<Layer> {
    let shown = s.committed();
    let node = shown.node(id)?;
    let png = shown
        .item(id)
        .filter(|_| {
            preview
                && node.kind != ink_model::Kind::Text
                && (node.fill.is_some() || !node.children.is_empty())
        })
        .and_then(|item| {
            let scale = (64. / item.reach.width.max(item.reach.height).max(1.)).min(1.);
            ink_scene::png(&shown.document, &shown.scene, Some(id), scale).ok()
        });
    Some(Layer {
        token: format!("layer/{}", next_id()),
        document: shown.document.id.clone(),
        page: s.page_id.clone(),
        id: id.into(),
        name: label(node).into(),
        glyph: layers::glyph(shown, node),
        image: png.map(|bytes| s.chat.images(&s.link).load(bytes)),
    })
}

fn insert(thread: &mut Thread, mut layer: Layer, range: Option<Range<usize>>) {
    let mentions = &mut thread.mentions;
    if let Some(prior) = mentions
        .layers
        .iter_mut()
        .find(|l| l.id == layer.id && l.document == layer.document && l.page == layer.page)
    {
        if range.is_none() && thread.draft.pills().any(|(_, token)| token == prior.token) {
            return;
        }
        layer.token.clone_from(&prior.token);
        *prior = layer.clone();
    } else {
        mentions.layers.push(layer.clone());
    }
    let label = format!("@{}", super::panel::short_label(&layer.name, 22));
    thread.draft.undo_group(|edit| {
        let range = range.unwrap_or_else(|| {
            let end = edit.text.len();
            edit.set_selection(end, end);
            if end > 0 && !edit.text.ends_with(char::is_whitespace) {
                edit.insert(" ");
            }
            edit.text.len()..edit.text.len()
        });
        edit.replace_with_pill(range, &layer.token, &label);
        edit.insert(" ");
    });
    mentions.cursor = 0;
    mentions.dismissed = None;
}

pub fn ask(s: &mut Ink, tx: &mut Tx) {
    let ids = s.selection.clone();
    let preview = ids.len() == 1;
    for id in ids {
        if let Some(layer) = capture(s, &id, preview) {
            s.chat.pending_mentions.push(layer);
        }
    }
    open(s, tx);
}

impl Chat {
    pub(super) fn stage_text(&mut self, text: &str) {
        if !self.pending_text.is_empty() {
            self.pending_text.push('\n');
        }
        self.pending_text.push_str(text);
    }

    pub(super) fn add_pending_mentions(&mut self) {
        self.history = false;
        self.picker = None;
        if let Some(lead) = self.threads[0].parent {
            self.switch(lead);
        }
        let pending = std::mem::take(&mut self.pending_mentions);
        let thread = self.active();
        thread.expanded.retain(|key| !key.starts_with("review/"));
        for layer in pending {
            insert(thread, layer, None);
        }
    }
}

fn query(edit: &TextEdit) -> Option<Range<usize>> {
    let (a, b) = edit.range();
    if a != b || edit.is_composing() {
        return None;
    }
    let before = edit.text.get(..a)?;
    let start = before.rfind('@')?;
    if before[..start]
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_whitespace() && !"([{".contains(c))
        || before[start..].contains(['\n', '\r'])
        || edit.pills().any(|(r, _)| r.end > start && r.start < b)
    {
        return None;
    }
    Some(start..b)
}

fn results(s: &Ink, query: &str) -> Vec<String> {
    let shown = s.committed();
    let needle = query.trim().to_lowercase();
    let mut stack: Vec<_> = shown.document.roots.iter().collect();
    let mut hits = vec![];
    while let Some(id) = stack.pop() {
        let Some(node) = shown.node(id) else { continue };
        stack.extend(&node.children);
        let name = node.name.to_lowercase();
        let rank = if needle.is_empty() {
            if s.selection.contains(id) { 0 } else { 1 }
        } else if name == needle || id.to_lowercase() == needle {
            0
        } else if name.starts_with(&needle) {
            1
        } else if name.contains(&needle) || id.to_lowercase().contains(&needle) {
            2
        } else {
            continue;
        };
        hits.push((rank, id.clone()));
    }
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, id)| id).collect()
}

fn choose(s: &mut Ink, id: &str, tx: &mut Tx) {
    let Some(range) = query(&s.chat.active().draft) else {
        return;
    };
    let Some(layer) = capture(s, id, true) else {
        return;
    };
    insert(s.chat.active(), layer, Some(range));
    tx.focus(COMPOSER, false);
}

pub(super) fn button() -> El {
    let k = &*kit();
    k.interactive(
        row()
            .key("chat/mention")
            .size(24., 28.)
            .center()
            .radius(k.radius.sm)
            .role("button")
            .label(t("Mention a layer"))
            .help(t("Mention a layer")),
    )
    .keyboard_focus_only()
    .on_press(|s: &mut Ink, tx: &mut Tx| {
        let thread = s.chat.active();
        if query(&thread.draft).is_none() {
            let (at, _) = thread.draft.range();
            let space = at > 0 && !thread.draft.text[..at].ends_with(char::is_whitespace);
            thread.draft.insert(if space { " @" } else { "@" });
        }
        thread.mentions.dismissed = None;
        thread.mentions.cursor = 0;
        tx.focus(COMPOSER, false);
    })
    .child(text("@").font(k.ty.ui_medium).color(k.c.icon_base))
}

pub(super) fn field(
    s: &Ink,
    thread: &Thread,
    field: TextArea,
    layer: &mut Vec<El>,
    width: f32,
) -> TextArea {
    let k = &*kit();
    let bg = rune_kit::over(k.c.bg_accent.alpha(0.16), k.c.layer_02);
    let fg = rune_kit::legible_on_all(k.c.text_accent, &[bg], 4.5);
    let previews = Rc::new(
        thread
            .mentions
            .layers
            .iter()
            .map(|l| {
                (
                    l.token.clone(),
                    (l.glyph, l.image.as_ref().map(|img| img.pixels().clone())),
                )
            })
            .collect::<std::collections::HashMap<_, _>>(),
    );
    let glyphs = previews.clone();
    let field = field
        .pill_style(move |_| PillStyle::default().bg(bg).fg(fg))
        .pill_icon(move |token| glyphs.get(token).map(|p| p.0))
        .pill_image(move |token| previews.get(token)?.1.clone())
        .on_change(|s: &mut Ink, tx| {
            let thread = s.chat.active();
            thread.mentions.cursor = 0;
            if query(&thread.draft).map(|range| range.start) != thread.mentions.dismissed {
                thread.mentions.dismissed = None;
                tx.scroll_to_instant(LIST, 0., 0.);
            }
        });
    if !thread.draft.focused
        || s.server.is_none()
        || (thread.parent.is_some() && thread.access == super::Access::Off)
    {
        return field;
    }
    let Some(range) = query(&thread.draft) else {
        return field;
    };
    if thread.mentions.dismissed == Some(range.start) {
        return field;
    }
    let needle = &thread.draft.text[range.start + 1..range.end];
    let ids = Rc::new(results(s, needle));
    let count = ids.len();
    let cursor = thread.mentions.cursor.min(count.saturating_sub(1));
    let mut menu = col()
        .key("chat/mention-menu")
        .preserve_focus_on_press(true)
        .w(width - 22.)
        .padding(5.)
        .gap(3.)
        .child(
            row()
                .h(26.)
                .items_center()
                .px(9.)
                .child(
                    text(t("Canvas layers"))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted)
                        .grow(1.),
                )
                .child(
                    text(count.to_string())
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                ),
        );
    if count == 0 {
        menu = menu.child(
            text(t("No matching layers"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .px(9.)
                .py(12.),
        );
    } else {
        let rows = ids.clone();
        let list = col()
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                count,
                ROW,
                |_: &Ink, i| Cow::Owned(format!("mention/{i}")),
                move |s: &Ink, i| option(s, &rows[i], i == cursor),
            );
        menu = menu.child(
            k.scroll_bar(
                col()
                    .key(LIST)
                    .w_full()
                    .h(ROW * count.min(5) as f32)
                    .scroll(ScrollSpec::default())
                    .role("listbox")
                    .label(t("Canvas layers"))
                    .child(list),
            ),
        );
    }
    layer.push(popover::anchored(
        k,
        popover::raised(k, menu, k.radius.lg),
        "chat/composer",
        Placement::TopStart,
        6.,
    ));
    field.on_key_preview(move |s: &mut Ink, e: &KeyEvent, tx| {
        if e.mods.shift || s.chat.active().draft.is_composing() {
            return false;
        }
        match e.key {
            Key::Escape => s.chat.active().mentions.dismissed = Some(range.start),
            Key::Enter | Key::Tab => {
                if let Some(id) = ids.get(cursor) {
                    choose(s, id, tx);
                } else {
                    s.chat.active().mentions.dismissed = Some(range.start);
                }
            }
            Key::Up | Key::Down if count > 0 => {
                let next = if e.key == Key::Down {
                    (cursor + 1) % count
                } else {
                    (cursor + count - 1) % count
                };
                s.chat.active().mentions.cursor = next;
                tx.scroll_into_view_in(LIST, format!("mention/{next}"));
            }
            _ => return false,
        }
        true
    })
}

fn option(s: &Ink, id: &str, active: bool) -> El {
    let k = &*kit();
    let shown = s.committed();
    let Some(node) = shown.node(id) else {
        return el();
    };
    let path = shown
        .parent(id)
        .and_then(|p| shown.node(p))
        .map(label)
        .unwrap_or(t("Canvas"));
    let detail = format!("{path}  ·  {id}");
    let target = id.to_owned();
    let mut item = row()
        .w_full()
        .h(ROW)
        .items_center()
        .px(9.)
        .gap(9.)
        .radius(k.radius.md);
    if active {
        item = item.fill(k.c.bg_accent.alpha(0.14));
    }
    k.interactive(item)
        .preserve_focus_on_press(true)
        .role("option")
        .label(format!("{} · {detail}", label(node)))
        .a11y_selected(active)
        .on_press(move |s: &mut Ink, tx: &mut Tx| choose(s, &target, tx))
        .child(icon(layers::glyph(shown, node), 16.).color(if active {
            k.c.text_accent
        } else {
            k.c.icon_muted
        }))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(1.)
                .child(text(label(node)).font(k.ty.ui_medium).truncate())
                .child(
                    text(detail)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .children(
            s.selection
                .iter()
                .any(|x| x == id)
                .then(|| text(t("Selected")).font(k.ty.small).color(k.c.text_muted)),
        )
}
