//! The Texture section: noise over the selected layers and a rough edge around them.

use ink_model::{
    Command, MAX_NOISE_COLORS, MAX_ROUGH_DEPTH, MAX_TEXTURE_SEED, Node, Noise, Patch, RoughEdge,
    TEXTURE_SIZES,
};
use rune::{El, row, text};
use rune_kit::Switch;
use serde_json::json;

use super::{
    act,
    field::{Field, build},
    paints::button,
    picker,
};
use crate::{
    icons,
    overlay::number,
    settings::t,
    state::Ink,
    theme::kit,
    widgets::{folded_section, mini, select, word_pair},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    Color(usize),
    Grain,
    Density,
    Opacity,
    Seed,
    Depth,
    Notch,
    EdgeSeed,
}

const COUNTS: [(&str, &str); 3] = [("one", "One"), ("two", "Two"), ("many", "Many")];
/// Colors a longer list gets, the first ones it does not have yet.
const PALETTE: [&str; 8] = [
    "#FF6B35", "#2A9D8F", "#F4D35E", "#FFFFFF", "#111111", "#3A86FF", "#E63988", "#8AC926",
];
const FEW: usize = 4;

pub fn read(node: &Node, knob: Knob) -> Option<String> {
    let look = &node.appearance;
    let noise = look.noise.as_ref();
    let edge = look.rough_edge.as_ref();
    Some(match knob {
        Knob::Color(index) => return noise?.colors.get(index).cloned(),
        Knob::Grain => number(noise?.size),
        Knob::Density => number(noise?.density * 100.),
        Knob::Opacity => number(noise?.opacity * 100.),
        Knob::Seed => noise?.seed.to_string(),
        Knob::Depth => number(edge?.depth),
        Knob::Notch => number(edge?.size),
        Knob::EdgeSeed => edge?.seed.to_string(),
    })
}

pub fn write_number(s: &Ink, ids: &[String], knob: Knob, value: f32) -> Vec<Command> {
    let share = (value / 100.).clamp(0., 1.);
    let size = value.clamp(*TEXTURE_SIZES.start(), *TEXTURE_SIZES.end());
    let seed = value.round().clamp(0., MAX_TEXTURE_SEED as f32) as u32;
    let noise =
        |set: &dyn Fn(&mut Noise)| edit_noise(s, ids, |noise| noise.as_mut().map(set).is_some());
    let edge =
        |set: &dyn Fn(&mut RoughEdge)| edit_edge(s, ids, |edge| edge.as_mut().map(set).is_some());
    match knob {
        Knob::Color(_) => vec![],
        Knob::Grain => noise(&|noise| noise.size = size),
        Knob::Density => noise(&|noise| noise.density = share),
        Knob::Opacity => noise(&|noise| noise.opacity = share),
        Knob::Seed => noise(&|noise| noise.seed = seed),
        Knob::Depth => edge(&|edge| edge.depth = value.clamp(0., MAX_ROUGH_DEPTH)),
        Knob::Notch => edge(&|edge| edge.size = size),
        Knob::EdgeSeed => edge(&|edge| edge.seed = seed),
    }
}

pub fn write_color(s: &Ink, ids: &[String], knob: Knob, color: &str) -> Vec<Command> {
    let Knob::Color(index) = knob else {
        return vec![];
    };
    edit_colors(s, ids, |colors| {
        colors.get_mut(index).is_some_and(|own| {
            *own = color.into();
            true
        })
    })
}

fn edit_noise(s: &Ink, ids: &[String], edit: impl Fn(&mut Option<Noise>) -> bool) -> Vec<Command> {
    let one = |id: &String| {
        let mut noise = s.committed().node(id)?.appearance.noise.clone();
        edit(&mut noise).then(|| s.set(id, look(json!({ "noise": noise }))))
    };
    ids.iter().filter_map(one).flatten().collect()
}

fn edit_edge(
    s: &Ink,
    ids: &[String],
    edit: impl Fn(&mut Option<RoughEdge>) -> bool,
) -> Vec<Command> {
    let one = |id: &String| {
        let mut edge = s.committed().node(id)?.appearance.rough_edge;
        edit(&mut edge).then(|| s.set(id, look(json!({ "rough_edge": edge }))))
    };
    ids.iter().filter_map(one).flatten().collect()
}

fn look(appearance: serde_json::Value) -> Patch {
    Patch::from_iter([("appearance".to_owned(), appearance)])
}

fn edit_colors(s: &Ink, ids: &[String], edit: impl Fn(&mut Vec<String>) -> bool) -> Vec<Command> {
    edit_noise(s, ids, |noise| {
        noise.as_mut().is_some_and(|noise| edit(&mut noise.colors))
    })
}

fn change_colors(s: &mut Ink, edit: impl Fn(&mut Vec<String>) -> bool) {
    act(s, "Change noise colours", |s, ids| {
        edit_colors(s, ids, edit)
    });
}

