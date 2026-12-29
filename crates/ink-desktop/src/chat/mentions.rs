use std::{borrow::Cow, ops::Range, rc::Rc, sync::Arc};

use crate::icons::icon;
use anyhow::{Context, Result, ensure};
use ink_agent::SkillInfo;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Placement, TextArea, popover};

use super::{Access, COMPOSER, Chat, Layer, Run, Thread, compose, images, next_id, skills};
use crate::{icons, layers, settings::t, state::Ink, theme::kit};

const LIST: &str = "chat/mentions";
const ROW: f32 = 42.;

#[derive(Clone, PartialEq)]
pub(super) struct Variation {
    brief: String,
    directions: Vec<String>,
}

impl Variation {
    fn list(&self) -> String {
        format!("\n- {}", self.directions.join("\n- "))
    }

    // The attachment anchors the editable brief above it and the direction rows below it.
    fn current(&self, edit: &TextEdit, tag: Range<usize>) -> (Range<usize>, Self) {
        let before = &edit.text[..tag.start];
        let brief = before.strip_suffix('\n').unwrap_or(before);
        let start = brief
            .rmatch_indices('\n')
            .nth(self.brief.matches('\n').count())
            .map_or(0, |(i, _)| i + 1);
        let mut end = tag.end;
        let mut directions = Vec::new();
        while directions.len() < self.directions.len() {
            let Some(rest) = edit.text[end..].strip_prefix("\n- ") else {
                break;
            };
            let title = rest.split('\n').next().unwrap_or_default();
            directions.push(title.to_owned());
            end += "\n- ".len() + title.len();
        }
        let current = Self {
            brief: brief[start..].to_owned(),
            directions: if directions.len() == self.directions.len() {
                directions
            } else {
                self.directions.clone()
            },
        };
        (start..end, current)
    }
}

#[derive(Default)]
pub(super) struct Draft {
    pub capture_id: Option<u64>,
    // Undo can restore a deleted pill. Only pills still in the text are sent.
    pub layers: Vec<Layer>,
    /// The canvas selection when the message was sent or queued.
    pub selected: Vec<Layer>,
    pub images: Vec<images::Attached>,
    // Undo can also bring back the name of a removed image, and the image with it.
    pub removed: Vec<images::Attached>,
    cursor: usize,
    dismissed: Option<usize>,
}

impl Draft {
    pub fn resolve(&self, edit: &TextEdit) -> Result<Vec<Layer>> {
        let mut refs: Vec<Layer> = Vec::new();
        for token in layer_tokens(edit) {
            let layer = self
                .layers
                .iter()
                .find(|l| l.token == token)
                .context("Choose the layer again with @ to share it in this chat.")?;
            if !refs.iter().any(|l| l.token == token) {
                refs.push(layer.clone());
            }
        }
        for (_, token) in edit.pills().filter(|(_, token)| images::is_token(token)) {
            ensure!(
                self.images.iter().any(|image| image.token() == token),
                "Add the file again to mention it in this chat."
            );
        }
        Ok(refs)
    }

    fn restore_images(&mut self, edit: &TextEdit) {
        for (_, token) in edit.pills() {
            if let Some(index) = self.removed.iter().position(|i| i.token() == token)
                && images::full(&self.images, &self.removed[index]).is_none()
            {
                self.images.push(self.removed.remove(index));
                self.images.sort_by_key(|image| image.id);
            }
        }
    }
}

fn layer_tokens(edit: &TextEdit) -> impl Iterator<Item = &str> {
    edit.pills()
        .map(|(_, token)| token)
        .filter(|token| !skills::is_token(token) && !images::is_token(token))
}

pub(super) fn has_layer(edit: &TextEdit) -> bool {
    layer_tokens(edit).next().is_some()
}

pub(super) fn label(node: &ink_model::Node) -> &str {
    if node.name.trim().is_empty() {
        &node.id
    } else {
        &node.name
    }
}

