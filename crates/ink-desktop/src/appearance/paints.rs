//! The Fill and Stroke sections: a row per paint, with the settings of one unfolded under it.

use ink_model::{
    Blend, Cap, GradientShape, ImageFit, Join, Mesh, Paint, Point, Source, Stop, StrokeAlign,
    StrokeStyle,
};
use rune::{El, col, el, row, text};
use rune_kit::ControlSize;
use serde_json::json;

use super::{
    act, action,
    field::{self, Field, Part, build, first_paint, first_stack, linked, part_color, turn},
    glyphs, gradients,
    handles::{self, Mode},
    images, mesh, model, patterns, picker,
    rows::{self, Entry},
    shaders::{self, Target},
    stack::{Spot, Stack, edit_look, edit_paint, edit_stack},
    watch,
};
use crate::{
    design::tokens::{self, Subject},
    icons,
    overlay::number,
    settings::{self, t},
    state::Ink,
    theme::{ink, kit},
    widgets::{keyboard_button, mini, pair, section, select, word_pair},
};

pub const MAX_STOPS: usize = 32;

pub const BLENDS: [(&str, &str); Blend::ALL.len()] = [
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("darken", "Darken"),
    ("lighten", "Lighten"),
    ("color-dodge", "Colour dodge"),
    ("color-burn", "Colour burn"),
    ("linear-dodge", "Linear dodge"),
    ("linear-burn", "Linear burn"),
    ("hard-light", "Hard light"),
    ("soft-light", "Soft light"),
    ("difference", "Difference"),
    ("exclusion", "Exclusion"),
    ("hue", "Hue"),
    ("saturation", "Saturation"),
    ("color", "Colour"),
    ("luminosity", "Luminosity"),
];

pub fn blend(name: &str) -> Blend {
    Blend::ALL
        .into_iter()
        .find(|blend| blend.css() == name)
        .unwrap_or_default()
}

pub fn button(
    key: impl Into<String>,
    label: &str,
    press: impl Fn(&mut Ink, &mut rune::Tx) + 'static,
) -> El {
    crate::widgets::soft_button(t(label))
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key.into())
}

pub fn note(message: &str) -> El {
    let k = &*kit();
    text(message).font(k.ty.small).color(k.c.text_muted).wrap()
}

pub fn shader_note(shader: &ink_model::Shader) -> El {
    note(if ink_scene::can_preview_shader(shader) {
        t("Ink previews this shader on the canvas.")
    } else if shader.fallback.is_some() {
        t("Ink uses a still image for this shader.")
    } else {
        t("Ink kept this shader but can’t preview it.")
    })
}

fn kind(source: &Source) -> &'static str {
    if let Some(kind) = gradients::kind(source) {
        return kind;
    }
    match source {
        Source::Solid { .. } => "solid",
        Source::Gradient { shape, .. } => match shape {
            GradientShape::Linear => "linear",
            GradientShape::Radial => "radial",
            GradientShape::Angular => "angular",
        },
        Source::Mesh { .. } => "mesh",
        Source::Image { .. } => "image",
        Source::Shader { .. } => "shader",
        Source::Model { .. } => "model",
    }
}

/// `kind` of what a paint shows, or is about to.
fn paint_kind(paint: &Paint) -> &'static str {
    if paint.pattern.is_some() {
        "pattern"
    } else {
        kind(&paint.source)
    }
}

const KINDS: [(&str, &str); 11] = [
    ("solid", "Solid"),
    ("linear", "Linear"),
    ("radial", "Radial"),
    ("angular", "Angular"),
    ("diamond", "Diamond"),
    ("points", "Points"),
    ("mesh", "Mesh"),
    ("image", "Image"),
    ("pattern", "Pattern"),
    ("shader", "Shader"),
    ("model", "3D model"),
];

/// A color that stands for the whole paint.
fn main_color(source: &Source) -> String {
    let own = match source {
        Source::Solid { .. } => part_color(source, Part::Solid),
        Source::Gradient { .. } => part_color(source, Part::Stop(0)),
        Source::Mesh { .. } => part_color(source, Part::Vertex(0)),
        Source::Image { .. } | Source::Shader { .. } | Source::Model { .. } => None,
    };
    own.cloned().unwrap_or("#D4D4D8".into())
}

