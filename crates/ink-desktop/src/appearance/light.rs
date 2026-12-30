//! The Screen light section: which effects of a layer follow the document's light, and the light
//! itself. The reference is `design/Screen light.ink`.

use ink_model::{Appearance, Command, EffectKind, FollowLight, LIGHT_HEIGHTS, Light, set_design};
use rune::{El, row, text};
use serde_json::json;

use super::{
    act,
    field::{Field, build},
    paints::note,
};
use crate::{
    icons,
    overlay::number,
    prototype::posing,
    settings::t,
    state::{Ink, patch},
    theme::kit,
    widgets::{CONTROL, mini, section, word_pair},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    Angle,
    Height,
    Strength,
}

/// A kind of effect that has a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follower {
    DropShadow,
    InnerShadow,
    Bevel,
    Glass,
}

impl Follower {
    const ALL: [Self; 4] = [
        Self::DropShadow,
        Self::InnerShadow,
        Self::Bevel,
        Self::Glass,
    ];

    pub fn of(kind: &EffectKind) -> Option<Self> {
        match kind {
            EffectKind::DropShadow(_) => Some(Self::DropShadow),
            EffectKind::InnerShadow(_) => Some(Self::InnerShadow),
            EffectKind::Glass(_) => Some(Self::Glass),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::DropShadow => "Drop shadows",
            Self::InnerShadow => "Inner shadows",
            Self::Bevel => "Bevel",
            Self::Glass => "Glass",
        }
    }

    fn is_on(self, follow: FollowLight) -> bool {
        match self {
            Self::DropShadow => follow.drop_shadow,
            Self::InnerShadow => follow.inner_shadow,
            Self::Bevel => follow.bevel,
            Self::Glass => follow.glass,
        }
    }

    fn set(self, follow: &mut FollowLight, on: bool) {
        match self {
            Self::DropShadow => follow.drop_shadow = on,
            Self::InnerShadow => follow.inner_shadow = on,
            Self::Bevel => follow.bevel = on,
            Self::Glass => follow.glass = on,
        }
    }
}

fn light(s: &Ink) -> Option<Light> {
    s.shown().document.design.light
}

fn follows(look: &Appearance) -> FollowLight {
    look.light.unwrap_or_default()
}

/// What the selected layers that have an effect say about it. Empty when none has it.
fn states(s: &Ink, follower: Follower) -> Vec<bool> {
    let shown = s.shown();
    let nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let with = nodes.filter(|node| match follower {
        Follower::Bevel => node.appearance.bevel.is_some(),
        _ => node
            .effect_list()
            .iter()
            .any(|effect| Follower::of(&effect.kind) == Some(follower)),
    });
    with.map(|node| follower.is_on(follows(&node.appearance)))
        .collect()
}

pub fn read(s: &Ink, knob: Knob) -> Option<String> {
    let light = light(s)?;
    Some(number(match knob {
        Knob::Angle => light.angle,
        Knob::Height => light.height,
        Knob::Strength => light.strength * 100.,
    }))
}

pub fn write(s: &Ink, knob: Knob, value: f32) -> Vec<Command> {
    if s.committed().document.design.light.is_none() {
        return vec![];
    }
    let [lowest, highest] = LIGHT_HEIGHTS;
    let change = match knob {
        Knob::Angle => json!({ "angle": value.rem_euclid(360.) }),
        Knob::Height => json!({ "height": value.clamp(lowest, highest) }),
        Knob::Strength => json!({ "strength": (value / 100.).clamp(0., 1.) }),
    };
    vec![set_design(json!({ "light": change }))]
}

fn toggle(s: &mut Ink, follower: Follower, on: bool) {
    let mut first = vec![];
    if on && s.committed().document.design.light.is_none() {
        first.push(set_design(json!({ "light": Light::default() })));
        // The light belongs to the whole design, and what follows it to the state on screen.
        if posing::current(s).is_some() {
            act(s, "Add screen light", |_, _| std::mem::take(&mut first));
        }
    }
    act(s, "Follow screen light", |s, ids| {
        let one = |id: &String| {
            let mut follow = follows(&s.committed().node(id)?.appearance);
            follower.set(&mut follow, on);
            let follow = (!follow.is_empty()).then_some(follow);
            let look = json!({ "light": follow });
            Some(s.set(id, patch([("appearance", look)])))
        };
        let layers = ids.iter().filter_map(one).flatten();
        first.into_iter().chain(layers).collect()
    });
}

fn line(follower: Follower, on: bool) -> El {
    let k = &*kit();
    let label = follower.label();
    row()
        .key(format!("light-row/{label}"))
        .h(CONTROL)
        .gap(8.)
        .items_center()
        .child(
            text(t(label))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(
            crate::widgets::switch(on, t(label))
                .on_toggle(move |s: &mut Ink| toggle(s, follower, !on))
                .build()
                .key(format!("light/{label}")),
        )
}

/// The rows of the light itself, which are the same whatever is selected.
fn dials(s: &Ink) -> Vec<El> {
    let dial = |knob, label, help| build(s, Field::Light(knob), label, help);
    vec![
        word_pair(
            dial(Knob::Angle, "Angle", "Where the screen light comes from"),
            dial(
                Knob::Height,
                "Height",
                "How high the light is. A low light makes long shadows",
            ),
        ),
        super::strength::screen_light(s),
        note(t("Shared by the whole design.")),
    ]
}

fn remove() -> El {
    mini(
        "light-remove".into(),
        &icons::MINUS,
        "Remove screen light",
        |s, _| {
            act(s, "Remove screen light", |_, _| {
                vec![set_design(json!({ "light": null }))]
            });
        },
    )
}

/// For the selected layers. `None` when nothing on them has a direction.
pub fn build_section(s: &Ink) -> Option<El> {
    let rows: Vec<(Follower, bool)> = Follower::ALL
        .into_iter()
        .filter_map(|follower| {
            let states = states(s, follower);
            (!states.is_empty()).then(|| (follower, states.iter().all(|on| *on)))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    let mut body: Vec<El> = rows
        .iter()
        .map(|(follower, on)| line(*follower, *on))
        .collect();
    let is_lit = light(s).is_some();
    if is_lit {
        body.extend(dials(s));
    }
    Some(section(
        "Screen light",
        is_lit.then(remove).into_iter().collect(),
        body,
    ))
}

/// The light belongs to the design, even on an empty page.
pub fn page_section(s: &Ink) -> El {
    if light(s).is_some() {
        return section("Screen light", vec![remove()], dials(s));
    }
    let add = mini("light-add".into(), &icons::PLUS, "Add screen light", |s, _| {
        act(s, "Add screen light", |_, _| {
            vec![set_design(json!({ "light": Light::default() }))]
        });
    });
    section("Screen light", vec![add], vec![])
}

/// Says that the light sets an effect's direction, when it does for every selected layer.
pub fn notice(s: &Ink, follower: Follower) -> Option<El> {
    light(s)?;
    let states = states(s, follower);
    let follows = !states.is_empty() && states.iter().all(|on| *on);
    follows.then(|| note(t("Follows the screen light.")))
}