pub(super) fn capture(s: &mut Ink, id: &str, preview: bool) -> Option<Layer> {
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
        variation: None,
        selected: false,
    })
}

fn insert(thread: &mut Thread, mut layer: Layer, range: Option<Range<usize>>) {
    if range.is_none() && thread.variation(&layer.id, &layer.page).is_some() {
        return;
    }
    let mentions = &mut thread.mentions;
    if let Some(prior) = mentions
        .layers
        .iter_mut()
        .find(|l| l.same_target(&layer) && l.variation.is_none())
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
    compose(s, tx);
}

impl Layer {
    pub(super) fn same_target(&self, other: &Self) -> bool {
        self.id == other.id && self.document == other.document && self.page == other.page
    }
}

impl Thread {
    /// Whether the text already names this layer.
    pub(super) fn tags(&self, document: &str, page: &str, id: &str) -> bool {
        layer_tokens(&self.draft).any(|token| {
            self.mentions
                .layers
                .iter()
                .any(|l| l.token == token && l.id == id && l.page == page && l.document == document)
        })
    }

    pub(super) fn show_full_brief(&self, scope: Access) -> bool {
        self.turns.is_empty()
            && matches!(self.run, Run::New)
            && self.error.is_none()
            && !self.planning
            && (self.provider.driver != ink_provider::Driver::T3 || ink_provider::t3::connected())
            && self.variation_request(scope).is_some()
    }

    pub(super) fn variation_request(&self, scope: Access) -> Option<(&'static str, &'static str)> {
        self.variation_target()?;
        match scope {
            Access::Off => None,
            Access::Review => Some((
                "Critique",
                "Critique each direction and suggest improvements in writing.",
            )),
            Access::Propose | Access::Edit if self.planning => {
                Some(("Plan", "Plan a separate editable copy for each direction."))
            }
            Access::Edit => Some(("Draw", "Draw a separate editable copy for each direction.")),
            Access::Propose => Some((
                "Propose",
                "Propose a separate editable copy for each direction.",
            )),
        }
    }

    pub(super) fn variation_target(&self) -> Option<&Layer> {
        self.draft.pills().find_map(|(_, token)| {
            self.mentions
                .layers
                .iter()
                .find(|l| l.token == token && l.variation.is_some())
        })
    }

    fn variation(&self, id: &str, page: &str) -> Option<(Range<usize>, &Variation)> {
        self.draft.pills().find_map(|(range, token)| {
            let layer = self.mentions.layers.iter().find(|l| l.token == token)?;
            (layer.id == id && layer.page == page).then_some((range, layer.variation.as_ref()?))
        })
    }
}

pub fn variation_inputs(s: &Ink, id: &str) -> Option<(String, Vec<String>)> {
    s.chat
        .threads
        .iter()
        .find_map(|thread| {
            let (tag, v) = thread.variation(id, &s.page_id)?;
            let (_, current) = v.current(&thread.draft, tag);
            Some((current.brief, current.directions))
        })
        .or_else(|| {
            let layer = s
                .chat
                .pending_mentions
                .iter()
                .find(|l| l.page == s.page_id && l.id == id)?;
            let v = layer.variation.as_ref()?;
            Some((v.brief.clone(), v.directions.clone()))
        })
}

pub fn draft_for_layer(
    s: &mut Ink,
    id: &str,
    brief: String,
    directions: Vec<String>,
    tx: &mut Tx,
) -> bool {
    if s.at_home || crate::tabs::is_leaving(s) {
        return false;
    }
    let existing = s
        .chat
        .threads
        .iter()
        .find(|t| t.variation(id, &s.page_id).is_some())
        .map(|t| t.id);
    let lead = existing.or_else(|| s.chat.threads.first().map(Thread::lead));
    if s.chat.threads.iter().any(|thread| {
        Some(thread.id) == lead && (thread.dictation.is_some() || thread.draft.is_composing())
    }) {
        return false;
    }
    let Some(mut layer) = capture(s, id, true) else {
        return false;
    };
    if let Some(thread) = existing {
        s.chat.switch(thread);
    }
    layer.variation = Some(Variation { brief, directions });
    s.chat.pending_mentions.retain(|l| !l.same_target(&layer));
    s.chat.pending_mentions.push(layer);
    compose(s, tx);
    true
}

