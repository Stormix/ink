//! The ruler, the rows and the keys in them.

use ink_model::{Animated, Animation, KeyValue};
use rune::{
    Color, Cursor, Cx, Drag, El, LineCap, Phase, ScrollSpec, Shape, Tx, col, el, icon, row, text,
};

use super::{
    Of, PANEL, ROW, RULER, Sizes, add_key, drag, grab, is_picked, keys, let_go, moving, pick,
    picks, remove, said, scrub, title,
};
use crate::{
    icons,
    motion::elapsed,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
};

/// How close a dragged key has to come to another moment, in points.
const SNAP: f32 = 5.;
/// Dragged keys land on whole steps of this many milliseconds.
const GRID: f32 = 10.;
/// The least space between two labels of the ruler, in points.
const LABEL_GAP: f32 = 52.;
/// Rows for layers beyond this many only show while their layer is selected.
const MOST_LAYERS: usize = 100;
/// The place of the button for a key at the playhead, from the end of the names.
const TOGGLE: f32 = 28.;

enum Row {
    Layer {
        id: String,
        name: String,
        open: bool,
        on: bool,
        /// When each key shows.
        marks: Vec<f32>,
    },
    Track {
        of: Of,
        title: String,
        animation: Animation,
        index: usize,
    },
    More(usize),
}

fn rows(s: &Ink) -> Vec<Row> {
    let mut rows = vec![];
    let (mut layers, mut left_out) = (0, 0);
    for item in moving(s) {
        let id = &item.node.id;
        let on = s.selection.contains(id);
        if layers >= MOST_LAYERS && !on {
            left_out += 1;
            continue;
        }
        layers += 1;
        let motion = &item.node.design.motion;
        let marks = keys::known(motion).flat_map(|(_, animation)| {
            let keys = animation.tracks.iter().flat_map(|track| &track.keys);
            keys.map(|key| keys::when(animation, key.at))
        });
        let open = on != s.ext.motion.timeline.toggled.contains(id);
        rows.push(Row::Layer {
            id: id.clone(),
            name: item.node.name.clone(),
            open,
            on,
            marks: marks.collect(),
        });
        if !open {
            continue;
        }
        let is_one = keys::known(motion).count() == 1;
        for (name, animation) in keys::known(motion) {
            for (index, track) in animation.tracks.iter().enumerate() {
                let title = title(&item.node, &track.property);
                rows.push(Row::Track {
                    of: Of {
                        layer: id.clone(),
                        name: name.clone(),
                    },
                    title: if is_one {
                        title
                    } else {
                        format!("{title}, {name}")
                    },
                    animation: animation.clone(),
                    index,
                });
            }
        }
    }
    if left_out > 0 {
        rows.push(Row::More(left_out));
    }
    rows
}

pub fn build(s: &Ink, sizes: Sizes) -> El {
    let rows = rows(s);
    let width = sizes.rows();
    let values = s
        .ext
        .motion
        .timeline
        .values
        .view("timeline-values", |s: &Ink, _: &mut Cx<Ink>| values(s))
        .absolute(0., 0.)
        .size(sizes.label, rows.len() as f32 * ROW);
    let content = el()
        .w(width)
        .h(rows.len() as f32 * ROW)
        .children(rows.iter().enumerate().map(|(index, line)| {
            build_row(s, sizes, line)
                .absolute(0., index as f32 * ROW)
                .size(width, ROW)
        }))
        .child(values);
    let list = col()
        .key("timeline-rows")
        .absolute(0., RULER)
        .size(width, sizes.body() - RULER)
        .scroll(ScrollSpec::default())
        .child(content);
    el().w(width)
        .h(sizes.body())
        .shrink_by(0.)
        .child(ruler(sizes))
        .child(list)
        .child(
            el().key("timeline-head")
                .absolute(0., 0.)
                .size(width, sizes.body())
                .live_shape(&s.ext.motion.timeline.head),
        )
}

