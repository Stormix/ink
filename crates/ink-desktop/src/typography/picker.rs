//! Browses installed and attached fonts. Names appear at once and samples are drawn off the UI
//! thread for the rows in view.

use crate::wet::{self, Pours};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use crate::widgets::Button;
use ink_model::DocumentFont;
use ink_scene::text::{Family, Fonts};
use rune::{Color, El, GrowthSpec, Key, Pixels, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::headless::Slider;
use rune_kit::{ButtonVariant, ControlSize, Placement, Popover, TextInput};
use serde_json::json;

use super::{attach, parts, section::note, with_family};
use crate::{
    settings::{t, tf, tn},
    state::{Ink, patch},
    theme::{ink, kit},
    widgets::{select_trigger, slider},
};

const ROW: f32 = 46.;
const WIDTH: f32 = 264.;
const SAMPLE_SIZE: f32 = 17.;
/// Samples are drawn at twice their size, which stays sharp on scaled displays.
const DENSITY: f32 = 2.;
/// Samples kept before the ones out of view are dropped.
const KEPT: usize = 400;

/// What a chosen font is for.
#[derive(Clone, PartialEq)]
enum Purpose {
    Layers,
    /// Every use of a missing family, asked for in one of two places.
    Replace(String, Place),
}

/// Where the picker opens. Both can be on screen at once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Inspector,
    Panel,
}

#[derive(Default)]
pub struct State {
    /// The tab it was opened in, and what for. It counts as closed in the others.
    purpose: Option<(u64, Purpose)>,
    search: TextEdit,
    /// The highlighted row.
    cursor: usize,
    opening_family: Option<String>,
    preview: Option<usize>,
    catalog: Option<Catalog>,
    /// Attached fonts of the catalog being read.
    reading: Option<(u64, Vec<DocumentFont>)>,
    samples: HashMap<String, Option<Pixels>>,
    /// The text color the samples were drawn in.
    tint: [u8; 3],
    drawing: bool,
    seen: Range<usize>,
}

struct Catalog {
    tab: u64,
    fonts: Fonts,
    /// The attached fonts it was read with.
    attached: Vec<DocumentFont>,
    families: Arc<[Family]>,
}

fn state(s: &mut Ink) -> &mut State {
    &mut s.ext.typography.picker
}

fn purpose(s: &Ink) -> Option<&Purpose> {
    let (tab, purpose) = s.ext.typography.picker.purpose.as_ref()?;
    (*tab == s.tab_id).then_some(purpose)
}

