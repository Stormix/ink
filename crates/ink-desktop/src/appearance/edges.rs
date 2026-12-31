//! The Glow and edges section: light around and inside a layer, a bevel and one soft side. The
//! reference is `design/Glow bevel and soft edge.ink`.

use crate::wet::Pours;
use ink_model::{Appearance, Blend, Command, Node, SoftSide};
use rune::{El, col, row, text};
use rune_kit::{Menu, MenuItem, Placement};
use serde_json::{Value, json};

use super::{
    act,
    field::{Field, build, linked},
    light::{self, Follower},
    paints::{BLENDS, blend, eye},
    picker,
};
use crate::{
    icons,
    overlay::number,
    settings::t,
    state::{Ink, Open, patch},
    theme::{ink, kit, menu_kit},
    widgets::{CONTROL, control_inset, is_tight, mini, section, select, word_pair},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    OuterGlow,
    InnerGlow,
    Bevel,
    SoftEdge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeDial {
    Color,
    Shade,
    Opacity,
    Blur,
    Spread,
    Depth,
    Light,
    Angle,
}

const MENU: &str = "add-edge";
const SIDES: [(&str, &str); 4] = [
    ("top", "Top"),
    ("right", "Right"),
    ("bottom", "Bottom"),
    ("left", "Left"),
];

impl Edge {
    const ALL: [Self; 4] = [
        Self::OuterGlow,
        Self::InnerGlow,
        Self::Bevel,
        Self::SoftEdge,
    ];

    /// Its key in `appearance`.
    fn key(self) -> &'static str {
        match self {
            Self::OuterGlow => "outer_glow",
            Self::InnerGlow => "inner_glow",
            Self::Bevel => "bevel",
            Self::SoftEdge => "soft_edge",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::OuterGlow => "Outer glow",
            Self::InnerGlow => "Inner glow",
            Self::Bevel => "Bevel",
            Self::SoftEdge => "Soft edge",
        }
    }

    pub fn action(self) -> &'static str {
        match self {
            Self::OuterGlow => "Change outer glow",
            Self::InnerGlow => "Change inner glow",
            Self::Bevel => "Change bevel",
            Self::SoftEdge => "Change soft edge",
        }
    }

    fn is_in(self, look: &Appearance) -> bool {
        match self {
            Self::OuterGlow => look.outer_glow.is_some(),
            Self::InnerGlow => look.inner_glow.is_some(),
            Self::Bevel => look.bevel.is_some(),
            Self::SoftEdge => look.soft_edge.is_some(),
        }
    }

    fn is_visible(self, look: &Appearance) -> bool {
        match self {
            Self::OuterGlow => look.outer_glow.as_ref().is_some_and(|glow| glow.visible),
            Self::InnerGlow => look.inner_glow.as_ref().is_some_and(|glow| glow.visible),
            Self::Bevel => look.bevel.as_ref().is_some_and(|bevel| bevel.visible),
            Self::SoftEdge => look.soft_edge.is_some_and(|edge| edge.visible),
        }
    }

    fn show(self, look: &mut Appearance, visible: bool) {
        match self {
            Self::OuterGlow => look.outer_glow.iter_mut().for_each(|e| e.visible = visible),
            Self::InnerGlow => look.inner_glow.iter_mut().for_each(|e| e.visible = visible),
            Self::Bevel => look.bevel.iter_mut().for_each(|e| e.visible = visible),
            Self::SoftEdge => look.soft_edge.iter_mut().for_each(|e| e.visible = visible),
        }
    }

    fn add(self, look: &mut Appearance) {
        match self {
            Self::OuterGlow => _ = look.outer_glow.get_or_insert_default(),
            Self::InnerGlow => _ = look.inner_glow.get_or_insert_default(),
            Self::Bevel => _ = look.bevel.get_or_insert_default(),
            Self::SoftEdge => _ = look.soft_edge.get_or_insert_default(),
        }
    }

    fn remove(self, look: &mut Appearance) {
        match self {
            Self::OuterGlow => look.outer_glow = None,
            Self::InnerGlow => look.inner_glow = None,
            Self::Bevel => look.bevel = None,
            Self::SoftEdge => look.soft_edge = None,
        }
    }

    fn value(self, look: &Appearance) -> Value {
        match self {
            Self::OuterGlow => json!(look.outer_glow),
            Self::InnerGlow => json!(look.inner_glow),
            Self::Bevel => json!(look.bevel),
            Self::SoftEdge => json!(look.soft_edge),
        }
    }
}

impl EdgeDial {
    pub fn is_color(self) -> bool {
        matches!(self, Self::Color | Self::Shade)
    }