fn insert_variation(thread: &mut Thread, layer: Layer) {
    let next = layer.variation.as_ref().unwrap();
    let mut range = 0..0;
    if let Some((tag, previous)) = thread.variation(&layer.id, &layer.page) {
        let (block, current) = previous.current(&thread.draft, tag.clone());
        if current == *next
            || !thread.draft.text[tag.end..].starts_with(&current.list())
            || thread
                .draft
                .pills()
                .any(|(r, _)| r != tag && block.contains(&r.start))
        {
            if current != *next {
                thread.error = Some(
                    t("This draft has custom edits. Update the directions here in Chat.").into(),
                );
            }
            thread.draft.set_caret(block.start + current.brief.len());
            return;
        }
        range = block;
    }
    let label = format!("@{}", super::panel::short_label(&layer.name, 22));
    thread.draft.undo_group(|edit| {
        let new = range.is_empty();
        let caret = range.start + next.brief.len();
        edit.set_selection(range.start, range.end);
        edit.insert(&next.brief);
        if !next.brief.is_empty() {
            edit.insert("\n");
        }
        edit.insert_pill(&layer.token, &label);
        edit.insert(&next.list());
        if new && edit.range().1 < edit.text.len() {
            edit.insert("\n\n");
        }
        edit.set_caret(caret);
    });
    thread.mentions.layers.push(layer);
}

impl Chat {
    pub(super) fn stage_text(&mut self, text: &str) {
        if !self.pending_text.is_empty() {
            self.pending_text.push('\n');
        }
        self.pending_text.push_str(text);
    }

    /// Whether something waits for a provider to write to.
    pub(super) fn is_waiting(&self) -> bool {
        !self.pending_mentions.is_empty() || !self.pending_text.is_empty()
    }

    pub(super) fn add_pending_mentions(&mut self) {
        self.picker = None;
        if let Some(lead) = self.threads[0].parent {
            self.switch(lead);
        }
        let pending = std::mem::take(&mut self.pending_mentions);
        let thread = self.active();
        for layer in pending {
            if layer.variation.is_some() {
                insert_variation(thread, layer);
            } else {
                insert(thread, layer, None);
            }
        }
    }
}

#[derive(Clone)]
enum Choice {
    Layer {
        id: String,
        // The text that matched when the name and ID did not.
        excerpt: Option<String>,
    },
    Skill(Arc<SkillInfo>),
}

struct Lookup {
    range: Range<usize>,
    title: &'static str,
    empty: &'static str,
    choices: Vec<Choice>,
}

/// What the text before the caret is looking for, if anything.
fn lookup(s: &Ink, thread: &Thread) -> Option<Lookup> {
    let edit = &thread.draft;
    let canvas = s.server.is_some() && (thread.parent.is_none() || thread.access != Access::Off);
    let layers = layer_query(edit).filter(|_| canvas).map(|range| Lookup {
        choices: results(s, &edit.text[range.start + 1..range.end]),
        range,
        title: t("Canvas layers"),
        empty: t("No matching layers"),
    });
    // A layer can be called “Button / Primary”.
    if layers
        .as_ref()
        .is_some_and(|found| !found.choices.is_empty())
    {
        return layers;
    }
    let skills = skill_query(edit).and_then(|range| {
        let query = &edit.text[range.start + 1..range.end];
        let choices: Vec<_> = s
            .chat
            .skills
            .catalog
            .search(query)
            .into_iter()
            .map(Choice::Skill)
            .collect();
        let searching = s.chat.skills.scanning;
        // A path such as /pricing is ordinary text.
        (searching || !choices.is_empty() || query.starts_with("skill:")).then_some(Lookup {
            choices,
            range,
            title: t("Skills"),
            empty: if searching {
                t("Looking for skills…")
            } else {
                t("No matching skills")
            },
        })
    });
    skills.or(layers)
}