/// The line and its grip, over the rows.
pub fn playhead(s: &Ink, sizes: Sizes, ms: f32) -> Shape {
    let covers = !sizes.is_wide() && s.ext.motion.timeline.shows_side;
    if covers || moving(s).next().is_none() {
        return Shape::new();
    }
    let k = &*kit();
    let color = if s.ext.motion.timeline.armed {
        k.c.danger.icon
    } else {
        k.c.bg_accent
    };
    let x = sizes.label + sizes.x(ms);
    let y = RULER - 2.;
    Shape::new()
        .rect([x - 0.5, y, 1., sizes.body() - y], color)
        .fill(
            vec![[x, y - 5.], [x + 5., y], [x, y + 5.], [x - 5., y]],
            color,
        )
}

/// How far apart the labels of the ruler are, in milliseconds.
fn step(sizes: Sizes) -> f32 {
    let least = (LABEL_GAP + 4.) / sizes.scale();
    let sizes = (1..7).flat_map(|power| [1., 2., 4., 5.].map(|n| n * 10_f32.powi(power)));
    sizes
        .into_iter()
        .find(|step| *step >= least)
        .unwrap_or(least)
}

fn ruler(sizes: Sizes) -> El {
    let k = &*kit();
    let step = step(sizes);
    let count = (sizes.span / step + 1e-3).floor() as usize;
    let mut shape = Shape::new();
    let mut guides = Shape::new();
    let mut labels = vec![];
    for index in 0..=count {
        let ms = index as f32 * step;
        let x = sizes.x(ms);
        shape = shape.rect([x.round(), RULER - 7., 1., 6.], k.c.border_strong);
        guides = guides.rect([x.round(), 0., 1., sizes.body() - RULER], k.c.border_base);
        for minor in 1..5 {
            let at = ms + minor as f32 * step / 5.;
            if at < sizes.span {
                shape = shape.rect([sizes.x(at).round(), RULER - 3., 1., 3.], k.c.border_strong);
            }
        }
        let label = if index == 0 {
            "0".to_owned()
        } else {
            format!("{:.2}", ms / 1000.)
        };
        let label = text(label).font(k.ty.mono).color(k.c.text_muted);
        let label = if index == 0 {
            label.absolute(x, 3.)
        } else if x + LABEL_GAP / 2. > sizes.lane() {
            row()
                .w(LABEL_GAP)
                .justify_end()
                .child(label)
                .absolute(sizes.lane() - LABEL_GAP - 4., 3.)
        } else {
            row()
                .w(LABEL_GAP)
                .justify_center()
                .child(label)
                .absolute(x - LABEL_GAP / 2., 3.)
        };
        labels.push(label);
    }
    let lane = el()
        .key("timeline/ruler")
        .absolute(sizes.label, 0.)
        .size(sizes.lane(), RULER)
        .cursor(Cursor::ResizeEw)
        .role("slider")
        .label(t("Playhead"))
        .on_drag(|s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            tx.instant();
            if d.phase == Phase::Down {
                s.finish_drafts();
                s.cancel_preview();
            }
            if d.phase != Phase::Up
                && let Some(sizes) = Sizes::of(s)
            {
                scrub(s, sizes.ms(d.x));
            }
        })
        .shape(shape)
        .children(labels);
    let grid = el()
        .absolute(sizes.label, RULER)
        .size(sizes.lane(), sizes.body() - RULER)
        .shape(guides);
    el().absolute(0., 0.)
        .size(sizes.rows(), sizes.body())
        .child(lane)
        .child(grid)
}

fn diamond(shape: Shape, x: f32, reach: f32, fill: Color, edge: Color) -> Shape {
    let y = ROW / 2.;
    let points = vec![
        [x, y - reach],
        [x + reach, y],
        [x, y + reach],
        [x - reach, y],
    ];
    shape
        .fill(points.clone(), fill)
        .stroke_with(points, true, 1., LineCap::Round, edge)
}