    fn part(self, edge: Edge) -> &'static str {
        match self {
            Self::Color if edge == Edge::Bevel => "highlight",
            Self::Color => "color",
            Self::Shade => "shade",
            Self::Opacity => "opacity",
            Self::Blur => "blur",
            Self::Spread => "spread",
            Self::Depth => "depth",
            Self::Light => "light",
            Self::Angle => "angle",
        }
    }
}

// Fields

pub fn path(node: &Node, edge: Edge, knob: EdgeDial) -> Option<String> {
    let found = edge.is_in(&node.appearance);
    found.then(|| format!("appearance.{}.{}", edge.key(), knob.part(edge)))
}

pub fn read(look: &Appearance, edge: Edge, knob: EdgeDial) -> Option<String> {
    let value = match edge {
        Edge::OuterGlow | Edge::InnerGlow => {
            let glow = match edge {
                Edge::OuterGlow => &look.outer_glow,
                _ => &look.inner_glow,
            };
            let glow = glow.as_ref()?;
            match knob {
                EdgeDial::Color => return Some(glow.color.clone()),
                EdgeDial::Opacity => glow.opacity * 100.,
                EdgeDial::Blur => glow.blur,
                EdgeDial::Spread => glow.spread,
                _ => return None,
            }
        }
        Edge::Bevel => {
            let bevel = look.bevel.as_ref()?;
            match knob {
                EdgeDial::Color => return Some(bevel.highlight.clone()),
                EdgeDial::Shade => return Some(bevel.shade.clone()),
                EdgeDial::Depth => bevel.depth,
                EdgeDial::Light => bevel.light * 100.,
                EdgeDial::Angle => bevel.angle,
                _ => return None,
            }
        }
        Edge::SoftEdge if knob == EdgeDial::Depth => look.soft_edge?.depth,
        Edge::SoftEdge => return None,
    };
    Some(number(value))
}

/// Edits an effect on the layers that have it.
fn edit(s: &Ink, ids: &[String], edge: Edge, edit: impl Fn(&mut Appearance)) -> Vec<Command> {
    let one = |id: &String| {
        let look = &s.committed().node(id)?.appearance;
        edge.is_in(look).then(|| store(s, id, look, edge, &edit))
    };
    ids.iter().filter_map(one).flatten().collect()
}

fn store(
    s: &Ink,
    id: &str,
    look: &Appearance,
    edge: Edge,
    edit: impl Fn(&mut Appearance),
) -> Vec<Command> {
    let mut look = look.clone();
    edit(&mut look);
    let look = json!({ (edge.key()): edge.value(&look) });
    s.set(id, patch([("appearance", look)]))
}

pub fn write_color(
    s: &Ink,
    ids: &[String],
    edge: Edge,
    knob: EdgeDial,
    color: &str,
) -> Vec<Command> {
    edit(s, ids, edge, |look| match (edge, knob) {
        (Edge::OuterGlow, _) => {
            look.outer_glow
                .iter_mut()
                .for_each(|glow| glow.color = color.into());
        }
        (Edge::InnerGlow, _) => {
            look.inner_glow
                .iter_mut()
                .for_each(|glow| glow.color = color.into());
        }
        (Edge::Bevel, EdgeDial::Shade) => {
            look.bevel
                .iter_mut()
                .for_each(|bevel| bevel.shade = color.into());
        }
        (Edge::Bevel, _) => {
            look.bevel
                .iter_mut()
                .for_each(|bevel| bevel.highlight = color.into());
        }
        (Edge::SoftEdge, _) => {}
    })
}

pub fn write(s: &Ink, ids: &[String], edge: Edge, knob: EdgeDial, value: f32) -> Vec<Command> {
    let (positive, share) = (value.max(0.), (value / 100.).clamp(0., 1.));
    edit(s, ids, edge, |look| {
        let glow = match edge {
            Edge::OuterGlow => look.outer_glow.as_mut(),
            Edge::InnerGlow => look.inner_glow.as_mut(),
            _ => None,
        };
        if let Some(glow) = glow {
            match knob {
                EdgeDial::Opacity => glow.opacity = share,
                EdgeDial::Blur => glow.blur = positive,
                EdgeDial::Spread => glow.spread = value,
                _ => {}
            }
        }
        if let Some(bevel) = look.bevel.as_mut().filter(|_| edge == Edge::Bevel) {
            match knob {
                EdgeDial::Depth => bevel.depth = positive,
                EdgeDial::Light => bevel.light = share,
                EdgeDial::Angle => bevel.angle = value.rem_euclid(360.),
                _ => {}
            }
        }
        if let Some(soft) = look.soft_edge.as_mut().filter(|_| edge == Edge::SoftEdge) {
            soft.depth = positive;
        }
    })
}