/// Takes images and files. A link goes into the text like any other, and opens in the browser too.
fn paste(s: &mut Ink, content: &rune::ClipboardContent, tx: &mut Tx) -> bool {
    if images::paste(s, content, tx) {
        return true;
    }
    crate::browser::panel::pasted(s, content.text());
    false
}

/// The word at the caret when it starts with a slash and is not a path.
fn skill_query(edit: &TextEdit) -> Option<Range<usize>> {
    let (a, b) = edit.range();
    if a != b || edit.is_composing() {
        return None;
    }
    let (before, after) = edit.text.split_at_checked(a)?;
    let word = before.rsplit(char::is_whitespace).next()?;
    let rest = word.strip_prefix('/')?;
    let start = a - word.len();
    let tail = after.split(char::is_whitespace).next().unwrap_or_default();
    if rest.contains(['/', '\\'])
        || tail.contains(['/', '\\'])
        || edit.pills().any(|(r, _)| r.end > start && r.start < b)
    {
        return None;
    }
    Some(start..b)
}

fn layer_query(edit: &TextEdit) -> Option<Range<usize>> {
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

fn results(s: &Ink, query: &str) -> Vec<Choice> {
    let shown = s.committed();
    let query = query.trim();
    let needle = query.to_lowercase();
    let mut stack: Vec<_> = shown.document.roots.iter().collect();
    let mut hits = vec![];
    while let Some(id) = stack.pop() {
        let Some(node) = shown.node(id) else { continue };
        stack.extend(&node.children);
        let name = node.name.to_lowercase();
        let mut excerpt = None;
        let rank = if needle.is_empty() {
            if s.selection.contains(id) { 0 } else { 1 }
        } else if name == needle || id.to_lowercase() == needle {
            0
        } else if name.starts_with(&needle) {
            1
        } else if name.contains(&needle) || id.to_lowercase().contains(&needle) {
            2
        } else {
            excerpt = layers::excerpt(&node.text, query);
            if excerpt.is_none() {
                continue;
            }
            3
        };
        let id = id.clone();
        hits.push((rank, Choice::Layer { id, excerpt }));
    }
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, choice)| choice).collect()
}