fn span(shape: Shape, sizes: Sizes, marks: &[f32]) -> Shape {
    let first = marks.iter().copied().reduce(f32::min);
    let last = marks.iter().copied().reduce(f32::max);
    let Some((first, last)) = first.zip(last) else {
        return shape;
    };
    let (from, to) = (sizes.x(first).max(0.), sizes.x(last));
    let line = [from, ROW / 2. - 1., (to - from).max(0.), 2.];
    shape.rect(line, kit().c.border_strong)
}

fn build_row(s: &Ink, sizes: Sizes, line: &Row) -> El {
    match line {
        Row::Layer {
            id,
            name,
            open,
            on,
            marks,
        } => layer_row(sizes, id, name, *open, *on, marks),
        Row::Track {
            of,
            title,
            animation,
            index,
        } => track_row(s, sizes, of, title, animation, *index),
        Row::More(count) => {
            let k = &*kit();
            let more = tn(
                *count,
                "{0} more layer moves. Select it to see its keys.",
                "{0} more layers move. Select one to see its keys.",
            );
            let more = text(more).font(k.ty.ui).color(k.c.text_muted).truncate();
            row().px(28.).items_center().child(more)
        }
    }
}

fn layer_row(sizes: Sizes, id: &str, name: &str, open: bool, on: bool, marks: &[f32]) -> El {
    let k = &*kit();
    let (own, folded) = (id.to_owned(), id.to_owned());
    let glyph = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let fold = k
        .interactive(
            row()
                .key("fold")
                .size(20., 20.)
                .center()
                .radius(k.radius.xs)
                .role("button")
                .label(tf("Keys of {0}", &[name]))
                .expanded(open),
        )
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| {
            let toggled = &mut s.ext.motion.timeline.toggled;
            if !toggled.remove(&folded) {
                toggled.insert(folded.clone());
            }
        })
        .child(icon(glyph, 12.).color(k.c.icon_muted));
    let label = row()
        .key("name")
        .absolute(0., 0.)
        .size(sizes.label, ROW - 1.)
        .pl(6.)
        .pr(8.)
        .gap(2.)
        .items_center()
        .role("button")
        .label(name)
        .a11y_selected(on)
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| s.select(vec![own.clone()]))
        .child(fold)
        .child(
            text(name.to_owned())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
    let label = if on {
        label.fill(k.c.surface_raised)
    } else {
        k.interactive(label)
    };
    let mut shape = span(Shape::new(), sizes, marks);
    for ms in marks {
        shape = diamond(shape, sizes.x(*ms), 3.5, k.c.icon_faint, k.c.bg_base);
    }
    el().key(format!("timeline/layer/{id}")).child(label).child(
        el().absolute(sizes.label, 0.)
            .size(sizes.lane(), ROW)
            .shape(shape),
    )
}

fn track_row(
    s: &Ink,
    sizes: Sizes,
    of: &Of,
    title: &str,
    animation: &Animation,
    index: usize,
) -> El {
    let k = &*kit();
    let track = &animation.tracks[index];
    let place = format!("{}/{}/{}", of.layer, of.name, track.property);
    let marks: Vec<f32> = track
        .keys
        .iter()
        .map(|key| keys::when(animation, key.at))
        .collect();
    let label = row()
        .absolute(28., 0.)
        .size((sizes.label - 28. - TOGGLE - 44.).max(20.), ROW - 1.)
        .items_center()
        .help(title)
        .child(
            text(title.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate(),
        );
    let (own, property) = (of.clone(), track.property.clone());
    let lane = el()
        .key("lane")
        .absolute(sizes.label, 0.)
        .size(sizes.lane(), ROW - 1.)
        .help(t("Double-click to add a key"))
        .on_drag(move |s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            if d.phase != Phase::Down {
                return;
            }
            tx.focus(PANEL, false);
            s.finish_drafts();
            s.ext.motion.timeline.picks = None;
            let at = super::animation(s, &own).map(|now| keys::at(now, sizes.ms(d.x)));
            if let Some(at) = at.filter(|_| d.clicks == 2) {
                add_key(s, &own, &property, at);
            }
        })
        .shape(span(Shape::new(), sizes, &marks))
        .children(marks.iter().enumerate().map(|(number, ms)| {
            let on = is_picked(s, of, &track.property, number);
            key(sizes, of, &track.property, number, *ms, on, &place, title)
        }));
    let selected = picks(s)
        .is_some_and(|p| p.of == *of && p.keys.iter().any(|(key, _)| *key == track.property));
    el().key(format!("timeline/track/{place}"))
        .fill(if selected {
            ink().row
        } else {
            Color::TRANSPARENT
        })
        .child(label)
        .child(lane)
}

