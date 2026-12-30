//! Fills and strokes made of copies of another layer. The reference is `design/Pattern fills.ink`.

use ink_model::{Command, PATTERN_SCALES, Pattern, Source, Tiling};
use rune::{Drag, El, Phase, PointerButton, Tx, icon, row, text};

use super::{
    act, action,
    field::{Field, build},
    glyphs,
    paints::note,
    stack::{Spot, edit_paint, paint},
};
use crate::{
    canvas, icons,
    overlay::number,
    settings::t,
    state::{Ink, Shown},
    theme::{ink, kit},
    widgets::{CONTROL, control_inset, select, word_pair},
};

const TILINGS: [(&str, &str); 3] = [("grid", "Grid"), ("brick", "Brick"), ("hexagon", "Hexagon")];

pub const CLICK: &str = "Click it on the canvas or in Layers. Press Escape to stop.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    GapX,
    GapY,
    MoveX,
    MoveY,
    Size,
}

/// What the next layer someone clicks is for.
struct Pick {
    spot: Spot,
    ids: Vec<String>,
    /// The material of a model that the layer covers. Without one the paint repeats it.
    material: Option<String>,
}

#[derive(Default)]
pub struct State {
    pick: Option<Pick>,
    /// The press that picked it lasts until the button is up.
    pressed: bool,
}

fn tiling_name(tiling: Tiling) -> &'static str {
    match tiling {
        Tiling::Grid => "grid",
        Tiling::Brick => "brick",
        Tiling::Hexagon => "hexagon",
    }
}

fn tiling_of(name: &str) -> Tiling {
    let mut all = Tiling::ALL.into_iter();
    all.find(|tiling| tiling_name(*tiling) == name)
        .unwrap_or_default()
}

fn picking(s: &Ink) -> Option<&Pick> {
    let pick = s.ext.appearance.pattern.pick.as_ref()?;
    (pick.ids == s.selection).then_some(pick)
}

/// Whether a layer is being chosen for the pattern of a paint.
pub fn is_picking(s: &Ink, spot: Spot) -> bool {
    picking(s).is_some_and(|pick| pick.spot == spot && pick.material.is_none())
}

/// The material of a model that a layer is being chosen for.
pub fn covering(s: &Ink, spot: Spot) -> Option<&str> {
    let pick = picking(s).filter(|pick| pick.spot == spot)?;
    pick.material.as_deref()
}

pub fn choose(s: &mut Ink, spot: Spot, material: Option<String>) {
    s.finish_drafts();
    s.open = None;
    s.ext.appearance.tool = None;
    s.ext.appearance.pattern.pick = Some(Pick {
        spot,
        ids: s.selection.clone(),
        material,
    });
}

/// False when no layer was being chosen.
pub fn stop(s: &mut Ink) -> bool {
    let active = picking(s).is_some();
    s.ext.appearance.pattern.pick = None;
    active
}

/// Gives a layer to the paint that is waiting for one. False when none is.
pub fn pick(s: &mut Ink, id: &str) -> bool {
    let Some(Pick { spot, material, .. }) = picking(s) else {
        return false;
    };
    let (spot, material) = (*spot, material.clone());
    if s.selection
        .iter()
        .any(|own| s.full().pattern_loops(own, id))
    {
        s.fail(
            t(if material.is_some() {
                "This layer can’t go on the model"
            } else {
                "This layer can’t be repeated here"
            }),
            t("It is or contains the layer you are filling. Choose another one."),
        );
        return true;
    }
    s.ext.appearance.pattern.pick = None;
    act(s, action(spot.stack), |s, ids| {
        edit_paint(s, ids, spot, |paint, _| {
            match (&material, &mut paint.source, &mut paint.pattern) {
                (Some(material), Source::Model { model }, _) => model.cover(material, id),
                (Some(_), ..) => return false,
                (None, _, Some(pattern)) => pattern.layer = id.into(),
                (None, _, None) => paint.pattern = Some(Pattern::of(id)),
            }
            true
        })
    });
    true
}

/// Handles a press on the canvas while a layer is being chosen.
pub fn pointer(s: &mut Ink, d: &Drag, tx: &mut Tx) -> bool {
    if d.phase != Phase::Down {
        let ours = s.ext.appearance.pattern.pressed;
        if d.phase == Phase::Up {
            s.ext.appearance.pattern.pressed = false;
        }
        return ours;
    }
    s.ext.appearance.pattern.pressed = false;
    if tx.button() != PointerButton::Primary || picking(s).is_none() {
        return false;
    }
    s.ext.appearance.pattern.pressed = true;
    if let Some(hit) = canvas::under(s, [d.x, d.y]) {
        let hit = if tx.mods().cmd {
            hit
        } else {
            canvas::target(s, &hit)
        };
        pick(s, &hit);
    }
    true
}