fn choose(s: &mut Ink, choice: &Choice, tx: &mut Tx) {
    match choice {
        Choice::Layer { id, .. } => {
            let Some(range) = layer_query(&s.chat.active().draft) else {
                return;
            };
            let Some(layer) = capture(s, id, true) else {
                return;
            };
            insert(s.chat.active(), layer, Some(range));
        }
        Choice::Skill(skill) => {
            let thread = s.chat.active();
            let Some(range) = skill_query(&thread.draft) else {
                return;
            };
            thread.draft.undo_group(|edit| {
                let label = format!("{}{}", skills::PREFIX, skill.name);
                edit.replace_with_pill(range, &label, &label);
                edit.insert(" ");
            });
            thread.mentions.cursor = 0;
            thread.mentions.dismissed = None;
        }
    }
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
        if layer_query(&thread.draft).is_none() {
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
    let pill = images::pill();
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
        .on_input_paste(paste)
        .on_pill_press(|s: &mut Ink, token, _, _| images::view(s, token))
        .pill_style(move |_| pill)
        .pill_icon(move |token| {
            if skills::is_token(token) {
                return Some(&icons::SKILL);
            }
            if images::is_token(token) {
                return Some(images::glyph(token));
            }
            glyphs.get(token).map(|p| p.0)
        })
        .pill_image(move |token| previews.get(token)?.1.clone())
        .on_change(|s: &mut Ink, tx| {
            let thread = s.chat.active();
            thread.mentions.restore_images(&thread.draft);
            let skill = skill_query(&thread.draft);
            let opened = skill.as_ref().is_some_and(|range| range.len() == 1);
            let starts = [skill, layer_query(&thread.draft)].map(|range| range.map(|r| r.start));
            thread.mentions.cursor = 0;
            if thread
                .mentions
                .dismissed
                .is_none_or(|at| !starts.contains(&Some(at)))
            {
                thread.mentions.dismissed = None;
                tx.scroll_to_instant(LIST, 0., 0.);
            }
            if opened {
                skills::refresh(s);
            }
        });
    if !thread.draft.focused {
        return field;
    }
    let Some(Lookup {
        range,
        title,
        empty,
        choices,
    }) = lookup(s, thread)
    else {
        return field;
    };
    if thread.mentions.dismissed == Some(range.start) {
        return field;
    }
    let choices = Rc::new(choices);
    let count = choices.len();
    let cursor = thread.mentions.cursor.min(count.saturating_sub(1));
    let mut menu = col()
        .key("chat/mention-menu")
        .preserve_focus_on_press(true)
        .w(width - 22.)
        .padding(4.)
        .gap(4.)
        .child(
            row()
                .h(26.)
                .items_center()
                .px(8.)
                .child(
                    text(title)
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
            text(empty)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .px(8.)
                .py(12.),
        );
    } else {
        let rows = choices.clone();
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
                    .label(title)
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
                if let Some(choice) = choices.get(cursor) {
                    choose(s, choice, tx);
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

fn option(s: &Ink, choice: &Choice, active: bool) -> El {
    let k = &*kit();
    let (glyph, title, name, detail, note) = match choice {
        Choice::Layer { id, excerpt } => {
            let shown = s.committed();
            let Some(node) = shown.node(id) else {
                return el();
            };
            let path = shown
                .parent(id)
                .and_then(|p| shown.node(p))
                .map(label)
                .unwrap_or(t("Canvas"));
            let reason = excerpt.as_ref().map(|excerpt| format!("“{excerpt}”"));
            let name = match &reason {
                Some(reason) => format!("{}: {reason}", label(node)),
                None => label(node).to_owned(),
            };
            (
                layers::glyph(shown, node),
                row()
                    .w_full()
                    .items_center()
                    .gap(6.)
                    .child(
                        text(label(node))
                            .font(k.ty.ui_medium)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .children(reason.map(|reason| {
                        text(reason)
                            .font(k.ty.small)
                            .color(k.c.text_base)
                            .fill(crate::theme::ink().found)
                            .radius(k.radius.xs)
                            .px(4.)
                            .max_w(180.)
                            .truncate()
                    })),
                name,
                format!("{path} ({id})"),
                s.selection.contains(id).then(|| t("Selected")),
            )
        }
        Choice::Skill(skill) => (
            &icons::SKILL,
            row()
                .w_full()
                .child(
                    text(skills::PREFIX)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_muted),
                )
                .child(
                    text(&skill.name)
                        .font(k.ty.ui_medium)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
            format!("{}{}", skills::PREFIX, skill.name),
            skill.description.clone(),
            Some(skills::source(skill)),
        ),
    };
    let target = choice.clone();
    let mut item = row()
        .w_full()
        .h(ROW)
        .items_center()
        .px(8.)
        .gap(8.)
        .radius(k.radius.sm);
    if active {
        item = item.fill(crate::theme::ink().row);
    }
    k.interactive(item)
        .preserve_focus_on_press(true)
        .role("option")
        .label(if detail.is_empty() {
            name
        } else {
            format!("{name}, {detail}")
        })
        .a11y_selected(active)
        .on_press(move |s: &mut Ink, tx: &mut Tx| choose(s, &target, tx))
        .child(icon(glyph, 16.).color(if active {
            crate::theme::ink().on_row
        } else {
            k.c.icon_muted
        }))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(2.)
                .child(title)
                .children((!detail.is_empty()).then(|| {
                    text(detail)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate()
                })),
        )
        .children(note.map(|note| text(note).font(k.ty.small).color(k.c.text_muted)))
}
