//! The Adjustments section: colour, a fade and a dissolve of the finished layer.

use ink_model::{Adjust, Command, Dissolve, Fade, Node};
use rune::{El, col, row, text};
use rune_kit::headless::Slider;
use serde_json::{Value, json};

use super::{act, send};
use crate::{
    inspector,
    overlay::number,
    settings::t,
    state::{Ink, patch},
    theme::kit,
    widgets::{CONTROL, folded_section, is_tight},
};

/// Every setting of a layer, at rest where it has none.
#[derive(Clone, Copy, Default)]
struct Look {
    adjust: Adjust,
    fade: Fade,
    dissolve: Dissolve,
}

impl Look {
    fn of(node: &Node) -> Self {
        let own = &node.appearance;
        Self {
            adjust: own.adjust.unwrap_or_default(),
            fade: own.fade.unwrap_or_default(),
            dissolve: own.dissolve.unwrap_or_default(),
        }
    }
}

struct Dial {
    label: &'static str,
    unit: &'static str,
    range: [f32; 2],
    read: fn(&Look) -> f32,
    write: fn(&mut Look, f32),
}

const COLOUR: [Dial; 6] = [
    Dial {
        label: "Exposure",
        unit: "",
        range: [-100., 100.],
        read: |look| look.adjust.exposure * 100.,
        write: |look, value| look.adjust.exposure = value / 100.,
    },
    Dial {
        label: "Contrast",
        unit: "",
        range: [-100., 100.],
        read: |look| look.adjust.contrast * 100.,
        write: |look, value| look.adjust.contrast = value / 100.,
    },
    Dial {
        label: "Highlights",
        unit: "",
        range: [-100., 100.],
        read: |look| look.adjust.highlights * 100.,
        write: |look, value| look.adjust.highlights = value / 100.,
    },
    Dial {
        label: "Shadows",
        unit: "",
        range: [-100., 100.],
        read: |look| look.adjust.shadows * 100.,
        write: |look, value| look.adjust.shadows = value / 100.,
    },
    Dial {
        label: "Warmth",
        unit: "",
        range: [-100., 100.],
        read: |look| look.adjust.warmth * 100.,
        write: |look, value| look.adjust.warmth = value / 100.,
    },
    Dial {
        label: "Saturation",
        unit: "",
        range: [-100., 100.],
        read: |look| look.adjust.saturation * 100.,
        write: |look, value| look.adjust.saturation = value / 100.,
    },
];

const FADE: [Dial; 4] = [
    Dial {
        label: "Angle",
        unit: "°",
        range: [0., 360.],
        read: |look| look.fade.angle.rem_euclid(360.),
        write: |look, value| look.fade.angle = value,
    },
    Dial {
        label: "Start",
        unit: "%",
        range: [0., 100.],
        read: |look| look.fade.start * 100.,
        write: |look, value| {
            look.fade.start = value / 100.;
            look.fade.end = look.fade.end.max(look.fade.start);
        },
    },
    Dial {
        label: "End",
        unit: "%",
        range: [0., 100.],
        read: |look| look.fade.end * 100.,
        write: |look, value| {
            look.fade.end = value / 100.;
            look.fade.start = look.fade.start.min(look.fade.end);
        },
    },
    Dial {
        label: "Strength",
        unit: "%",
        range: [0., 100.],
        read: |look| look.fade.opacity * 100.,
        write: |look, value| look.fade.opacity = value / 100.,
    },
];

const DISSOLVE: [Dial; 2] = [
    Dial {
        label: "Amount",
        unit: "%",
        range: [0., 100.],
        read: |look| look.dissolve.amount * 100.,
        write: |look, value| look.dissolve.amount = value / 100.,
    },
    Dial {
        label: "Grain",
        unit: "",
        range: [1., 32.],
        read: |look| look.dissolve.size,
        write: |look, value| look.dissolve.size = value,
    },
];