#[allow(clippy::too_many_arguments)]
fn key(
    sizes: Sizes,
    of: &Of,
    property: &Animated,
    index: usize,
    ms: f32,
    on: bool,
    place: &str,
    title: &str,
) -> El {
    let k = &*kit();
    let (fill, edge) = if on {
        (k.c.bg_accent, k.c.bg_accent)
    } else {
        (k.c.bg_base, k.c.icon_base)
    };
    let name = format!("timeline/key/{place}/{index}");
    let own = name.clone();
    let (of, property) = (of.clone(), property.clone());
    el().key(name)
        .absolute(sizes.x(ms) - 8., 0.)
        .size(16., ROW - 1.)
        .cursor(Cursor::ResizeEw)
        .role("button")
        .label(tf("{0} key at {1}", &[title, &super::seconds(ms)]))
        .a11y_selected(on)
        .focusable(true)
        .focus_ring(2., 1., k.c.border_focus)
        .shape(diamond(Shape::new(), 8., 5., fill, edge))
        .on_drag(move |s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            tx.instant();
            match d.phase {
                Phase::Down => {
                    tx.focus(own.clone(), false);
                    press(s, &of, &property, index, tx.mods().shift);
                    grab(s, &of);
                }
                Phase::Up if d.cancelled() => let_go(s),
                phase => {
                    let done = phase == Phase::Up;
                    if done && d.dx == 0. && !tx.mods().shift {
                        let_go(s);
                        show(s, &of, &property, index);
                        return;
                    }
                    slide(s, &property, index, d.dx, done);
                }
            }
        })
}

/// Selects a key, or adds it to the ones that are when Shift is held.
fn press(s: &mut Ink, of: &Of, property: &Animated, index: usize, more: bool) {
    let key = (property.clone(), index);
    let mut chosen = picks(s)
        .filter(|picks| picks.of == *of)
        .map_or_else(Vec::new, |picks| picks.keys.clone());
    match chosen.iter().position(|other| *other == key) {
        Some(at) if more => {
            chosen.remove(at);
        }
        // Pressing one of several keys drags all of them.
        Some(_) => {}
        None if more => chosen.push(key),
        None => chosen = vec![key],
    }
    pick(s, of, chosen);
}

/// Moves the playhead to a key and selects nothing else.
fn show(s: &mut Ink, of: &Of, property: &Animated, index: usize) {
    let at = super::animation(s, of).and_then(|animation| {
        let key = animation.track(property)?.keys.get(index)?;
        Some(keys::when(animation, key.at))
    });
    pick(s, of, vec![(property.clone(), index)]);
    if let Some(ms) = at {
        scrub(s, ms);
    }
}

/// Moves the selected keys by a distance on the ruler. The one under the pointer snaps.
fn slide(s: &mut Ink, property: &Animated, index: usize, by: f32, done: bool) {
    let Some(chosen) = picks(s).map(|picks| picks.keys.clone()) else {
        return let_go(s);
    };
    let Some(before) = s.ext.motion.timeline.hold.as_ref().map(|hold| &hold.before) else {
        return;
    };
    let held = before
        .track(property)
        .and_then(|track| track.keys.get(index));
    let Some(from) = held.map(|key| keys::when(before, key.at)) else {
        return let_go(s);
    };
    let Some(sizes) = Sizes::of(s) else {
        return let_go(s);
    };
    let wanted = from + by / sizes.scale();
    let others = unpicked(s);
    let near = others
        .into_iter()
        .chain([elapsed(s) as f32])
        .min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))
        .filter(|ms| (ms - wanted).abs() * sizes.scale() <= SNAP);
    let to = if by == 0. {
        from
    } else {
        near.unwrap_or_else(|| (wanted / GRID).round() * GRID)
    };
    let label = if chosen.len() == 1 {
        "Move key"
    } else {
        "Move keys"
    };
    drag(s, label, done, |animation| {
        nudge(animation, &chosen, to - from)
    });
}