/// Keeps as much of the old paint as the new kind can show.
fn convert(old: &Source, kind: &str) -> Option<Source> {
    let base = main_color(old);
    let opaque = base.get(..7).unwrap_or("#D4D4D8").to_owned();
    let stops = || {
        old.stops().cloned().unwrap_or_else(|| {
            let stop = |offset, color: String| Stop { offset, color };
            vec![stop(0., base.clone()), stop(1., format!("{opaque}00"))]
        })
    };
    let at = |x, y| Point { x, y };
    let (shape, [from, to, side]) = match kind {
        "shader" => {
            return Some(Source::Shader {
                shader: shaders::starter(),
            });
        }
        "solid" => return Some(Source::Solid { color: base }),
        "mesh" => {
            let ends = old.stops().map(|stops| {
                let last = stops.last().map_or(base.clone(), |stop| stop.color.clone());
                (base.clone(), last)
            });
            let (first, last) = ends.unwrap_or((opaque.clone(), "#FFFFFF".into()));
            let mesh = Mesh::even(2, 2, |x, y| {
                if x + y < 1. {
                    first.clone()
                } else {
                    last.clone()
                }
            });
            return Some(Source::Mesh { mesh });
        }
        "linear" | "points" => (
            GradientShape::Linear,
            [at(0.5, 0.), at(0.5, 1.), at(0., 0.)],
        ),
        "radial" | "diamond" => (
            GradientShape::Radial,
            [at(0.5, 0.5), at(1., 0.5), at(0.5, 1.)],
        ),
        "angular" => (
            GradientShape::Angular,
            [at(0.5, 0.5), at(1., 0.5), at(0.5, 1.)],
        ),
        _ => return None,
    };
    let stops = stops();
    let style = gradients::restyled(old, kind, stops.len());
    Some(Source::Gradient {
        shape,
        from,
        to,
        side,
        stops,
        style,
    })
}

/// Moves a stop as far as its neighbours, so stops stay in order.
pub fn move_stop(stops: &mut [Stop], index: usize, offset: f32) -> bool {
    let low = index
        .checked_sub(1)
        .and_then(|before| stops.get(before))
        .map_or(0., |stop| stop.offset);
    let high = stops.get(index + 1).map_or(1., |stop| stop.offset);
    stops.get_mut(index).is_some_and(|stop| {
        stop.offset = offset.clamp(low, high);
        true
    })
}

/// Adds a stop in the color already there. Returns its place in the list.
pub fn add_stop(stops: &mut Vec<Stop>, offset: f32) -> usize {
    let index = stops.partition_point(|stop| stop.offset <= offset);
    let before = index.checked_sub(1).and_then(|i| stops.get(i));
    let color = match (before, stops.get(index)) {
        (Some(a), Some(b)) => {
            let span = b.offset - a.offset;
            let share = if span > 0. {
                (offset - a.offset) / span
            } else {
                0.
            };
            mix(&a.color, &b.color, share)
        }
        (Some(only), None) | (None, Some(only)) => only.color.clone(),
        (None, None) => "#D4D4D8".into(),
    };
    stops.insert(index, Stop { offset, color });
    index
}

fn mix(a: &str, b: &str, share: f32) -> String {
    let byte = |color: &str, at: usize| {
        let digits = color.get(1 + at * 2..3 + at * 2);
        digits.map_or(255., |digits| {
            f32::from(u8::from_str_radix(digits, 16).unwrap_or(255))
        })
    };
    let [r, g, b, alpha] = std::array::from_fn(|at| {
        let (from, to) = (byte(a, at), byte(b, at));
        (from + (to - from) * share).round() as u8
    });
    if alpha == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{alpha:02X}")
    }
}

pub fn widest_gap(stops: &[Stop]) -> f32 {
    let gap = stops
        .windows(2)
        .max_by(|a, b| (a[1].offset - a[0].offset).total_cmp(&(b[1].offset - b[0].offset)));
    gap.map_or(0.5, |pair| (pair[0].offset + pair[1].offset) / 2.)
}

/// Changes one paint of the selected layers at once.
fn change(s: &mut Ink, spot: Spot, edit: impl Fn(&mut Paint, [f32; 2]) -> bool) {
    act(s, action(spot.stack), |s, ids| {
        edit_paint(s, ids, spot, edit)
    });
}