fn extend(colors: &mut Vec<String>) {
    let unused = PALETTE
        .iter()
        .find(|color| !colors.iter().any(|own| own == *color));
    colors.push((*unused.unwrap_or(&PALETTE[0])).into());
}

fn count(colors: &[String]) -> &'static str {
    match colors.len() {
        0 | 1 => "one",
        2 => "two",
        _ => "many",
    }
}

fn recount(colors: &mut Vec<String>, wanted: &str) -> bool {
    if count(colors) == wanted {
        return false;
    }
    match wanted {
        "one" => colors.truncate(1),
        "two" => {
            colors.truncate(2);
            if colors.len() < 2 {
                let light = colors.iter().any(|color| color == "#FFFFFF");
                colors.push(if light { "#111111" } else { "#FFFFFF" }.into());
            }
        }
        _ => {
            while colors.len() < FEW {
                extend(colors);
            }
        }
    }
    true
}

pub fn toggle(name: &'static str, on: bool, flip: impl Fn(&mut Ink) + 'static) -> El {
    let k = &*kit();
    row()
        .key(format!("texture/{name}"))
        .h(28.)
        .gap(8.)
        .items_center()
        .child(
            text(t(name))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(
            Switch::new(on)
                .key(format!("texture-switch/{name}"))
                .label(t(name))
                .hide_label()
                .on_toggle(flip)
                .build(k),
        )
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> El {
    let shown = s.shown();
    let looks: Vec<_> = s
        .selection
        .iter()
        .filter_map(|id| shown.node(id))
        .map(|node| &node.appearance)
        .collect();
    let noises: Option<Vec<&Noise>> = looks
        .iter()
        .map(|look| look.noise.as_ref().filter(|noise| noise.visible))
        .collect();
    let edged = looks
        .iter()
        .all(|look| look.rough_edge.is_some_and(|edge| edge.visible));

    let noisy = noises.is_some();
    let mut body = vec![toggle("Noise", noisy, move |s| {
        act(s, "Change noise", |s, ids| {
            edit_noise(s, ids, |noise| {
                noise.get_or_insert_default().visible = !noisy;
                true
            })
        });
    })];
    if let Some(noises) = noises {
        body.extend(noise_settings(s, layer, &noises));
    }
    body.push(toggle("Rough edge", edged, move |s| {
        act(s, "Change rough edge", |s, ids| {
            edit_edge(s, ids, |edge| {
                edge.get_or_insert_default().visible = !edged;
                true
            })
        });
    }));
    if edged {
        let knob = |knob, label, help| build(s, Field::Texture(knob), label, help);
        body.push(word_pair(
            knob(Knob::Depth, "Depth", "How far in the deepest notches reach"),
            knob(Knob::Notch, "Size", "Distance between notches"),
        ));
        body.push(knob(
            Knob::EdgeSeed,
            "Seed",
            "Another number gives another edge",
        ));
    }
    folded_section("texture", "Texture", body)
}

fn noise_settings(s: &Ink, layer: &mut Vec<El>, noises: &[&Noise]) -> Vec<El> {
    let Some(first) = noises.first() else {
        return vec![];
    };
    let same = |other: &&Noise| count(&other.colors) == count(&first.colors);
    let current = noises.iter().all(same).then(|| count(&first.colors));
    let mut body = vec![select(
        s,
        layer,
        "noise-colours",
        "Colours",
        &COUNTS,
        current,
        |s, wanted, _| {
            let wanted = wanted.to_owned();
            change_colors(s, move |colors| recount(colors, &wanted));
        },
    )];
    let length = first.colors.len();
    if noises.iter().all(|noise| noise.colors.len() == length) {
        for index in 0..length {
            let color = picker::plain_color(s, layer, Field::Texture(Knob::Color(index)));
            if length <= 3 {
                body.push(color);
                continue;
            }
            let remove = mini(
                format!("noise-colour-remove/{index}"),
                &icons::MINUS,
                "Remove colour",
                move |s, _| {
                    change_colors(s, |colors| {
                        let found = index < colors.len() && colors.len() > 1;
                        if found {
                            colors.remove(index);
                        }
                        found
                    });
                },
            );
            body.push(
                row()
                    .gap(4.)
                    .items_center()
                    .child(color.grow(1.).min_w(0.))
                    .child(remove),
            );
        }
        if (3..MAX_NOISE_COLORS).contains(&length) {
            body.push(button("noise-colour-add", "Add colour", |s, _| {
                change_colors(s, |colors| {
                    let room = colors.len() < MAX_NOISE_COLORS;
                    if room {
                        extend(colors);
                    }
                    room
                });
            }));
        }
    }
    let knob = |knob, label, help| build(s, Field::Texture(knob), label, help);
    body.push(word_pair(
        knob(Knob::Grain, "Size", "Side of a grain"),
        knob(Knob::Density, "Density %", "Share of the layer with grains"),
    ));
    body.push(word_pair(
        knob(Knob::Opacity, "Opacity %", "Noise opacity"),
        knob(Knob::Seed, "Seed", "Another number gives another pattern"),
    ));
    body
}