fn open(s: &mut Ink, purpose: Purpose, tx: &mut Tx) {
    s.finish_drafts();
    s.open = None;
    let tab = s.tab_id;
    let family = (ink().wet.is_some() && purpose == Purpose::Layers)
        .then(|| {
            parts::shared(s, |style| {
                ink_model::families(style.family)
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
        })
        .flatten();
    let picker = state(s);
    picker.opening_family = family;
    picker.preview = None;
    picker.purpose = Some((tab, purpose));
    picker.search = TextEdit::new("");
    picker.cursor = 0;
    read(s);
    tx.focus("font-search", false);
}

fn close(s: &mut Ink) {
    if state(s).preview.take().is_some() {
        s.cancel_preview();
    }
    state(s).purpose = None;
}

pub(super) fn catalog(s: &Ink) -> Option<(Fonts, Arc<[Family]>)> {
    let catalog = s.ext.typography.picker.catalog.as_ref()?;
    (catalog.tab == s.tab_id && catalog.attached == s.full().fonts)
        .then(|| (catalog.fonts.clone(), catalog.families.clone()))
}

/// Attached faces belong to the tab that supplied them.
pub(super) fn read(s: &mut Ink) {
    let document = s.committed().document.clone();
    let tab = s.tab_id;
    let picker = &s.ext.typography.picker;
    if catalog(s).is_some()
        || picker
            .reading
            .as_ref()
            .is_some_and(|(id, fonts)| *id == tab && fonts == &document.fonts)
    {
        return;
    }
    let picker = state(s);
    picker.catalog = None;
    picker.samples.clear();
    picker.reading = Some((tab, document.fonts.clone()));
    s.link.run(
        move || {
            let fonts = Fonts::of(&document).fork();
            let families = fonts.families().into();
            Catalog {
                tab,
                fonts,
                attached: document.fonts.clone(),
                families,
            }
        },
        |s, catalog, _| {
            let picker = state(s);
            // Another document's list may have been asked for since.
            if picker
                .reading
                .as_ref()
                .is_some_and(|(tab, fonts)| *tab == catalog.tab && *fonts == catalog.attached)
            {
                picker.reading = None;
                picker.catalog = Some(catalog);
                picker.samples.clear();
                draw(s);
            }
        },
    );
}

/// Families whose name has every typed word, attached ones first.
fn matches(s: &Ink) -> Vec<usize> {
    let picker = &s.ext.typography.picker;
    let Some(catalog) = &picker.catalog else {
        return vec![];
    };
    let query = picker.search.text.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<usize> = catalog
        .families
        .iter()
        .enumerate()
        .filter(|(_, family)| {
            let name = family.name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        })
        .map(|(index, _)| index)
        .collect();
    found.sort_by_key(|index| {
        let family = &catalog.families[*index];
        (
            picker.opening_family.as_ref() != Some(&family.name),
            !family.attached,
        )
    });
    found
}

fn text_color() -> [u8; 3] {
    let hex = kit().c.text_base.hex();
    [1, 3, 5].map(|at| {
        hex.get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .unwrap_or(128)
    })
}

/// Draws the samples in view that are missing, one batch at a time.
fn draw(s: &mut Ink) {
    let found = matches(s);
    let tint = text_color();
    let picker = state(s);
    if picker.tint != tint {
        picker.tint = tint;
        picker.samples.clear();
    }
    let Some(catalog) = picker.catalog.as_ref().filter(|_| !picker.drawing) else {
        return;
    };
    let end = picker.seen.end.min(found.len());
    let names: Vec<String> = found[picker.seen.start.min(end)..end]
        .iter()
        .map(|index| catalog.families[*index].name.clone())
        .filter(|name| !picker.samples.contains_key(name))
        .collect();
    if names.is_empty() {
        return;
    }
    if picker.samples.len() > KEPT {
        let seen: HashSet<&String> = found[picker.seen.start.min(end)..end]
            .iter()
            .map(|index| &catalog.families[*index].name)
            .collect();
        picker.samples.retain(|name, _| seen.contains(name));
    }
    let fonts = catalog.fonts.clone();
    let families = catalog.families.clone();
    picker.drawing = true;
    s.link.run(
        move || {
            let drawn: Vec<_> = names
                .into_iter()
                .map(|name| {
                    let sample = fonts.sample(&name, &name, SAMPLE_SIZE * DENSITY, tint);
                    (name, sample)
                })
                .collect();
            (families, drawn)
        },
        move |s, (families, drawn), _| {
            let picker = state(s);
            picker.drawing = false;
            let same = picker
                .catalog
                .as_ref()
                .is_some_and(|catalog| Arc::ptr_eq(&families, &catalog.families));
            if same && picker.tint == tint {
                picker
                    .samples
                    .extend(drawn.into_iter().map(|(name, sample)| {
                        let pixels = sample.map(|sample| {
                            Pixels::from_rgba(sample.width, sample.height, sample.rgba)
                        });
                        (name, pixels)
                    }));
            }
            draw(s);
        },
    );
}

fn pick(s: &mut Ink, family: &str) {
    let purpose = purpose(s).cloned();
    close(s);
    match purpose {
        Some(Purpose::Layers) => parts::restyle(
            s,
            "Change font",
            |span| {
                let own = span.font_family.as_deref().unwrap_or_default();
                span.font_family = Some(with_family(own, family));
            },
            |node| patch([("font_family", json!(with_family(&node.font_family, family)))]),
        ),
        Some(Purpose::Replace(missing, _)) => attach::replace(s, &missing, family),
        None => {}
    }
}

fn pick_row(s: &mut Ink, row: usize) {
    let found = matches(s);
    let name = s
        .ext
        .typography
        .picker
        .catalog
        .as_ref()
        .zip(found.get(row))
        .map(|(catalog, index)| catalog.families[*index].name.clone());
    if let Some(name) = name {
        pick(s, &name);
    }
}

/// The font field. It opens the picker, which also serves `replace_button`.
pub fn trigger(s: &Ink, layer: &mut Vec<El>, family: Option<&str>) -> El {
    let purpose = purpose(s);
    let shown = match family {
        Some("") => t("Choose a font"),
        Some(family) => family,
        None => t("Mixed"),
    };
    let trigger = select_trigger("", shown)
        .h(crate::theme::space::REGULAR)
        .fill(Color::TRANSPARENT)
        .key("font-family")
        .role("button")
        .label(t("Font family"))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if self::purpose(s).is_some() {
                close(s);
            } else {
                open(s, Purpose::Layers, tx);
            }
        });
    let here = matches!(
        purpose,
        Some(Purpose::Layers | Purpose::Replace(_, Place::Inspector))
    );
    popover(s, layer, "font-picker", trigger, here, 27.)
}