pub fn change_source(s: &mut Ink, spot: Spot, edit: impl Fn(&mut Source, [f32; 2]) -> bool) {
    change(s, spot, |paint, size| {
        let changed = edit(&mut paint.source, size);
        if changed {
            paint.pattern = None;
        }
        changed
    });
}

/// Unfolds a paint. Gradients and meshes show their handles on the canvas along with it.
pub(super) fn unfold(s: &mut Ink, spot: Option<Spot>) {
    s.finish_drafts();
    s.ext.appearance.paint = spot;
    patterns::stop(s);
    let mode = spot
        .and_then(|spot| first_paint(s, spot))
        .filter(|paint| paint.pattern.is_none())
        .and_then(|paint| Mode::of(&paint.source))
        .filter(|mode| !matches!(mode, Mode::Crop | Mode::Model));
    match (spot, mode) {
        (Some(spot), Some(mode)) => handles::start(s, spot, mode),
        // Its settings can open while a model is being turned.
        _ if spot.is_some() && spot == model::turning(s) => {}
        _ => s.ext.appearance.tool = None,
    }
}

fn add(s: &mut Ink, stack: Stack) {
    let color = match stack {
        Stack::Fill => "#D4D4D8",
        Stack::Stroke => "#191918",
    };
    let label = match stack {
        Stack::Fill => "Add fill",
        Stack::Stroke => "Add stroke",
    };
    act(s, label, |s, ids| {
        edit_stack(s, ids, stack, |paints, _| {
            if paints.len() >= ink_model::MAX_PAINTS {
                return false;
            }
            paints.push(Paint {
                source: Source::Solid {
                    color: color.into(),
                },
                ..Paint::default()
            });
            true
        })
    });
}

fn remove(s: &mut Ink, spot: Spot) {
    unfold(s, None);
    act(s, action(spot.stack), |s, ids| {
        edit_stack(s, ids, spot.stack, |paints, _| {
            let found = spot.index < paints.len();
            if found {
                paints.remove(spot.index);
            }
            found
        })
    });
}

fn shift(s: &mut Ink, spot: Spot, forward: bool) {
    let other = if forward {
        Some(spot.index + 1)
    } else {
        spot.index.checked_sub(1)
    };
    let Some(other) = other else { return };
    act(s, action(spot.stack), |s, ids| {
        edit_stack(s, ids, spot.stack, |paints, _| {
            let found = spot.index.max(other) < paints.len();
            if found {
                paints.swap(spot.index, other);
            }
            found
        })
    });
    let moved = Spot {
        index: other,
        ..spot
    };
    if first_paint(s, moved).is_some() {
        unfold(s, Some(moved));
    }
}

fn copy(s: &mut Ink, spot: Spot) {
    act(s, action(spot.stack), |s, ids| {
        edit_stack(s, ids, spot.stack, |paints, _| {
            let copy = paints.get(spot.index).cloned();
            let room = paints.len() < ink_model::MAX_PAINTS;
            copy.filter(|_| room).is_some_and(|copy| {
                paints.insert(spot.index + 1, copy);
                true
            })
        })
    });
}

pub fn eye(key: String, visible: bool, press: impl Fn(&mut Ink) + 'static) -> El {
    let (glyph, label) = if visible {
        (&icons::EYE, "Hide")
    } else {
        (&icons::EYE_OFF, "Show")
    };
    mini(key, glyph, label, move |s, _| press(s))
}

/// Whether every selected layer has the same kinds of paint, so that editing one edits them all.
fn is_even(s: &Ink, stack: Stack) -> bool {
    let shown = s.shown();
    let mut all = s.selection.iter().map(|id| {
        shown.node(id).map(|node| {
            super::stack::paints(node, super::stack::size(shown, id), stack)
                .iter()
                .map(paint_kind)
                .collect::<Vec<_>>()
        })
    });
    let first = all.next();
    all.all(|kinds| Some(kinds) == first)
}

