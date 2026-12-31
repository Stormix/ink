//! Selection-wide solid paints. A preview is private to this tab and never edits the canvas.

use std::collections::BTreeSet;

use crate::widgets::Button;
use ink_model::{VariableKind, convert_code};
use ink_review::{
    lint::tokens::{PaintUse, paints},
    paints::{Preview, Replacement, Sample},
};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, ControlSize};

use super::{note, search_input};
use crate::{
    settings::{self, Action, Group, ready, t, tf, tn},
    state::Ink,
    theme::{ink, kit, space},
    widgets::{CONTROL, folded_section},
};

const SECTION: &str = ink_agent::operations::Operation::SelectionColors.id();
const INPUT: &str = "selection-colors/target";
const ROWS: usize = 8;

pub const ACTIONS: &[Action] = &[Action {
    id: SECTION,
    title: "Review selection colors",
    group: Group::Selection,
    keys: "",
    words: "replace fill stroke paint variable token bind",
    ready: ready::selection,
    run: |s, tx| {
        if !s.finish_drafts() {
            return;
        }
        crate::browser::panel::put_away(s);
        crate::chrome::show_design(s);
        if !s.inspector_open || settings::prefs().compact {
            settings::toggle_compact(s);
        }
        settings::change(|prefs| {
            if !prefs.unfolded.iter().any(|id| id == SECTION) {
                prefs.unfolded.push(SECTION.into());
            }
        });
        poll(s);
        tx.scroll_into_view_in("properties", format!("section/{SECTION}"));
    },
}];

#[derive(Default)]
pub(super) struct State {
    page: String,
    roots: Vec<String>,
    revision: u64,
    inventory: Vec<PaintUse>,
    checked: BTreeSet<usize>,
    input: TextEdit,
    preview: Option<Preview>,
    start: usize,
}

impl State {
    fn current(&self, s: &Ink) -> bool {
        self.page == s.page_id
            && self.roots == s.selection
            && self.revision == s.revision()
            && s.ext.design.tab == s.tab_id
    }
}

pub(super) fn poll(s: &mut Ink) -> bool {
    let prefs = settings::prefs();
    let state = &s.ext.design.colors;
    if s.selection.is_empty() || prefs.compact || !prefs.unfolded.iter().any(|id| id == SECTION) {
        if state.roots.is_empty() {
            return false;
        }
        s.ext.design.colors = State::default();
        return true;
    }
    if state.current(s) {
        return false;
    }
    let invalidated = state.preview.is_some() && state.roots == s.selection;
    s.ext.design.colors = State {
        page: s.page_id.clone(),
        roots: s.selection.clone(),
        revision: s.revision(),
        inventory: paints(s.full(), &s.selection),
        ..Default::default()
    };
    if invalidated {
        s.say(
            t("The design changed"),
            t("Select the paints and preview the colors again."),
        );
    }
    true
}

fn preview(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let state = &s.ext.design.colors;
    if !state.current(s) {
        return;
    }
    let chosen = state
        .checked
        .iter()
        .map(|&i| state.inventory[i].clone())
        .collect::<Vec<_>>();
    match Preview::new(s.full(), &state.roots, &chosen, &state.input.text) {
        Ok(preview) => {
            s.ext.design.colors.preview = Some(preview);
            tx.scroll_into_view_in("properties", format!("section/{SECTION}"));
        }
        Err(error) => s.fail(t("Can’t preview these colors"), error),
    }
}

fn apply(s: &mut Ink) {
    if !s.finish_drafts() || !s.ext.design.colors.current(s) {
        return;
    }
    let Some(preview) = s.ext.design.colors.preview.take() else {
        return;
    };
    match preview.commands(s.full(), &s.selection) {
        Ok(commands) => {
            s.commit_exact(preview.revision(), "Replace selection colors", commands);
        }
        Err(error) => s.fail(t("Can’t replace these colors"), error),
    }
}

pub fn section(s: &Ink) -> El {
    let state = &s.ext.design.colors;
    let body = if !state.current(s) {
        vec![el().key("selection-colors/pending")]
    } else if let Some(preview) = &state.preview {
        review(s, preview)
    } else if state.inventory.is_empty() {
        vec![note(t("No solid fills or strokes in this selection.")).key("selection-colors/empty")]
    } else {
        inventory(s, state)
    };
    folded_section(SECTION, "Colors in use", body)
}

