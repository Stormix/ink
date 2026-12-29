//! The inspector's text section.

use ink_model::{Node, TextAlign, VerticalAlign};
use ink_scene::text::Fonts;
use rune::{Color, El, col, row, text};
use serde_json::json;

use super::{Toggle, change, glyphs, kind, parts, picker, toggle};
use crate::{
    design::tokens::{self, Subject},
    icons::icon,
    settings::{t, tf, tn},
    state::{Ink, patch},
    theme::{ink, kit},
    widgets::{self, choices, mini, pair, word_pair},
};

const WEIGHTS: [(u16, &str); 10] = [
    (100, "Thin"),
    (200, "Extra light"),
    (300, "Light"),
    (350, "Semilight"),
    (400, "Regular"),
    (500, "Medium"),
    (600, "Semibold"),
    (700, "Bold"),
    (800, "Extra bold"),
    (900, "Black"),
];

/// A value every selected layer has.
pub fn every<T: PartialEq>(s: &Ink, read: impl Fn(&Node) -> T) -> Option<T> {
    let mut values = s
        .selection
        .iter()
        .filter_map(|id| s.shown().node(id))
        .map(read);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

pub fn section(s: &Ink, layer: &mut Vec<El>) -> El {
    let fonts = Fonts::of(&s.shown().document);
    let family = parts::shared(s, |style| {
        let first = ink_model::families(style.family).next();
        first.unwrap_or_default().to_owned()
    });
    if let Some(part) = parts::current(s) {
        return widgets::section(
            "Text",
            studio_button(),
            words(s, layer, &fonts, family, &part),
        );
    }
    let missing = family.as_deref().filter(|family| !fonts.has(family));

    let mut body = vec![
        crate::design::style_picker(s, layer, ink_model::StyleKind::Text),
        beside(s, layer, "font_family", |layer| {
            picker::trigger(s, layer, family.as_deref())
        }),
    ];
    if let Some(family) = missing {
        body.push(
            col()
                .key("missing-font")
                .gap(8.)
                .child(note(&tf(
                    "{0} is missing, so another font stands in.",
                    &[family],
                )))
                .child(picker::replace_button(family, picker::Place::Inspector)),
        );
    }
    body.push(word_pair(
        widgets::linked_field(s, layer, "font_size", "font_size", "Size", "Font size"),
        beside(s, layer, "font_weight", |layer| {
            weight(s, layer, &fonts, family.as_deref())
        }),
    ));
    body.push(word_pair(
        widgets::linked_field(
            s,
            layer,
            "line_height",
            "typography.line_height",
            "Line",
            "Line height, as a multiple of the font size, a percentage, px or Auto",
        ),
        widgets::linked_field(
            s,
            layer,
            "letter_spacing",
            "typography.letter_spacing",
            "Space",
            "Letter spacing, in px or as a percentage of the font size",
        ),
    ));

    const ACROSS: [TextAlign; 4] = [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ];
    let across = every(s, |n| match n.typography.align {
        TextAlign::Start => TextAlign::Left,
        align => align,
    });
    body.push(choices(
        "text-align",
        &[
            (&glyphs::LEFT, "Align left"),
            (&glyphs::CENTER, "Align centre"),
            (&glyphs::RIGHT, "Align right"),
            (&glyphs::JUSTIFY, "Justify"),
        ],
        across.and_then(|align| ACROSS.iter().position(|other| *other == align)),
        |s, index| change(s, "Align text", |_| kind([("align", json!(ACROSS[index]))])),
    ));

    const DOWN: [VerticalAlign; 3] = [
        VerticalAlign::Top,
        VerticalAlign::Middle,
        VerticalAlign::Bottom,
    ];
    let down = every(s, |n| n.typography.vertical_align);
    body.push(pair(
        choices(
            "text-vertical-align",
            &[
                (&glyphs::TOP, "Align to the top of the box"),
                (&glyphs::MIDDLE, "Align to the middle of the box"),
                (&glyphs::BOTTOM, "Align to the bottom of the box"),
            ],
            down.and_then(|align| DOWN.iter().position(|other| *other == align)),
            |s, index| {
                change(s, "Align text", |_| {
                    kind([("vertical_align", json!(DOWN[index]))])
                })
            },
        ),
        styles(s),
    ));

    let link = every(s, |n| n.typography.link.clone()).flatten();
    let mut address = row().gap(4.).items_center().child(
        widgets::field(s, "link", "Link", "Web or mail address")
            .grow(1.)
            .min_w(0.),
    );
    if let Some(link) = link {
        address = address.child(mini(
            "open-link".into(),
            &glyphs::OPEN,
            t("Open the link"),
            move |s, tx| {
                if tx.open_url(&link).is_err() {
                    s.fail(t("The link couldn’t be opened"), link.clone());
                }
            },
        ));
    }
    body.push(address);
    if s.writing.is_some() {
        body.push(note("Select words to style only them."));
    }
    body.extend(styled(s));
    widgets::section("Text", studio_button(), body)
}

fn studio_button() -> Vec<El> {
    vec![mini(
        "open-font-studio".into(),
        &crate::icons::FONTS,
        "Open Font Studio",
        super::open_studio,
    )]
}

/// The settings that part of a text can have, for the words chosen in it.
fn words(
    s: &Ink,
    layer: &mut Vec<El>,
    fonts: &Fonts,
    family: Option<String>,
    part: &parts::Part,
) -> Vec<El> {
    // Variables only reach whole layers, so these have no button for them.
    let plain = |control: El| {
        row()
            .w_full()
            .h(widgets::CONTROL)
            .items_center()
            .radius(kit().radius.sm)
            .fill(ink().field)
            .child(control.grow(1.).min_w(0.))
    };
    let family = family.as_deref();
    vec![
        parts::scope(part),
        plain(picker::trigger(s, layer, family)),
        word_pair(
            widgets::field(s, "font_size", "Size", "Font size"),
            plain(weight(s, layer, fonts, family)),
        ),
        word_pair(
            widgets::field(
                s,
                "letter_spacing",
                "Space",
                "Letter spacing, in px or as a percentage of the font size",
            ),
            styles(s),
        ),
        crate::appearance::plain_color(s, layer, crate::appearance::Field::Words),
    ]
}

/// Says that parts of the layer look different, with a way to undo that.
fn styled(s: &Ink) -> Option<El> {
    let count = s.shown().node(s.single()?)?.typography.spans.len();
    (count > 0).then(|| {
        row()
            .key("styled-parts")
            .gap(6.)
            .items_center()
            .child(
                note(&tn(
                    count,
                    "{0} part has its own style",
                    "{0} parts have their own style",
                ))
                .grow(1.)
                .min_w(0.),
            )
            .child(mini(
                "styled-parts/clear".into(),
                &crate::icons::CLOSE,
                t("Clear part styles"),
                |s, _| {
                    parts::while_typing(s, |s| {
                        change(s, "Clear part styles", |_| kind([("spans", json!([]))]));
                    });
                },
            ))
    })
}

/// A choice with the button for variables next to it, or the variable it follows.
fn beside(
    s: &Ink,
    layer: &mut Vec<El>,
    path: &'static str,
    plain: impl FnOnce(&mut Vec<El>) -> El,
) -> El {
    tokens::control(s, layer, Subject::Property(path), "", |layer, link| {
        row()
            .w_full()
            .h(widgets::CONTROL)
            .items_center()
            .radius(kit().radius.sm)
            .fill(ink().field)
            .child(plain(layer).grow(1.).min_w(0.))
            .child(link)
    })
}

/// The weights the family has. A layer keeps showing one it asks for that the family lacks.
fn weight(s: &Ink, layer: &mut Vec<El>, fonts: &Fonts, family: Option<&str>) -> El {
    let current = parts::shared(s, |style| style.weight);
    let faces = family.map(|family| fonts.faces(family)).unwrap_or_default();
    let mut weights: Vec<u16> = if faces.is_empty() || faces.iter().any(|face| face.variable) {
        WEIGHTS.iter().map(|(weight, _)| *weight).collect()
    } else {
        faces.iter().map(|face| face.weight).collect()
    };
    weights.extend(current);
    weights.sort_unstable();
    weights.dedup();
    let options: Vec<(String, String)> = weights
        .iter()
        .map(|weight| {
            let name = WEIGHTS.iter().find(|(known, _)| known == weight);
            (
                weight.to_string(),
                name.map_or_else(|| weight.to_string(), |(_, name)| t(name).to_owned()),
            )
        })
        .collect();
    let options: Vec<(&str, &str)> = options
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let current = current.map(|weight| weight.to_string());
    widgets::select_menu(
        s,
        layer,
        "font-weight",
        "",
        &options,
        current.as_deref(),
        |trigger| trigger.fill(Color::TRANSPARENT),
        |s, weight, _| {
            if let Ok(weight) = weight.parse::<u16>() {
                parts::restyle(
                    s,
                    "Change type",
                    |span| span.font_weight = Some(weight),
                    |_| patch([("font_weight", json!(weight))]),
                );
            }
        },
    )
}

/// Styles that combine, unlike `choices`.
fn styles(s: &Ink) -> El {
    let k = &*kit();
    let mut out = row()
        .key("text-styles")
        .h(widgets::CONTROL)
        .padding(2.)
        .gap(2.)
        .radius(k.radius.sm)
        .fill(ink().field);
    let all = [
        (
            Toggle::Italic,
            &glyphs::ITALIC,
            "Italic",
            parts::shared(s, |style| style.italic),
        ),
        (
            Toggle::Underline,
            &glyphs::UNDERLINE,
            "Underline",
            parts::shared(s, |style| style.underline),
        ),
        (
            Toggle::Strikethrough,
            &glyphs::STRIKE,
            "Strikethrough",
            parts::shared(s, |style| style.strikethrough),
        ),
    ];
    for (style, glyph, label, on) in all {
        let on = on == Some(true);
        let button = row()
            .key(format!("text-styles/{label}"))
            .grow(1.)
            .center()
            .radius(k.radius.xs)
            .role("button")
            .label(t(label))
            .help(t(label))
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| toggle(s, style))
            .child(icon(glyph, 16.).color(if on { ink().on_row } else { k.c.icon_muted }));
        out = out.child(if on {
            button.fill(ink().row)
        } else {
            k.interactive(button)
        });
    }
    out
}

pub fn note(message: &str) -> El {
    let k = &*kit();
    text(message.to_owned())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}