fn rows(s: &Ink, layer: &mut Vec<El>, stack: Stack) -> Vec<El> {
    let paints = first_stack(s, stack);
    if !is_even(s, stack) {
        let every = move |s: &mut Ink, _: &mut rune::Tx| {
            let paints = first_stack(s, stack);
            act(s, action(stack), |s, ids| {
                edit_stack(s, ids, stack, |own, _| {
                    own.clone_from(&paints);
                    true
                })
            });
        };
        return vec![
            note(t("These layers are painted differently.")).key(format!("uneven/{stack:?}")),
            button(format!("even/{stack:?}"), "Use the first layer’s", every),
        ];
    }
    // The front paint comes first, like layers in the tree.
    let count = paints.len();
    let mut out = vec![];
    for (index, paint) in paints.iter().enumerate().rev() {
        let spot = Spot { stack, index };
        out.push(line(s, layer, spot, paint, count > 1));
        if s.ext.appearance.paint == Some(spot) {
            out.push(settings(s, layer, spot, paint, count));
        }
    }
    out
}

/// Whether a color and its number need a line each.
pub fn is_narrow() -> bool {
    settings::inspector_width() < 304.
}

fn paint_label(s: &Ink, spot: Spot, paint: &Paint) -> String {
    if paint.pattern.is_some() || patterns::is_picking(s, spot) {
        return t("Pattern").into();
    }
    let label = match &paint.source {
        Source::Solid { .. } => {
            let field = Field::Color(spot, Part::Solid);
            let mut names = s.selection.iter().map(|id| {
                let node = s.shown().node(id)?;
                node.design.bindings.get(&field.path(node)?)
            });
            let name = names.next().flatten();
            if !names.all(|other| other == name) {
                return t("Mixed").into();
            }
            if let Some(name) = name {
                return tokens::short(name).into();
            }
            return field::shared(s, field).map_or_else(
                || t("Mixed").into(),
                |code| code.trim_start_matches('#').to_owned(),
            );
        }
        Source::Gradient { stops, .. } => {
            return settings::tn(stops.len(), "Blend, {0} color", "Blend, {0} colors");
        }
        Source::Image {
            asset,
            link: Some(_),
            ..
        } if watch::is_changed(s, asset) => "Linked image changed",
        Source::Image { link: Some(_), .. } => "Linked image",
        Source::Image { asset, .. }
            if s.shown()
                .document
                .assets
                .get(asset)
                .is_some_and(|a| ink_model::is_video_mime(&a.mime)) =>
        {
            "Video"
        }
        Source::Image { .. } => "Image",
        Source::Shader { .. } => "Shader",
        Source::Mesh { .. } => "Mesh",
        Source::Model { .. } => "3D model",
    };
    t(label).to_owned()
}

fn stroke_summary(s: &Ink) -> String {
    let mut styles = s.selection.iter().filter_map(|id| {
        let node = s.shown().node(id)?;
        Some((
            node.stroke_align(),
            node.stroke.as_ref()?.width,
            node.appearance.stroke.sides,
        ))
    });
    let Some((align, width, sides)) = styles.next() else {
        return String::new();
    };
    if !styles.all(|other| other == (align, width, sides)) {
        return t("Mixed").into();
    }
    let side = match align {
        StrokeAlign::Inside => "Inside",
        StrokeAlign::Center => "Center",
        StrokeAlign::Outside => "Outside",
    };
    let width = if sides.is_some() {
        t("Edges").into()
    } else {
        number(width)
    };
    format!("{} {width}", t(side))
}