fn title(s: &Ink, paint: &PaintUse) -> String {
    let name = s
        .resting_node(&paint.id)
        .map_or(paint.id.as_str(), |n| n.name.as_str());
    let slot = (paint.index + 1).to_string();
    tf(
        if paint.stroke {
            "{0}, Stroke {1}"
        } else {
            "{0}, Fill {1}"
        },
        &[name, &slot],
    )
}

fn detail(paint: &PaintUse) -> String {
    let space = if paint.color_space.is_some() {
        "Display P3"
    } else {
        "sRGB"
    };
    let source = paint.binding.as_ref().unwrap_or(&paint.color);
    let opacity = crate::overlay::number(paint.opacity * 100.);
    tf("{0}, {1}%, {2}", &[source, &opacity, space])
}

fn swatch(paint: &PaintUse, code: &str, opacity: f32) -> El {
    let color =
        rune::color::hex(&convert_code(code, paint.color_space, None)).unwrap_or(kit().c.layer_03);
    el().size(16., 16.)
        .shrink_by(0.)
        .radius(kit().radius.xs)
        .fill(color.alpha(color.a * opacity))
}

fn inventory(s: &Ink, state: &State) -> Vec<El> {
    let k = &*kit();
    let mut body = Vec::new();
    for (i, paint) in state
        .inventory
        .iter()
        .enumerate()
        .skip(state.start)
        .take(ROWS)
    {
        let line = title(s, paint);
        let info = detail(paint);
        let info = if paint.editable {
            info
        } else {
            tf("Read-only, {0}", &[&info])
        };
        let help = format!("{line}, {info}, {}", paint.id);
        let toggle = Checkbox::new(state.checked.contains(&i))
            .label(&line)
            .description(info.clone())
            .hide_description()
            .disabled(!paint.editable)
            .label_with(move |font, color| text(line).font(font).color(color).truncate())
            .on_toggle(move |s: &mut Ink| {
                let state = &s.ext.design.colors;
                if !state.current(s) || !state.inventory.get(i).is_some_and(|p| p.editable) {
                    return;
                }
                let checked = &mut s.ext.design.colors.checked;
                if !checked.remove(&i) {
                    checked.insert(i);
                }
            })
            .build(k)
            .key(format!("selection-colors/{}/{}", paint.id, paint.property))
            .min_w(0.)
            .grow(1.);
        body.push(
            col()
                .key(format!("paint/{}/{}", paint.id, paint.property))
                .mt(if i == state.start { 1. } else { 0. })
                .help(help)
                .child(
                    row()
                        .h(space::SMALL)
                        .items_center()
                        .gap(space::ROW)
                        .child(toggle)
                        .child(swatch(paint, &paint.color, paint.opacity)),
                )
                .child(
                    note(info)
                        .mt(-space::HAIR)
                        .h(16.)
                        .pl(space::REGULAR)
                        .truncate(),
                ),
        );
    }
    if state.inventory.len() > ROWS {
        body.push(pages(state).key("selection-colors/pages"));
    }
    if !state.inventory.iter().any(|p| p.editable) {
        body.push(
            note(t("Choose an unlocked layer with its own paint.")).key("selection-colors/locked"),
        );
        return body;
    }
    let input = search_input(&state.input, INPUT, t("Hex color or variable"), |s| {
        &mut s.ext.design.colors.input
    });
    body.push(
        col()
            .key("selection-colors/replacement")
            .gap(space::LABEL)
            .child(text(t("Replace with")).font(k.ty.ui).color(k.c.text_base))
            .child(
                row()
                    .h(CONTROL)
                    .px(space::FIELD)
                    .items_center()
                    .radius(k.radius.sm)
                    .fill(ink().field)
                    .child(input.on_submit(preview)),
            ),
    );
    let query = state.input.text.trim();
    let valid = Replacement::parse(s.full(), query).is_ok();
    if !query.is_empty() && !valid {
        let needle = query.to_lowercase();
        let mut matches = s
            .full()
            .design
            .variables
            .iter()
            .filter(|(name, v)| {
                v.kind == VariableKind::Color && name.to_lowercase().contains(&needle)
            })
            .peekable();
        if matches.peek().is_none() {
            body.push(
                note(t(
                    "Enter a hex color like #3366CC or choose a color variable.",
                ))
                .key("selection-colors/no-match"),
            );
        }
        for (name, _) in matches.take(5) {
            let value = name.clone();
            body.push(
                Button::new(name.as_str())
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut Ink| {
                        s.ext.design.colors.input.replace_text(value.clone())
                    })
                    .build(k)
                    .key(format!("selection-colors/choose/{name}"))
                    .w_full()
                    .help(name.clone()),
            );
        }
    }
    let disabled = state.checked.is_empty() || !valid;
    body.push(
        Button::new(t("Preview"))
            .variant(if disabled {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Contrast
            })
            .control_size(ControlSize::Large)
            .disabled(disabled)
            .on_press(preview)
            .build(k)
            .key("selection-colors/preview")
            .w_full(),
    );
    body
}