/// Opens the picker to replace a missing family everywhere.
pub fn replace_button(family: &str, place: Place) -> El {
    let missing = family.to_owned();
    Button::new(t("Replace everywhere…"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            open(s, Purpose::Replace(missing.clone(), place), tx)
        })
        .build(&kit())
        .key(format!("replace-font/{family}"))
}

/// Shows the picker beside the fonts panel while it replaces a font listed there.
pub fn anchor(s: &Ink, layer: &mut Vec<El>, el: El) -> El {
    let replacing = matches!(purpose(s), Some(Purpose::Replace(_, Place::Panel)));
    popover(s, layer, "font-replacer", el, replacing, 10.)
}

fn popover(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    trigger: El,
    open: bool,
    gutter: f32,
) -> El {
    let wet = sample_mode(s);
    let mut popover = Popover::new(key)
        .label(t("Fonts"))
        .open(open)
        .placement(if wet {
            Placement::Left
        } else {
            Placement::LeftStart
        })
        .gutter(gutter)
        .padding(8.)
        .width(if wet { 236. } else { WIDTH })
        .trigger(trigger)
        .on_close(close);
    if open {
        popover = popover.child(content(s));
    }
    popover.pour_left(&kit(), layer)
}

fn sample_mode(s: &Ink) -> bool {
    ink().wet.is_some() && purpose(s) == Some(&Purpose::Layers)
}

fn preview(s: &mut Ink, index: usize, on: bool) {
    if !on {
        if state(s).preview == Some(index) {
            state(s).preview = None;
            s.cancel_preview();
        }
        return;
    }
    if !sample_mode(s) {
        return;
    }
    let family = name(s, index);
    let commands = if let Some(part) = parts::current(s) {
        parts::spans(s, &part, |span| {
            let own = span.font_family.as_deref().unwrap_or_default();
            span.font_family = Some(with_family(own, family));
        })
    } else {
        super::targets(s)
            .into_iter()
            .flat_map(|id| {
                let Some(node) = s.committed().node(&id) else {
                    return vec![];
                };
                s.set(
                    &id,
                    patch([("font_family", json!(with_family(&node.font_family, family)))]),
                )
            })
            .collect()
    };
    state(s).preview = Some(index);
    s.preview(commands);
}