// Section

fn change(s: &mut Ink, edge: Edge, change: impl Fn(&mut Appearance)) {
    act(s, edge.action(), |s, ids| edit(s, ids, edge, change));
}

fn looks(s: &Ink) -> impl Iterator<Item = &Appearance> {
    let shown = s.shown();
    let nodes = s.selection.iter().filter_map(move |id| shown.node(id));
    nodes.map(|node| &node.appearance)
}

/// What the layers that have an effect share, or nothing when they differ.
fn shared<T: PartialEq>(s: &Ink, read: impl Fn(&Appearance) -> Option<T>) -> Option<T> {
    let mut values = looks(s).filter_map(read);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> El {
    // A bevel follows an outline, which groups and instances don't have.
    let shown = s.shown();
    let outlined = s
        .selection
        .iter()
        .filter_map(|id| shown.node(id))
        .all(|node| {
            !matches!(
                node.kind,
                ink_model::Kind::Group | ink_model::Kind::Instance
            ) || node.is_boolean()
        });
    let missing: Vec<_> = Edge::ALL
        .into_iter()
        .filter(|edge| *edge != Edge::Bevel || outlined)
        .filter(|edge| !looks(s).all(|look| edge.is_in(look)))
        .collect();
    let add = (!missing.is_empty()).then(|| add_menu(s, layer, &missing));
    let mut body = vec![];
    for edge in Edge::ALL {
        if !looks(s).any(|look| edge.is_in(look)) {
            continue;
        }
        body.push(line(s, edge));
        if s.ext.appearance.edge == Some(edge) {
            body.push(settings(s, layer, edge));
        }
    }
    section("Glow and edges", add.into_iter().collect(), body)
}

fn add_menu(s: &Ink, layer: &mut Vec<El>, missing: &[Edge]) -> El {
    let open = s.open == Some(Open::Select(MENU));
    let label = "Add glow or edge";
    let mut menu = Menu::new(MENU)
        .label(t(label))
        .open(open)
        .placement(Placement::BottomEnd)
        .min_width(128.)
        .trigger(mini(
            format!("{MENU}/button"),
            &icons::PLUS,
            label,
            |_, _| {},
        ))
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(MENU)))
        .on_close(|s: &mut Ink| s.open = None);
    for &edge in missing {
        menu = menu.item(
            MenuItem::new(t(edge.label())).on_select_tx(move |s: &mut Ink, _| {
                s.open = None;
                insert(s, edge);
            }),
        );
    }
    menu.pour(&menu_kit(), layer)
}

fn insert(s: &mut Ink, edge: Edge) {
    act(s, "Add glow or edge", |s, ids| {
        let one = |id: &String| {
            let look = &s.committed().node(id)?.appearance;
            (!edge.is_in(look)).then(|| store(s, id, look, edge, |look| edge.add(look)))
        };
        ids.iter().filter_map(one).flatten().collect()
    });
    s.ext.appearance.edge = Some(edge);
}

fn line(s: &Ink, edge: Edge) -> El {
    let k = &*kit();
    let key = edge.key();
    let open = s.ext.appearance.edge == Some(edge);
    let toggle = move |s: &mut Ink| {
        s.finish_drafts();
        s.ext.appearance.edge = (!open).then_some(edge);
    };
    let visible = looks(s).any(|look| edge.is_visible(look));
    row()
        .key(format!("edge/{key}"))
        .gap(4.)
        .items_center()
        .child(
            k.interactive(
                row()
                    .key(format!("edge-name/{key}"))
                    .h(CONTROL)
                    .px(control_inset())
                    .grow(1.)
                    .min_w(0.)
                    .items_center()
                    .radius(k.radius.sm)
                    .fill(ink().field)
                    .role("button"),
            )
            .on_press(toggle)
            .child(
                text(t(edge.label()))
                    .font(if is_tight() { k.ty.small } else { k.ty.ui })
                    .color(k.c.text_base)
                    .truncate(),
            ),
        )
        .child(eye(format!("edge-eye/{key}"), visible, move |s| {
            change(s, edge, |look| edge.show(look, !visible));
        }))
        .child(mini(
            format!("edge-fold/{key}"),
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            if open { "Fold" } else { "Show settings" },
            move |s, _| toggle(s),
        ))
        .child(mini(
            format!("edge-remove/{key}"),
            &icons::MINUS,
            "Remove",
            move |s, _| {
                if s.ext.appearance.edge == Some(edge) {
                    s.ext.appearance.edge = None;
                }
                change(s, edge, |look| edge.remove(look));
            },
        ))
}

