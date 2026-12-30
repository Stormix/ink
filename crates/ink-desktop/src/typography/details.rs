//! Lists, small capitals, and what the font itself offers.

use ink_model::{ListMarker, Node, Patch, SpanStyle};
use ink_scene::text::{Axis, Fonts};
use rune::{El, el, row, text};
use rune_kit::{Checkbox, headless::Slider};
use serde_json::json;

use super::{change, glyphs, kind, parts, section::every};
use crate::{
    inspector,
    overlay::number,
    settings::{self, t, tf},
    state::Ink,
    theme::kit,
    widgets::{self, CONTROL, choices},
};

const ID: &str = "type-details";

/// Features people choose by hand, with the names designers know them by.
const FEATURES: [(&str, &str); 14] = [
    ("tnum", "Tabular figures"),
    ("pnum", "Proportional figures"),
    ("lnum", "Lining figures"),
    ("onum", "Old-style figures"),
    ("zero", "Slashed zero"),
    ("frac", "Fractions"),
    ("ordn", "Ordinals"),
    ("sups", "Superscript"),
    ("subs", "Subscript"),
    ("case", "Capital forms"),
    ("liga", "Ligatures"),
    ("dlig", "Extra ligatures"),
    ("swsh", "Swashes"),
    ("salt", "Alternate letters"),
];

/// Features that fonts apply unless they are turned off.
const USUAL: &[&str] = &["liga"];

pub fn section(s: &Ink) -> El {
    // The font is only read while someone looks at what it offers.
    let open = settings::prefs().unfolded.iter().any(|id| id == ID);
    let body = if open { body(s) } else { vec![el()] };
    widgets::folded_section(ID, "Type details", body)
}

fn body(s: &Ink) -> Vec<El> {
    let mut body = vec![lists(s)];
    if parts::current(s).is_none() {
        body.push(widgets::field(
            s,
            "paragraph_spacing",
            "Paragraph gap",
            "Extra space between paragraphs",
        ));
    }
    let caps = parts::shared(s, |style| style.small_caps);
    body.push(checkbox("small-caps", t("Small caps"), caps, move |s| {
        let next = caps != Some(true);
        parts::restyle(
            s,
            "Change type",
            |span| span.small_caps = Some(next),
            |_| kind([("small_caps", json!(next))]),
        );
    }));

    let Some((axes, features)) = offered(s) else {
        return body;
    };
    // The weight menu sets this one.
    body.extend(
        axes.into_iter()
            .filter(|axis| axis.tag != "wght")
            .map(|axis| slider(s, axis)),
    );
    let named = FEATURES
        .iter()
        .map(|(tag, name)| ((*tag).to_owned(), t(name).to_owned()));
    let sets = (1..=20).map(|index| {
        let name = tf("Stylistic set {0}", &[&index.to_string()]);
        (format!("ss{index:02}"), name)
    });
    body.extend(
        named
            .chain(sets)
            .filter(|(tag, _)| features.contains(tag))
            .map(|(tag, name)| feature(s, tag, name)),
    );
    body
}

/// What the font of the chosen words has, or nothing when they are in several.
fn offered(s: &Ink) -> Option<(Vec<Axis>, std::collections::BTreeSet<String>)> {
    parts::shared(s, |style| {
        (style.family.to_owned(), style.weight, style.italic)
    })?;
    let fonts = Fonts::of(&s.shown().document);
    let read = |style: &SpanStyle| (fonts.axes(style), fonts.features(style));
    match parts::current(s) {
        Some(part) => {
            let node = parts::layer(s.shown(), &part)?;
            node.styles_in(&part.range).first().map(read)
        }
        None => {
            let node = s.shown().node(s.selection.first()?)?;
            Some(read(&node.text_style()))
        }
    }
}

fn checkbox(key: &str, label: &str, on: Option<bool>, press: impl Fn(&mut Ink) + 'static) -> El {
    row()
        .key(format!("type/{key}"))
        .h(24.)
        .items_center()
        .child(
            Checkbox::new(on == Some(true))
                .indeterminate(on.is_none())
                .label(label)
                .on_toggle(press)
                .build(&kit()),
        )
}

fn feature(s: &Ink, tag: String, name: String) -> El {
    let usual = USUAL.contains(&tag.as_str());
    let on = parts::shared(s, |style| {
        style
            .features
            .get(tag.as_str())
            .map_or(usual, |value| *value > 0)
    });
    checkbox(&tag.clone(), &name, on, move |s| {
        let next = on != Some(true);
        let value = u16::from(next);
        parts::restyle(
            s,
            "Change type",
            |span| {
                span.features.insert(tag.clone(), value);
            },
            |node| {
                let mut features = node.typography.features.clone();
                if usual == next {
                    features.remove(&tag);
                } else {
                    features.insert(tag.clone(), value);
                }
                kind([("features", json!(features))])
            },
        );
    })
}