fn specimen(s: &Ink, search: El) -> El {
    let k = &*kit();
    let picker = &s.ext.typography.picker;
    let family = parts::shared(s, |style| {
        ink_model::families(style.family)
            .next()
            .unwrap_or_default()
            .to_owned()
    })
    .unwrap_or_default();
    let weight = parts::shared(s, |style| style.weight).unwrap_or(400);
    let sample: String = s
        .selection
        .first()
        .and_then(|id| s.shown().node(id))
        .and_then(|node| node.text.lines().next())
        .unwrap_or("Aa")
        .chars()
        .take(7)
        .collect();
    let size = (328. / sample.chars().count().max(1) as f32).min(56.);
    let style = rune::TextStyle::new(size, f32::from(weight))
        .family(rune::Family::intern(&family))
        .tracking(-size * 0.03)
        .lh(70.);
    let empty = picker.search.text.is_empty();
    row()
        .size(220., 92.)
        .center()
        .fill(ink().context.cell)
        .on_press(|_: &mut Ink, tx: &mut Tx| tx.focus("font-search", false))
        .focus_within_ring(1., 0., k.c.border_focus)
        .children(empty.then(|| {
            text(if sample.is_empty() {
                "Aa".to_owned()
            } else {
                sample
            })
            .font(style)
            .color(k.c.text_base)
            .truncate()
        }))
        .child(
            search
                .absolute(0., 32.)
                .w(220.)
                .opacity(if empty { 0. } else { 1. }),
        )
        .help(t("Type to search fonts"))
}

fn weight(s: &Ink) -> El {
    let k = &*kit();
    let weight = parts::shared(s, |style| style.weight).unwrap_or(400);
    let control = Slider::new("picker-weight", f32::from(weight))
        .range(100. ..=900.)
        .step(100.)
        .label(t("Font weight"))
        .value_text(weight.to_string())
        .on_cancel(|s: &mut Ink| s.cancel_preview())
        .on_change(|s: &mut Ink, value, done| {
            let weight = (value / 100.).round() as u16 * 100;
            let words = |span: &mut ink_model::TextSpan| span.font_weight = Some(weight);
            let fields = || patch([("font_weight", json!(weight))]);
            if done {
                s.cancel_preview();
                parts::restyle(s, "Change type", words, |_| fields());
            } else {
                let commands = if let Some(part) = parts::current(s) {
                    parts::spans(s, &part, words)
                } else {
                    super::targets(s)
                        .into_iter()
                        .flat_map(|id| s.set(&id, fields()))
                        .collect()
                };
                s.preview(commands);
            }
        });
    row()
        .size(220., 36.)
        .px(8.)
        .gap(10.)
        .items_center()
        .child(text(t("Weight")).font(k.ty.small).color(k.c.text_muted))
        .child(slider(control).grow(1.))
        .child(
            text(weight.to_string())
                .font(k.ty.mono)
                .color(k.c.text_base),
        )
}

fn content(s: &Ink) -> El {
    let k = &*kit();
    let picker = &s.ext.typography.picker;
    let found = Rc::new(matches(s));
    let count = found.len();
    let rows = found.clone();
    let search = TextInput::new(&picker.search)
        .width(None)
        .placeholder(t("Search fonts"))
        .label(t("Search fonts"))
        .on_edit(|s: &mut Ink| &mut state(s).search)
        .on_change(|s: &mut Ink, tx| {
            if state(s).preview.take().is_some() {
                s.cancel_preview();
            }
            state(s).cursor = 0;
            tx.scroll_to_instant("font-list", 0., 0.);
            draw(s);
        })
        .on_submit(|s: &mut Ink, _| {
            let row = state(s).cursor;
            pick_row(s, row);
        })
        .on_key(move |s: &mut Ink, e, tx| {
            let picker = state(s);
            match e.key {
                Key::Down => picker.cursor = (picker.cursor + 1).min(count.saturating_sub(1)),
                Key::Up => picker.cursor = picker.cursor.saturating_sub(1),
                Key::Escape => {
                    close(s);
                    return true;
                }
                _ => return false,
            }
            if let Some(index) = rows.get(state(s).cursor) {
                tx.scroll_into_view_in("font-list", format!("font/{}", name(s, *index)));
            }
            true
        })
        .build(k)
        .key("font-search");

    let wet = sample_mode(s);
    let height = if wet { 36. } else { ROW };
    let mut out = if wet {
        col()
            .size(220., 416.)
            .child(specimen(s, search))
            .child(weight(s))
    } else {
        col().gap(6.).child(search)
    };
    if let Some(Purpose::Replace(missing, _)) = purpose(s) {
        out = out.child(note(&tf(
            "Choose a font to use instead of {0}.",
            &[missing],
        )));
    }
    if picker.catalog.is_none() {
        return out.child(note(t("Reading fonts…")));
    }
    if found.is_empty() {
        return out.child(note(t("No font has that name.")));
    }
    let keys = found.clone();
    let list = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            height,
            move |s: &Ink, i| Cow::Owned(format!("font/{}", name(s, keys[i]))),
            move |s: &Ink, i| line(s, found[i], i),
        )
        .on_visible_rows(|s: &mut Ink, rows| {
            state(s).seen = rows;
            draw(s);
            false
        });
    out.child(
        k.scroll_bar(
            col()
                .key("font-list")
                .max_h(if wet { height * 8. } else { height * 7. })
                .scroll(ScrollSpec::default())
                .role("listbox")
                .child(list),
        ),
    )
}