fn line(s: &Ink, layer: &mut Vec<El>, spot: Spot, paint: &Paint, reorderable: bool) -> El {
    let k = &*kit();
    let open = s.ext.appearance.paint == Some(spot);
    let solid = paint_kind(paint) == "solid" && !patterns::is_picking(s, spot);
    let field = Field::Color(spot, Part::Solid);
    let bound = solid && tokens::is_bound(s, Subject::Look(field));
    let visible = paint.visible;
    let entry = Entry::Paint(spot);
    let other = || {
        s.selection
            .iter()
            .skip(1)
            .filter_map(|id| super::stack::paint(s.shown(), id, spot))
    };
    let same_visibility = other().all(|other| other.visible == visible);
    let same_source =
        other().all(|other| other.source == paint.source && other.pattern == paint.pattern);
    let label = if solid || same_source {
        paint_label(s, spot, paint)
    } else {
        t("Mixed").into()
    };
    let toggle = move |s: &mut Ink| unfold(s, (!open).then_some(spot));
    let swatch = if solid && !bound {
        picker::swatch(s, layer, field)
    } else {
        let icon = match &paint.source {
            _ if !same_source => el().size(18., 18.).fill(k.c.layer_03),
            _ if paint.pattern.is_some() => icons::icon(&icons::IMAGE, 16.).color(k.c.icon_muted),
            Source::Solid { color } => el()
                .size(18., 18.)
                .fill(rune::color::hex(color).unwrap_or(k.c.layer_03))
                .border(1., k.c.border_strong),
            Source::Gradient { stops, .. } => {
                let colors: Vec<_> = stops
                    .iter()
                    .filter_map(|stop| Some((stop.offset, rune::color::hex(&stop.color)?)))
                    .collect();
                el().size(18., 18.)
                    .linear_gradient(std::f32::consts::FRAC_PI_2, &colors[..])
            }
            _ => icons::icon(&icons::IMAGE, 16.).color(k.c.icon_muted),
        };
        keyboard_button(
            row()
                .key(format!("paint/{spot:?}"))
                .size(22., 28.)
                .center()
                .role("button")
                .label(t("Paint settings"))
                .expanded(open)
                .on_press(toggle)
                .child(icon),
        )
    };
    let summary = match spot.stack {
        Stack::Stroke => stroke_summary(s),
        Stack::Fill if bound => field::shared(s, field).map_or_else(
            || t("Mixed").into(),
            |code| code.trim_start_matches('#').to_owned(),
        ),
        Stack::Fill => String::new(),
    };
    let mut title = rows::title(
        entry,
        format!("fold/{spot:?}"),
        &label,
        open,
        visible,
        reorderable,
        toggle,
    );
    if bound {
        title = title.child(icons::icon(&glyphs::VARIABLE, 12.).color(k.c.icon_muted));
    }
    let eye = eye(
        format!("eye/{spot:?}"),
        visible && same_visibility,
        move |s| {
            change(s, spot, |paint, _| {
                paint.visible = !visible || !same_visibility;
                true
            });
        },
    );
    let remove = mini(
        format!("remove/{spot:?}"),
        &icons::MINUS,
        "Remove paint",
        move |s, _| remove(s, spot),
    );
    let percent = Field::Opacity(spot);
    let mixed = field::shared(s, percent).is_none();
    let strength = build(s, percent, "", "Paint strength in percent")
        .fill(rune::Color::TRANSPARENT)
        .h(28.)
        .w(if mixed { 56. } else { 51. })
        .children((!mixed).then(|| text("%").font(k.ty.mono).color(k.c.text_base)));
    rows::line(s, entry, format!("line/{spot:?}"))
        .child(swatch.opacity(if visible { 1. } else { 0.5 }))
        .child(title)
        .child(rows::actions(
            &summary,
            visible && same_visibility,
            eye,
            remove,
        ))
        .child(strength)
}

fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, paint: &Paint, count: usize) -> El {
    let k = &*kit();
    let mut body = col()
        .key(format!("settings/{spot:?}"))
        .gap(8.)
        .pl(8.)
        .pb(4.)
        .border_sides([0., 0., 0., 1.], k.c.border_base);
    let shows_pattern = paint.pattern.is_some() || patterns::is_picking(s, spot);
    let kinds = select(
        s,
        layer,
        "paint-kind",
        "",
        &KINDS,
        Some(if shows_pattern {
            "pattern"
        } else {
            kind(&paint.source)
        }),
        move |s, kind, tx| {
            if kind == "pattern" {
                patterns::choose(s, spot, None);
                return;
            }
            if kind == "image" {
                images::choose(s, spot, false, tx);
                return;
            }
            if kind == "model" {
                model::choose(s, spot, tx);
                return;
            }
            change_source(s, spot, |source, _| {
                convert(source, kind).is_some_and(|new| {
                    *source = new;
                    true
                })
            });
            unfold(s, Some(spot));
        },
    );
    let blends = super::tiles::choose(
        s,
        layer,
        "paint-blend",
        "",
        &BLENDS,
        s.selection
            .iter()
            .all(|id| {
                super::stack::paint(s.shown(), id, spot)
                    .is_some_and(|other| other.blend == paint.blend)
            })
            .then_some(paint.blend.css()),
        action(spot.stack),
        move |s, ids, name| {
            let blend = blend(name);
            edit_paint(s, ids, spot, |paint, _| {
                paint.blend = blend;
                true
            })
        },
    );
    body = body.child(pair(kinds, blends));
    let details = match &paint.source {
        _ if shows_pattern => patterns::settings(s, layer, spot, paint.pattern.as_ref()),
        Source::Solid { .. } => vec![linked(
            s,
            layer,
            Field::Color(spot, Part::Solid),
            "",
            "Colour code, CSS name, rgb() or hsl()",
        )],
        Source::Shader { shader } => shaders::settings(s, layer, Target::Paint(spot), shader),
        Source::Gradient { stops, .. } => {
            let mut rows = if gradients::points(&paint.source).is_some() {
                gradients::point_rows(s, layer, spot, stops)
            } else {
                gradient(s, layer, spot, stops)
            };
            rows.extend(gradients::settings(s, layer, spot, &paint.source));
            rows
        }
        Source::Mesh { mesh } => mesh::settings(s, layer, spot, mesh),
        Source::Model { model } => model::settings(s, layer, spot, model),
        Source::Image {
            asset,
            fit,
            crop,
            link,
            ..
        } => images::settings(s, layer, spot, *fit, crop.is_some(), asset, link.as_ref()),
    };
    let mut order = row().gap(4.).justify_end();
    if spot.index + 1 < count {
        order = order.child(mini(
            "paint-forward".into(),
            &glyphs::FORWARD,
            "Bring forward",
            move |s, _| shift(s, spot, true),
        ));
    }
    if spot.index > 0 {
        order = order.child(mini(
            "paint-backward".into(),
            &glyphs::BACKWARD,
            "Send backward",
            move |s, _| shift(s, spot, false),
        ));
    }
    order = order.child(mini(
        "paint-copy".into(),
        &glyphs::COPY,
        "Duplicate",
        move |s, _| copy(s, spot),
    ));
    body.children(details).child(order)
}

/// A button that shows or hides handles on the canvas.
pub fn handle_toggle(s: &Ink, spot: Spot, mode: Mode, label: &'static str) -> El {
    let on = handles::current(s)
        .is_some_and(|tool| tool.target == Target::Paint(spot) && tool.mode == mode);
    let glyph = match mode {
        Mode::Crop => &glyphs::CROP,
        Mode::Model => &glyphs::ORBIT,
        _ => &glyphs::HANDLES,
    };
    let toggle = mini(format!("handles/{mode:?}"), glyph, label, move |s, _| {
        if on {
            s.ext.appearance.tool = None;
        } else {
            handles::start(s, spot, mode);
        }
    });
    if on { toggle.fill(ink().row) } else { toggle }
}

pub fn reverse(spot: Spot) -> El {
    mini(
        "gradient-swap".into(),
        &glyphs::SWAP,
        "Reverse",
        move |s, _| {
            change_source(s, spot, |source, _| {
                source.stops_mut().is_some_and(|stops| {
                    stops.reverse();
                    for stop in stops {
                        stop.offset = 1. - stop.offset;
                    }
                    true
                })
            });
        },
    )
}

fn gradient(s: &Ink, layer: &mut Vec<El>, spot: Spot, stops: &[Stop]) -> Vec<El> {
    let tools = row()
        .gap(4.)
        .items_center()
        .child(
            build(s, Field::Angle(spot), "∠", "Gradient angle")
                .grow(1.)
                .min_w(0.),
        )
        .child(handle_toggle(s, spot, Mode::Gradient, "Edit on the canvas"))
        .child(reverse(spot))
        .child(mini(
            "gradient-turn".into(),
            &glyphs::TURN,
            "Turn a quarter",
            move |s, _| {
                change_source(s, spot, |source, size| {
                    turn(source, size, 90.);
                    true
                });
            },
        ))
        .child(mini(
            "gradient-add".into(),
            &icons::PLUS,
            "Add stop",
            move |s, _| {
                change_source(s, spot, |source, _| {
                    source
                        .stops_mut()
                        .filter(|stops| stops.len() < MAX_STOPS)
                        .is_some_and(|stops| {
                            let at = widest_gap(stops);
                            add_stop(stops, at);
                            true
                        })
                });
            },
        ));
    let mut out = vec![tools];
    for index in 0..stops.len().min(MAX_STOPS) {
        let color = picker::color(s, layer, Field::Color(spot, Part::Stop(index)));
        let offset = build(s, Field::Offset(spot, index), "%", "Stop position");
        let remove = (stops.len() > 2).then(|| {
            mini(
                format!("remove-stop/{index}"),
                &icons::MINUS,
                "Remove stop",
                move |s, _| {
                    change_source(s, spot, |source, _| {
                        source
                            .stops_mut()
                            .filter(|stops| stops.len() > 2 && index < stops.len())
                            .is_some_and(|stops| {
                                stops.remove(index);
                                true
                            })
                    });
                },
            )
        });
        let line = if is_narrow() {
            col().gap(8.).child(color.w_full()).child(
                row()
                    .gap(4.)
                    .items_center()
                    .child(offset.grow(1.).min_w(0.))
                    .children(remove),
            )
        } else {
            row()
                .gap(4.)
                .items_center()
                .child(color.grow(1.).min_w(0.))
                .child(offset.w(74.))
                .children(remove)
        };
        out.push(line.key(format!("stop/{index}")));
    }
    out
}