fn settings(s: &Ink, layer: &mut Vec<El>, edge: Edge) -> El {
    let k = &*kit();
    let knob = |layer: &mut Vec<El>, knob, label, help| {
        linked(s, layer, Field::Edge(edge, knob), label, help)
    };
    let body = match edge {
        Edge::OuterGlow | Edge::InnerGlow => {
            let color = picker::color(s, layer, Field::Edge(edge, EdgeDial::Color));
            let opacity = build(
                s,
                Field::Edge(edge, EdgeDial::Opacity),
                "%",
                "Glow strength",
            );
            vec![
                blend_picker(s, layer, edge),
                if is_tight() {
                    col().gap(8.).child(color).child(opacity)
                } else {
                    row()
                        .gap(4.)
                        .child(color.grow(1.).min_w(0.))
                        .child(opacity.w(74.))
                },
                word_pair(
                    knob(layer, EdgeDial::Blur, "Blur", "Glow blur"),
                    knob(layer, EdgeDial::Spread, "Spread", "Glow spread"),
                ),
            ]
        }
        Edge::Bevel => {
            let sunken = shared(s, |look| Some(look.bevel.as_ref()?.sunken));
            let style = select(
                s,
                layer,
                "bevel-style",
                "",
                &[("raised", "Raised"), ("sunken", "Sunken")],
                sunken.map(|sunken| if sunken { "sunken" } else { "raised" }),
                |s, style, _| {
                    let sunken = style == "sunken";
                    change(s, Edge::Bevel, |look| {
                        look.bevel.iter_mut().for_each(|e| e.sunken = sunken);
                    });
                },
            );
            let lit = picker::color(s, layer, Field::Edge(edge, EdgeDial::Color));
            let shade = picker::color(s, layer, Field::Edge(edge, EdgeDial::Shade));
            vec![
                style,
                word_pair(
                    lit.help(t("Colour of the side towards the light")),
                    shade.help(t("Colour of the side away from the light")),
                ),
                word_pair(
                    knob(layer, EdgeDial::Depth, "Width", "Width of the sloped edge"),
                    knob(layer, EdgeDial::Light, "Light %", "Strength of the bevel"),
                ),
                light::notice(s, Follower::Bevel)
                    .unwrap_or_else(|| knob(layer, EdgeDial::Angle, "∠", "Direction of the light")),
            ]
        }
        Edge::SoftEdge => {
            let side = shared(s, |look| Some(look.soft_edge?.side));
            let side = select(
                s,
                layer,
                "soft-side",
                "",
                &SIDES,
                side.map(|side| match side {
                    SoftSide::Top => "top",
                    SoftSide::Right => "right",
                    SoftSide::Bottom => "bottom",
                    SoftSide::Left => "left",
                }),
                |s, side, _| {
                    let side = match side {
                        "top" => SoftSide::Top,
                        "right" => SoftSide::Right,
                        "left" => SoftSide::Left,
                        _ => SoftSide::Bottom,
                    };
                    change(s, Edge::SoftEdge, |look| {
                        look.soft_edge.iter_mut().for_each(|e| e.side = side);
                    });
                },
            );
            let depth = knob(
                layer,
                EdgeDial::Depth,
                "Width",
                "How far in the layer fades",
            );
            vec![word_pair(side, depth)]
        }
    };
    col()
        .key(format!("edge-settings/{}", edge.key()))
        .gap(8.)
        .pl(10.)
        .pb(4.)
        .border_sides([0., 0., 0., 1.], k.c.border_base)
        .children(body)
}

fn blend_picker(s: &Ink, layer: &mut Vec<El>, edge: Edge) -> El {
    let glow = |look: &Appearance| match edge {
        Edge::OuterGlow => look.outer_glow.as_ref().map(|glow| glow.blend),
        _ => look.inner_glow.as_ref().map(|glow| glow.blend),
    };
    super::tiles::choose(
        s,
        layer,
        "glow-blend",
        "",
        &BLENDS,
        shared(s, glow).map(Blend::css),
        edge.action(),
        move |s, ids, name| {
            let blend = blend(name);
            edit(s, ids, edge, |look| {
                let glow = match edge {
                    Edge::OuterGlow => &mut look.outer_glow,
                    _ => &mut look.inner_glow,
                };
                glow.iter_mut().for_each(|glow| glow.blend = blend);
            })
        },
    )
}
