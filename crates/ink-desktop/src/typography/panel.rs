//! The document's fonts: which are missing, and which files it carries.

use std::collections::BTreeMap;

use crate::widgets::Button;
use ink_model::DocumentFont;
use ink_scene::text::Fonts;
use rune::{El, col, row, text};
use rune_kit::{ButtonVariant, ControlSize};

use super::{attach, picker, section::note};
use crate::{
    icons,
    settings::{t, tf, tn},
    state::Ink,
    theme::kit,
    widgets::{mini, section},
};

pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    if let Some(studio) = super::studio::panel(s) {
        return studio;
    }
    let shown = s.committed();
    let missing = Fonts::of(s.full()).missing(s.expanded_document());
    let mut body = col().key("fonts").w_full().pb(4.).child(
        row().px(crate::theme::space::EDGE).py(8.).child(
            Button::new(t("Open Font Studio"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(super::open_studio)
                .build(&kit())
                .w_full()
                .key("fonts/studio"),
        ),
    );
    if !missing.is_empty() {
        let rows = missing
            .iter()
            .map(|(family, layers)| {
                col()
                    .key(format!("missing/{family}"))
                    .gap(8.)
                    .child(line(
                        family,
                        &tn(layers.len(), "Used by {0} layer", "Used by {0} layers"),
                        vec![],
                    ))
                    .child(picker::replace_button(family, picker::Place::Panel))
            })
            .collect();
        body = body.child(section("Missing", vec![], rows));
    }

    let mut families: BTreeMap<&str, Vec<&DocumentFont>> = BTreeMap::new();
    for font in &shown.document.fonts {
        families.entry(&font.family).or_default().push(font);
    }
    let mut rows = vec![];
    for (family, mut faces) in families {
        faces.sort_by_key(|face| (face.weight, face.italic));
        rows.push(group(family, &faces));
    }
    if rows.is_empty() {
        rows.push(note(t(
            "Drop WOFF2, TTF, OTF, TTC or OTC files here or on the canvas. Ink saves them only in this document.",
        )));
    }
    rows.push(
        Button::new(t("Add fonts…"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Large)
            .on_press(attach::choose_files)
            .build(&kit())
            .key("add-fonts"),
    );
    let body = body
        .child(section("In this document", vec![], rows))
        .on_drop_files(|s: &mut Ink, paths, _| {
            if !attach::take_fonts(s, paths).is_empty() {
                s.say(
                    t("Some files aren’t fonts"),
                    t("Drop images on the canvas to place them"),
                );
            }
        });
    picker::anchor(s, layer, body)
}

fn line(name: &str, detail: &str, trailing: Vec<El>) -> El {
    let k = &*kit();
    row()
        .gap(6.)
        .items_center()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(
                    text(name.to_owned())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(detail.to_owned())
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .children(trailing)
}

/// A family with its styles underneath. A collection file leaves as a whole.
fn group(family: &str, faces: &[&DocumentFont]) -> El {
    let whole = family.to_owned();
    let mut out = col().key(format!("attached/{family}")).gap(4.).child(line(
        family,
        &tn(faces.len(), "{0} style", "{0} styles"),
        vec![mini(
            format!("remove-family/{family}"),
            &icons::TRASH,
            &tf("Remove {0}", &[family]),
            move |s, _| attach::remove_family(s, &whole),
        )],
    ));
    for face in faces {
        let asset = face.asset.clone();
        let style = if face.style.is_empty() {
            face.weight.to_string()
        } else {
            face.style.clone()
        };
        out = out.child(
            row().pl(8.).child(
                line(
                    &style,
                    &face.file,
                    vec![mini(
                        format!("remove-font/{}/{}", face.asset, face.index),
                        &icons::CLOSE,
                        &tf("Remove {0}", &[&face.file]),
                        move |s, _| attach::remove(s, &asset),
                    )],
                )
                .grow(1.)
                .min_w(0.),
            ),
        );
    }
    out
}