pub fn fit_name(fit: ImageFit) -> &'static str {
    match fit {
        ImageFit::Cover => "cover",
        ImageFit::Contain => "contain",
        ImageFit::Stretch => "stretch",
    }
}

fn add_button(stack: Stack, label: &'static str) -> El {
    mini(
        format!("add/{stack:?}"),
        &icons::PLUS,
        label,
        move |s, _| {
            rows::reveal(match stack {
                Stack::Fill => "Fill",
                Stack::Stroke => "Stroke",
            });
            add(s, stack);
        },
    )
}

pub fn fills(s: &Ink, layer: &mut Vec<El>) -> El {
    let mut body = rows(s, layer, Stack::Fill);
    let open = s.ext.appearance.blend;
    let more = mini(
        "fill-blend".into(),
        &icons::MORE,
        "Layer blend mode",
        move |s, _| {
            rows::reveal("Fill");
            s.ext.appearance.blend = !open;
        },
    )
    .expanded(open);
    let buttons = vec![more, add_button(Stack::Fill, "Add fill")];
    if !open {
        return section("Fill", buttons, body);
    }
    let node = s.selection.first().and_then(|id| s.shown().node(id));
    let current = node.map(|node| node.appearance.blend.css());
    let shared = s.selection.iter().all(|id| {
        let node = s.shown().node(id);
        node.map(|node| node.appearance.blend.css()) == current
    });
    body.push(super::tiles::choose(
        s,
        layer,
        "layer-blend",
        "Layer",
        &BLENDS,
        current.filter(|_| shared),
        "Change blend mode",
        |s, ids, name| {
            let blend = blend(name);
            edit_look(s, ids, |_, look| {
                look.blend = blend;
                Some(Default::default())
            })
        },
    ));
    section("Fill", buttons, body)
}

/// The front fill of the selection.
pub fn compact(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let shown = s.shown();
    let shaped = |id: &String| {
        shown
            .node(id)
            .is_some_and(|node| node.kind != ink_model::Kind::Group || node.is_boolean())
    };
    if s.selection.is_empty() || !s.selection.iter().all(shaped) {
        return None;
    }
    let add = add_button(Stack::Fill, "Add fill");
    if !is_even(s, Stack::Fill) {
        let message = note(t("These layers are painted differently."));
        return Some(section("Fill", vec![add], vec![message]));
    }
    let paints = first_stack(s, Stack::Fill);
    let mut body = Vec::new();
    if let Some(index) = paints.len().checked_sub(1) {
        let spot = Spot {
            stack: Stack::Fill,
            index,
        };
        body.push(line(s, layer, spot, &paints[index], false));
        if s.ext.appearance.paint == Some(spot) {
            body.push(settings(s, layer, spot, &paints[index], paints.len()));
        }
    }
    Some(section("Fill", vec![add], body))
}

// Stroke

fn change_style(s: &mut Ink, edit: impl Fn(&mut StrokeStyle, f32)) {
    act(s, "Change stroke", |s, ids| {
        edit_look(s, ids, |node, look| {
            edit(&mut look.stroke, node.stroke.as_ref()?.width);
            Some(Default::default())
        })
    });
}