fn pages(state: &State) -> El {
    let k = &*kit();
    let end = (state.start + ROWS).min(state.inventory.len());
    let range = format!("{}–{} / {}", state.start + 1, end, state.inventory.len());
    row()
        .items_center()
        .gap(space::TIGHT)
        .child(
            Button::new(t("Previous"))
                .variant(ButtonVariant::Ghost)
                .disabled(state.start == 0)
                .on_press(|s: &mut Ink| {
                    let state = &mut s.ext.design.colors;
                    state.start = state.start.saturating_sub(ROWS);
                })
                .build(k)
                .key("selection-colors/previous"),
        )
        .child(note(range).grow(1.).truncate())
        .child(
            Button::new(t("Next"))
                .variant(ButtonVariant::Ghost)
                .disabled(end == state.inventory.len())
                .on_press(move |s: &mut Ink| {
                    let state = &mut s.ext.design.colors;
                    if end < state.inventory.len() {
                        state.start = end;
                    }
                })
                .build(k)
                .key("selection-colors/next"),
        )
}

fn review(s: &Ink, preview: &Preview) -> Vec<El> {
    let k = &*kit();
    let target = match preview.target() {
        Replacement::Variable(name) => tf("Use variable {0}", &[name]),
        Replacement::Literal(code) => tf("Use {0}", &[code]),
    };
    let mut body = vec![
        text(target)
            .key("selection-colors/summary")
            .mt(1.)
            .min_h(18.)
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap(),
    ];
    let count = preview.changes().len();
    if count > 1 {
        body.push(note(tn(count, "{0} paint", "{0} paints")).key("selection-colors/count"));
    }
    for change in preview.changes() {
        let paint = &change.paint;
        body.push(
            col()
                .key(format!("source/{}/{}", paint.id, paint.property))
                .gap(space::HAIR)
                .child(
                    text(title(s, paint))
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .wrap()
                        .help(paint.id.clone()),
                )
                .child(note(detail(paint)).min_h(16.)),
        );
        let headings = row()
            .key("headings")
            .h(16.)
            .gap(space::ROW)
            .child(el().grow(1.))
            .child(note(t("Before")).w(80.))
            .child(note(t("After")).w(78.));
        let rows = change
            .samples
            .iter()
            .enumerate()
            .map(|(index, sample)| comparison(paint, sample).key(format!("theme/{index}")));
        body.push(
            col()
                .key(format!("themes/{}/{}", paint.id, paint.property))
                .gap(space::TIGHT)
                .mt(-space::HAIR)
                .child(headings)
                .child(col().gap(space::ROW).children(rows)),
        );
    }
    body.push(
        row()
            .key("selection-colors/confirm")
            .gap(space::ROW)
            .pt(space::FIELD + space::HAIR)
            .child(
                Button::new(t("Back"))
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut Ink| s.ext.design.colors.preview = None)
                    .build(k)
                    .key("selection-colors/back")
                    .w(76.),
            )
            .child(
                Button::new(t("Apply"))
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Large)
                    .on_press(apply)
                    .build(k)
                    .key("selection-colors/apply")
                    .grow(1.),
            ),
    );
    body
}

fn comparison(paint: &PaintUse, sample: &Sample) -> El {
    let k = &*kit();
    let theme = match sample.theme.len() {
        0 => t("Default").to_owned(),
        1 => sample.theme.values().next().unwrap().clone(),
        _ => sample
            .theme
            .iter()
            .map(|(key, value)| format!("{key} {value}"))
            .collect::<Vec<_>>()
            .join(", "),
    };
    let color = |code: &str| {
        row()
            .w(80.)
            .gap(space::TIGHT)
            .items_center()
            .child(swatch(paint, code, sample.opacity))
            .child(
                text(code.to_owned())
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .truncate()
                    .help(code.to_owned()),
            )
    };
    row()
        .min_h(space::MINI)
        .items_center()
        .gap(space::ROW)
        .child(
            text(theme.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help(theme),
        )
        .child(color(&sample.before))
        .child(color(&sample.after).w(78.))
}