fn name(s: &Ink, index: usize) -> &str {
    let catalog = s.ext.typography.picker.catalog.as_ref();
    catalog
        .and_then(|catalog| catalog.families.get(index))
        .map_or("", |family| family.name.as_str())
}

/// A family's sample over its plain name, so symbol fonts can still be told apart.
fn line(s: &Ink, index: usize, position: usize) -> El {
    let k = &*kit();
    let picker = &s.ext.typography.picker;
    let family = picker
        .catalog
        .as_ref()
        .and_then(|catalog| catalog.families.get(index));
    let Some(family) = family else {
        return el().h(ROW);
    };
    let on = picker.cursor == position;
    let sample = match picker.samples.get(&family.name) {
        Some(Some(pixels)) => {
            let (width, height) = pixels.size();
            let (width, height) = (width as f32 / DENSITY, height as f32 / DENSITY);
            // Long names and tall scripts shrink into the row.
            let fit = (200. / width).min(20. / height).min(1.);
            el().size(width * fit, height * fit).pixels(pixels)
        }
        Some(None) => el().h(20.),
        None => el().size(96., 9.).radius(k.radius.xs).fill(k.c.hover),
    };
    if sample_mode(s) {
        let chosen = family.name.clone();
        let key = format!("font/{chosen}");
        let active = on && picker.preview.is_none();
        let label = if matches!(picker.samples.get(&family.name), Some(Some(_))) {
            sample
        } else {
            text(chosen.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
        };
        let line = row()
            .key(key.clone())
            .size(220., 36.)
            .px(11.)
            .items_center()
            .role("option")
            .label(chosen.clone())
            .help(chosen.clone())
            .fill(if active { k.c.hover } else { k.c.layer_01 })
            .on_hover_change(move |s: &mut Ink, on, _| preview(s, index, on))
            .on_press(move |s: &mut Ink| pick(s, &chosen))
            .child(label);
        return wet::row(key, k.c.layer_01, k.c.text_base, line);
    }
    let styles = family.faces.len();
    let detail = if family.attached {
        Some(t("In this document").to_owned())
    } else {
        (styles > 1).then(|| tn(styles, "{0} style", "{0} styles"))
    };
    let small = |label: String| text(label).font(k.ty.small).color(k.c.text_muted);
    let chosen = family.name.clone();
    let row = row()
        .key(format!("font/{}", family.name))
        .w_full()
        .h(ROW)
        .px(8.)
        .items_center()
        .radius(k.radius.sm)
        .role("option")
        .label(family.name.clone())
        .on_press(move |s: &mut Ink| pick(s, &chosen))
        .child(
            col()
                .gap(2.)
                .grow(1.)
                .min_w(0.)
                .child(row().h(20.).items_center().child(sample))
                .child(
                    row()
                        .gap(8.)
                        .child(small(family.name.clone()).grow(1.).min_w(0.).truncate())
                        .children(detail.map(small)),
                ),
        );
    if on {
        row.fill(k.c.hover)
    } else {
        k.interactive(row)
    }
}