#[derive(Clone, Copy)]
enum Group {
    Colour,
    Fade,
    Dissolve,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Colour => "Colour",
            Self::Fade => "Fade",
            Self::Dissolve => "Dissolve",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Colour => "Adjust colour",
            Self::Fade => "Change fade",
            Self::Dissolve => "Change dissolve",
        }
    }

    fn dials(self) -> &'static [Dial] {
        match self {
            Self::Colour => &COLOUR,
            Self::Fade => &FADE,
            Self::Dissolve => &DISSOLVE,
        }
    }

    fn is_on(self, node: &Node) -> bool {
        let look = &node.appearance;
        match self {
            Self::Colour => look.adjust.is_some_and(|own| own.visible),
            Self::Fade => look.fade.is_some_and(|own| own.visible),
            Self::Dissolve => look.dissolve.is_some_and(|own| own.visible),
        }
    }

    /// The change to `appearance`. Settings that are off and untouched are removed.
    fn store(self, look: &Look) -> (&'static str, Value) {
        fn kept<T: PartialEq + serde::Serialize>(own: &T, idle: T) -> Value {
            if *own == idle {
                Value::Null
            } else {
                json!(own)
            }
        }
        match self {
            Self::Colour => {
                let idle = Adjust {
                    visible: false,
                    ..Adjust::default()
                };
                ("adjust", kept(&look.adjust, idle))
            }
            Self::Fade => {
                let idle = Fade {
                    visible: false,
                    ..Fade::default()
                };
                ("fade", kept(&look.fade, idle))
            }
            Self::Dissolve => {
                let idle = Dissolve {
                    visible: false,
                    ..Dissolve::default()
                };
                ("dissolve", kept(&look.dissolve, idle))
            }
        }
    }

    fn edit(self, s: &Ink, ids: &[String], change: impl Fn(&mut Look)) -> Vec<Command> {
        let one = |id: &String| {
            let mut look = Look::of(s.committed().node(id)?);
            change(&mut look);
            let (key, value) = self.store(&look);
            Some(s.set(id, patch([("appearance", json!({ key: value }))])))
        };
        ids.iter().filter_map(one).flatten().collect()
    }
}

pub fn build_section(s: &Ink) -> El {
    let mut body = vec![];
    for group in [Group::Colour, Group::Fade, Group::Dissolve] {
        body.extend(build(s, group));
    }
    folded_section("adjustments", "Adjustments", body)
}

fn name(label: &'static str) -> El {
    let k = &*kit();
    text(t(label))
        .font(k.ty.ui)
        .color(k.c.text_base)
        .truncate()
        .grow(1.)
        .min_w(0.)
}

fn build(s: &Ink, group: Group) -> Vec<El> {
    let k = &*kit();
    let nodes: Vec<&Node> = s
        .selection
        .iter()
        .filter_map(|id| s.shown().node(id))
        .collect();
    let on = !nodes.is_empty() && nodes.iter().all(|node| group.is_on(node));
    let title = group.title();
    let switch = crate::widgets::switch(on, t(title))
        .on_toggle(move |s: &mut Ink| {
            act(s, group.action(), |s, ids| {
                group.edit(s, ids, |look| match group {
                    Group::Colour => look.adjust.visible = !on,
                    Group::Fade => look.fade.visible = !on,
                    Group::Dissolve => look.dissolve.visible = !on,
                })
            });
        })
        .build()
        .key(format!("finish/{title}"));
    let line = row().h(CONTROL).gap(6.).items_center();
    let mut out = vec![line.child(name(title)).child(switch)];
    if on {
        let looks: Vec<Look> = nodes.into_iter().map(Look::of).collect();
        let dials = group.dials().iter().map(|dial| slider(group, dial, &looks));
        out.push(
            col()
                .key(format!("finish-settings/{title}"))
                .pl(10.)
                .pb(4.)
                .border_sides([0., 0., 0., 1.], k.c.border_base)
                .children(dials),
        );
    }
    out
}

fn slider(group: Group, dial: &'static Dial, looks: &[Look]) -> El {
    let k = &*kit();
    let value = (dial.read)(&looks[0]);
    let shown = format!("{}{}", number(value), dial.unit);
    let is_same = |look: &Look| format!("{}{}", number((dial.read)(look)), dial.unit) == shown;
    let shown = if looks.iter().all(is_same) {
        shown
    } else {
        t("Mixed").to_owned()
    };
    let [least, most] = dial.range;
    let slider = crate::widgets::slider(
        Slider::new(
            format!("finish/{}/{}", group.title(), dial.label),
            value.clamp(least, most),
        )
        .range(least..=most)
        .step(1.)
        .label(t(dial.label))
        .value_text(shown.clone())
        .on_change(move |s: &mut Ink, value, done| {
            let ids = inspector::grab(s).ids;
            let commands = group.edit(s, &ids, |look| (dial.write)(look, value));
            send(s, group.action(), commands, done);
        }),
    )
    .w(if is_tight() { 56. } else { 82. });
    row()
        .h(CONTROL)
        .gap(6.)
        .items_center()
        .child(name(dial.label))
        .child(slider)
        .child(
            text(shown)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .w(40.)
                .truncate(),
        )
}