/// When the keys show that aren't selected.
fn unpicked(s: &Ink) -> Vec<f32> {
    let mut out = vec![];
    for item in moving(s) {
        for (name, animation) in keys::known(&item.node.design.motion) {
            let of = Of {
                layer: item.node.id.clone(),
                name: name.clone(),
            };
            for track in &animation.tracks {
                for (index, key) in track.keys.iter().enumerate() {
                    if !is_picked(s, &of, &track.property, index) {
                        out.push(keys::when(animation, key.at));
                    }
                }
            }
        }
    }
    out
}

/// Moves keys by some milliseconds on the ruler.
pub fn nudge(animation: &mut Animation, picks: &[keys::Pick], ms: f32) {
    let by = keys::at_distance(animation, ms);
    keys::shift(animation, picks, by);
}

/// The values at the playhead, each with a button for a key there. They redraw on their own.
fn values(s: &Ink) -> El {
    let k = &*kit();
    let Some(sizes) = Sizes::of(s) else {
        return el();
    };
    let now = elapsed(s);
    let mut out = el().w(sizes.label).h_full();
    for (place, line) in rows(s).into_iter().enumerate() {
        let Row::Track {
            of,
            title,
            animation,
            index,
        } = line
        else {
            continue;
        };
        let track = &animation.tracks[index];
        let at = animation.place(now);
        let value = track.value(at, animation.ms);
        let here = keys::key_at(&animation, track, at);
        let y = place as f32 * ROW;
        let shown = row()
            .absolute(sizes.label - TOGGLE - 44., y)
            .size(42., ROW - 1.)
            .items_center()
            .justify_end()
            .children(value.map(|value| {
                match &value {
                    KeyValue::Color(color) => el()
                        .size(14., 14.)
                        .radius(k.radius.xs)
                        .fill(rune::color::hex(color).unwrap_or(k.c.bg_base))
                        .border(1., k.c.border_strong)
                        .help(color.clone()),
                    KeyValue::Path(outline) => super::follow::thumbnail(outline),
                    KeyValue::Number(_) => text(said(&track.property, &value))
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .truncate(),
                }
            }));
        let (fill, edge) = if here.is_some() {
            (k.c.bg_accent, k.c.bg_accent)
        } else {
            (Color::TRANSPARENT, k.c.icon_muted)
        };
        let label = if here.is_some() {
            "Remove key here"
        } else {
            "Add key here"
        };
        let property = track.property.clone();
        let button = k
            .interactive(
                el().key(format!("timeline/here/{place}"))
                    .absolute(sizes.label - TOGGLE + 3., y + 2.)
                    .size(22., 22.)
                    .radius(k.radius.sm)
                    .role("button")
                    .label(format!("{}, {title}", t(label)))
                    .help(t(label)),
            )
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| toggle_here(s, &of, &property))
            .child(el().absolute(3., -3.).size(16., ROW).shape(diamond(
                Shape::new(),
                8.,
                5.,
                fill,
                edge,
            )));
        out = out.child(shown).child(button);
    }
    out
}

fn toggle_here(s: &mut Ink, of: &Of, property: &Animated) {
    let now = elapsed(s);
    let Some(animation) = super::animation(s, of) else {
        return;
    };
    let at = animation.place(now);
    let track = animation.track(property);
    match track.and_then(|track| keys::key_at(animation, track, at)) {
        Some(index) => remove(s, of, &[(property.clone(), index)]),
        None => add_key(s, of, property, at),
    }
}