pub fn strokes(s: &Ink, layer: &mut Vec<El>) -> El {
    let add = add_button(Stack::Stroke, "Add stroke");
    let nodes = || s.selection.iter().filter_map(|id| s.shown().node(id));
    let mut body = rows(s, layer, Stack::Stroke);
    let Some(first) = nodes()
        .next()
        .filter(|_| nodes().all(|n| n.stroke.is_some()))
    else {
        return section("Stroke", vec![add], body);
    };
    let style = &first.appearance.stroke;
    let open = s
        .ext
        .appearance
        .paint
        .is_some_and(|spot| spot.stack == Stack::Stroke);
    let open = open || !is_even(s, Stack::Stroke);
    if !open && first.kind != ink_model::Kind::Path {
        return section("Stroke", vec![add], body);
    }
    let boxed = nodes().all(|node| {
        matches!(
            node.kind,
            ink_model::Kind::Frame | ink_model::Kind::Rectangle
        ) && node.shape.polygon.is_none()
    });

    let align = first.stroke_align();
    let align = nodes()
        .all(|n| n.stroke_align() == align)
        .then_some(match align {
            StrokeAlign::Inside => "inside",
            StrokeAlign::Center => "center",
            StrokeAlign::Outside => "outside",
        });
    let places = select(
        s,
        layer,
        "stroke-align",
        "",
        &[
            ("inside", "Inside"),
            ("center", "Center"),
            ("outside", "Outside"),
        ],
        align,
        |s, name, _| {
            let align = serde_json::from_value(json!(name)).ok();
            change_style(s, |style, _| style.align = align);
        },
    );
    let split = boxed && nodes().any(|node| node.appearance.stroke.sides.is_some());
    let main = if split {
        places
    } else {
        pair(
            linked(s, layer, Field::StrokeWidth, "W", "Stroke width"),
            places,
        )
    };
    let mut line = row().gap(4.).items_center().child(main.grow(1.).min_w(0.));
    if boxed {
        let toggle = mini(
            "stroke-sides".into(),
            &glyphs::SIDES,
            if split {
                "Use one width"
            } else {
                "Set each edge"
            },
            move |s, _| {
                change_style(s, |style, width| {
                    style.sides = (!split).then_some([width; 4]);
                });
            },
        );
        line = line.child(if split {
            toggle.fill(ink().row)
        } else {
            toggle
        });
    }
    body.push(line);
    if !open {
        return section("Stroke", vec![add], body);
    }
    if split {
        body.push(pair(
            build(s, Field::Side(0), "T", "Top edge"),
            build(s, Field::Side(1), "R", "Right edge"),
        ));
        body.push(pair(
            build(s, Field::Side(2), "B", "Bottom edge"),
            build(s, Field::Side(3), "L", "Left edge"),
        ));
    }

    let cap = nodes().all(|n| n.appearance.stroke.cap == style.cap);
    let caps = select(
        s,
        layer,
        "stroke-cap",
        "Cap",
        &[("butt", "Butt"), ("round", "Round"), ("square", "Square")],
        cap.then_some(match style.cap {
            Cap::Butt => "butt",
            Cap::Round => "round",
            Cap::Square => "square",
        }),
        |s, name, _| {
            let cap = serde_json::from_value(json!(name)).unwrap_or_default();
            change_style(s, |style, _| style.cap = cap);
        },
    );
    let join = nodes().all(|n| n.appearance.stroke.join == style.join);
    let joins = select(
        s,
        layer,
        "stroke-join",
        "Join",
        &[("miter", "Miter"), ("round", "Round"), ("bevel", "Bevel")],
        join.then_some(match style.join {
            Join::Miter => "miter",
            Join::Round => "round",
            Join::Bevel => "bevel",
        }),
        |s, name, _| {
            let join = serde_json::from_value(json!(name)).unwrap_or_default();
            change_style(s, |style, _| style.join = join);
        },
    );
    body.push(word_pair(caps, joins));
    let dashes = build(
        s,
        Field::Dashes,
        "Dash",
        "Dash and gap lengths, such as 8 4 or 8 4 1 4. Empty is solid",
    );
    body.push(if style.dashes.is_empty() {
        dashes
    } else {
        word_pair(
            dashes,
            build(s, Field::DashOffset, "Shift", "Where the dashes start"),
        )
    });
    if style.join == Join::Miter && !boxed {
        body.push(build(
            s,
            Field::Miter,
            "Miter limit",
            "How far sharp corners may reach",
        ));
    }
    section("Stroke", vec![add], body)
}