fn slider(s: &Ink, axis: Axis) -> El {
    let k = &*kit();
    let Axis {
        tag,
        name,
        least,
        most,
        usual,
    } = axis;
    let value = parts::shared(s, |style| {
        style
            .axes
            .get(tag.as_str())
            .copied()
            .unwrap_or(usual)
            .clamp(least, most)
    });
    let shown = value.map_or_else(|| t("Mixed").to_owned(), number);
    let set = move |s: &mut Ink, value: f32, done: bool| {
        if s.writing.is_some() {
            s.finish_drafts();
        }
        let grab = inspector::grab(s);
        let commands = match parts::current(s) {
            Some(part) => parts::spans(s, &part, |span| {
                span.axes.insert(tag.clone(), value);
            }),
            None => {
                let axes = |node: &Node| -> Patch {
                    let mut axes = node.typography.axes.clone();
                    if value == usual {
                        axes.remove(&tag);
                    } else {
                        axes.insert(tag.clone(), value);
                    }
                    kind([("axes", json!(axes))])
                };
                let layers = grab.ids.iter();
                layers
                    .filter_map(|id| Some(s.set(id, axes(s.committed().node(id)?))))
                    .flatten()
                    .collect()
            }
        };
        if done {
            s.apply_from(grab.base, "Change type", commands);
        } else {
            s.preview(commands);
        }
    };
    row()
        .h(CONTROL)
        .gap(6.)
        .items_center()
        .child(
            text(name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(
            widgets::slider(
                Slider::new(format!("type-axis/{name}"), value.unwrap_or(usual))
                    .mixed(value.is_none())
                    .range(least..=most)
                    .step(if most - least <= 2. { 0.01 } else { 1. })
                    .label(name)
                    .value_text(shown.clone())
                    .on_change(set)
                    .on_cancel(Ink::cancel_preview),
            )
            .w(if crate::extensions::right_width(s) < 272. {
                56.
            } else {
                82.
            }),
        )
        .child(
            text(shown)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .w(40.)
                .truncate(),
        )
}

// Lists

const MARKERS: [Option<ListMarker>; 4] = [
    None,
    Some(ListMarker::Bullet),
    Some(ListMarker::Number),
    Some(ListMarker::Letter),
];

type List = Option<(ListMarker, u8)>;

/// The list of the chosen paragraphs, or nothing when they differ.
fn list(s: &Ink) -> Option<List> {
    match parts::place(s) {
        Some(part) => parts::layer(s.shown(), &part)?.list_in(Some(&part.range)),
        None => every(s, |node| node.list_in(None)).flatten(),
    }
}

fn set_list(s: &mut Ink, list: List) {
    if parts::place(s).is_none() {
        return change(s, "Change list", |node| {
            kind([("lists", json!(node.relisted(None, list)))])
        });
    }
    let at = parts::place(s);
    parts::while_typing(s, |s| {
        let part = at.as_ref();
        let commands = part.and_then(|part| {
            let node = parts::layer(s.committed(), part)?;
            let lists = node.relisted(Some(&part.range), list);
            Some(s.set(&part.id, kind([("lists", json!(lists))])))
        });
        s.apply("Change list", commands.unwrap_or_default());
    });
}

fn lists(s: &Ink) -> El {
    let now = list(s);
    let level = now.flatten().map(|(_, level)| level);
    let marker = now.map(|list| list.map(|(marker, _)| marker));
    let markers = choices(
        "text-list",
        &[
            (&glyphs::NO_LIST, "No list"),
            (&glyphs::BULLETS, "Bullets"),
            (&glyphs::NUMBERS, "Numbers"),
            (&glyphs::LETTERS, "Letters"),
        ],
        marker.and_then(|marker| MARKERS.iter().position(|other| *other == marker)),
        move |s, index| {
            let marker = MARKERS[index];
            set_list(s, marker.map(|marker| (marker, level.unwrap_or(0))));
        },
    );
    let Some(Some((marker, level))) = now else {
        return markers;
    };
    let levels = choices(
        "text-list-level",
        &[
            (&glyphs::OUTDENT, "Less indent"),
            (&glyphs::INDENT, "More indent"),
        ],
        None,
        move |s, index| {
            let next = if index == 0 {
                level.saturating_sub(1)
            } else {
                (level + 1).min(8)
            };
            if next != level {
                set_list(s, Some((marker, next)));
            }
        },
    );
    row()
        .gap(8.)
        .child(markers.grow(1.).min_w(0.))
        .child(levels.w(64.).shrink_by(0.))
}