pub fn read(shown: &Shown, id: &str, spot: Spot, knob: Knob) -> Option<String> {
    let pattern = paint(shown, id, spot)?.pattern?;
    Some(number(match knob {
        Knob::GapX => pattern.spacing.x,
        Knob::GapY => pattern.spacing.y,
        Knob::MoveX => pattern.offset.x,
        Knob::MoveY => pattern.offset.y,
        Knob::Size => pattern.scale * 100.,
    }))
}

pub fn write(s: &Ink, ids: &[String], spot: Spot, knob: Knob, value: f32) -> Vec<Command> {
    edit_pattern(s, ids, spot, |pattern| match knob {
        Knob::GapX => pattern.spacing.x = value,
        Knob::GapY => pattern.spacing.y = value,
        Knob::MoveX => pattern.offset.x = value,
        Knob::MoveY => pattern.offset.y = value,
        Knob::Size => {
            pattern.scale = (value / 100.).clamp(*PATTERN_SCALES.start(), *PATTERN_SCALES.end());
        }
    })
}

fn edit_pattern(s: &Ink, ids: &[String], spot: Spot, edit: impl Fn(&mut Pattern)) -> Vec<Command> {
    edit_paint(s, ids, spot, |paint, _| {
        paint.pattern.as_mut().map(&edit).is_some()
    })
}

/// The name of the layer a paint shows. `None` when it is gone.
pub fn name(s: &Ink, id: &str) -> Option<String> {
    let nodes = &s.full().nodes;
    if !nodes.contains_key(id.split('/').next()?) {
        return None;
    }
    let last = id.rsplit('/').next()?;
    let node = s.shown().node(id).or_else(|| nodes.get(last));
    Some(node.map_or_else(|| last.to_owned(), |node| node.name.clone()))
}

/// Which layer a paint shows, and a way to choose another one.
pub fn source(
    key: String,
    label: &str,
    picking: bool,
    name: Option<&str>,
    help: &'static str,
    choose: impl Fn(&mut Ink) + 'static,
) -> El {
    let k = &*kit();
    let (shown, color) = match name {
        _ if picking => (t("Click a layer"), k.c.text_muted),
        Some(name) => (name, k.c.text_base),
        None => (t("Missing layer"), k.c.text_muted),
    };
    let (glyph, help) = if picking {
        (&icons::CLOSE, "Stop choosing a layer")
    } else {
        (&glyphs::AIM, help)
    };
    let field = k
        .interactive(
            row()
                .key(key)
                .w_full()
                .h(CONTROL)
                .pl(control_inset())
                .pr(8.)
                .gap(6.)
                .items_center()
                .radius(k.radius.sm)
                .fill(ink().field)
                .role("button")
                .label(t(help))
                .help(t(help)),
        )
        .on_press(move |s: &mut Ink| {
            if picking {
                stop(s);
            } else {
                choose(s);
            }
        })
        .child(
            text(label.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .min_w(0.)
                .help_when_truncated(label),
        )
        .child(
            text(shown.to_owned())
                .font(k.ty.ui)
                .color(color)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(icon(glyph, 16.).color(k.c.icon_muted));
    if picking {
        field.border(1., k.c.border_focus)
    } else {
        field
    }
}

pub fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, pattern: Option<&Pattern>) -> Vec<El> {
    let picking = is_picking(s, spot);
    let name = pattern.and_then(|pattern| name(s, &pattern.layer));
    let mut out = vec![source(
        "pattern-layer".into(),
        t("Layer"),
        picking,
        name.as_deref(),
        "Choose the layer to repeat",
        move |s| choose(s, spot, None),
    )];
    let loops = |pattern: &Pattern| {
        let mut ids = s.selection.iter();
        ids.any(|id| s.full().pattern_loops(id, &pattern.layer))
    };
    let message = if picking {
        Some(CLICK)
    } else if name.is_none() {
        Some("This layer was deleted. The fill from before shows instead.")
    } else if pattern.is_some_and(loops) {
        Some("This layer would repeat itself. The fill from before shows instead.")
    } else {
        None
    };
    out.extend(message.map(|message| note(t(message))));
    let Some(pattern) = pattern else {
        return out;
    };
    let tiling = select(
        s,
        layer,
        "pattern-tiling",
        "Tiling",
        &TILINGS,
        Some(tiling_name(pattern.tiling)),
        move |s, name, _| {
            let tiling = tiling_of(name);
            act(s, action(spot.stack), |s, ids| {
                edit_pattern(s, ids, spot, |pattern| pattern.tiling = tiling)
            });
        },
    );
    let knob = |knob, label, help| build(s, Field::Pattern(spot, knob), label, help);
    out.push(word_pair(
        tiling,
        knob(Knob::Size, "Size %", "Size of a copy, in percent"),
    ));
    out.push(word_pair(
        knob(Knob::GapX, "Gap X", "Space between copies across"),
        knob(Knob::GapY, "Gap Y", "Space between copies down"),
    ));
    out.push(word_pair(
        knob(Knob::MoveX, "Offset X", "Moves all copies to the right"),
        knob(Knob::MoveY, "Offset Y", "Moves all copies down"),
    ));
    out
}
