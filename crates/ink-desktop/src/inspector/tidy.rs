//! A spacing edit depends on all the selected bounds, including layers that stay still.

use super::spacing::{self, layout::Target};
use crate::widgets::Button;
use ink_model::Command;
use ink_scene::tidy::{Arrangement, Handle as Loose, Unavailable};
use rune::El;
use rune_kit::{ButtonVariant, ControlSize};

use crate::{
    canvas::Gesture,
    edit::{outermost, translate_local},
    geometry::{Transform, point},
    settings::{self, t},
    state::{Grab, Ink, Shown},
    theme::kit,
    widgets::{self, field, pair, select},
};

const X: &str = "tidy-x";
const Y: &str = "tidy-y";
const COLUMNS: &str = "tidy-columns";
pub const FIELDS: &[&str] = &[X, Y, COLUMNS, "gap"];
const STALE: &str = "The selection or design changed. Check the spacing and try again.";

pub fn measure(shown: &Shown, ids: &[String]) -> Option<Result<Arrangement, Unavailable>> {
    if ids.len() < 2 {
        return None;
    }
    let roots = outermost(shown, ids);
    (roots.len() > 1).then(|| shown.scene.tidy(&roots))
}

fn reason(problem: &Unavailable) -> &'static str {
    match problem {
        Unavailable::Locked => "Unlock the selected layers and their parents.",
        Unavailable::Parents => "Select layers that share the same parent.",
        Unavailable::Virtual => "Select the instance instead of layers inside it.",
        Unavailable::Flow => "Edit the gap on the parent or select freely positioned layers.",
        Unavailable::Hidden => "Select visible layers inside the frame.",
        Unavailable::Missing => "Select at least two layers on this page.",
    }
}

fn read(layout: &Arrangement, key: &str) -> Option<f32> {
    match key {
        X => Some(layout.gaps()[0]),
        Y => Some(layout.gaps()[1]),
        COLUMNS => Some(layout.columns() as f32),
        _ => None,
    }
}

pub fn value(s: &Ink, key: &str) -> Option<f32> {
    if key == "gap" {
        return super::every(s, |node| node.layout.gap);
    }
    read(s.tidy.as_ref()?.as_ref().ok()?, key)
}

pub fn limits(s: &Ink, key: &str) -> Option<[f32; 2]> {
    match key {
        X | Y | "gap" => Some([0., f32::MAX]),
        COLUMNS => {
            let count = s.tidy.as_ref()?.as_ref().ok()?.count();
            Some([2., (count - 1).max(2) as f32])
        }
        _ => None,
    }
}

fn commands(s: &Ink, layout: &Arrangement, cols: usize, gaps: [f32; 2]) -> Vec<Command> {
    layout
        .offsets(cols, gaps)
        .into_iter()
        .filter(|(_, by)| by.x.abs() > 0.0001 || by.y.abs() > 0.0001)
        .flat_map(|(id, by)| translate_local(s, id, by))
        .collect()
}

fn current(s: &Ink, base: u64, ids: &[String]) -> Result<Arrangement, &'static str> {
    if base != s.revision() || ids != s.selection.as_slice() {
        return Err(STALE);
    }
    measure(s.committed(), ids)
        .ok_or(STALE)?
        .map_err(|e| reason(&e))
}

pub fn typed(
    s: &Ink,
    base: u64,
    ids: &[String],
    key: &str,
    text: &str,
) -> Result<Vec<Command>, &'static str> {
    let value = settings::number(text).ok_or("Type a number or a sum, such as (100-8)/2.")?;
    if key == "gap" {
        if value < 0. {
            return Err("Enter a gap of zero or more.");
        }
        return spacing::layout_commands(s, base, ids, |layout| Target::Gap.set(layout, value));
    }
    let layout = current(s, base, ids)?;
    change(s, &layout, key, value)
}

fn change(
    s: &Ink,
    layout: &Arrangement,
    key: &str,
    value: f32,
) -> Result<Vec<Command>, &'static str> {
    let mut cols = layout.columns();
    let mut gaps = layout.gaps();
    if key == COLUMNS {
        if value.fract() != 0. || value < 2. || value >= layout.count() as f32 {
            return Err(
                "Use a whole number from 2 to one less than the layer count, or choose Row or Column.",
            );
        }
        cols = value as usize;
    } else {
        if value < 0. {
            return Err("Enter a gap of zero or more.");
        }
        gaps[usize::from(key == Y)] = value;
    }
    Ok(commands(s, layout, cols, gaps))
}

pub fn commit(s: &mut Ink, base: u64, ids: &[String], key: &str, text: &str) -> bool {
    match typed(s, base, ids, key, text) {
        Ok(commands) if key == "gap" => s.apply_spacing(base, "Change layout", commands),
        Ok(commands) => s.tidy_selection(base, commands),
        Err(message) => {
            s.cancel_preview();
            s.fail(t("Spacing didn’t change"), t(message));
            false
        }
    }
}

pub fn nudge_gap(s: &mut Ink, by: f32) {
    let grab = Grab {
        base: s.revision(),
        ids: s.selection.clone(),
        spacing: true,
    };
    spacing::scrub(s, &grab, Target::Gap, by, true);
}

pub fn scrub(s: &mut Ink, key: &'static str, by: f32, done: bool) {
    let Some(grab) = s.grab.clone().filter(|g| g.spacing) else {
        return;
    };
    if key == "gap" {
        return spacing::scrub(s, &grab, Target::Gap, by, done);
    }
    let Ok(layout) = current(s, grab.base, &grab.ids) else {
        s.cancel_preview();
        return;
    };
    let (Some(start), Some([low, high])) = (read(&layout, key), limits(s, key)) else {
        return;
    };
    let value = (start + by).clamp(low, high);
    let Ok(commands) = change(s, &layout, key, value) else {
        s.cancel_preview();
        return;
    };
    if done {
        s.tidy_selection(grab.base, commands);
    } else {
        s.preview(commands);
    }
}

pub fn discard_stale(s: &mut Ink) {
    let stale = |g: &Grab| g.base != s.revision() || g.ids != s.selection;
    let dragging = matches!(&s.gesture, Gesture::Gap { grab, .. } if stale(grab));
    let scrubbing = s.grab.as_ref().is_some_and(|g| g.spacing && stale(g));
    let typing = s
        .drafts
        .iter()
        .any(|(key, draft)| FIELDS.contains(key) && draft.base != s.revision());
    if dragging {
        s.gesture = Gesture::Idle;
    }
    if dragging || scrubbing || typing {
        s.cancel_preview();
        if dragging || scrubbing {
            s.say(t("Spacing didn’t change"), t(STALE));
        }
    }
}

fn arrange(s: &mut Ink, mode: &str, base: u64, ids: &[String]) {
    if !s.finish_drafts() {
        return;
    }
    let layout = match current(s, base, ids) {
        Ok(layout) => layout,
        Err(message) => {
            s.fail(t("Spacing didn’t change"), t(message));
            return;
        }
    };
    let count = layout.count();
    let cols = match mode {
        "row" => count,
        "column" => 1,
        "grid" if layout.columns() == 1 || layout.columns() == count => {
            (count as f32).sqrt().ceil() as usize
        }
        _ => layout.columns(),
    };
    let mut gaps = layout.gaps();
    if layout.columns() == 1 {
        gaps[0] = gaps[1];
    } else if layout.columns() == count {
        gaps[1] = gaps[0];
    }
    s.tidy_selection(base, commands(s, &layout, cols, gaps));
}

pub fn section(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let measured = s.tidy.as_ref()?;
    let actions = spacing::controls(s, layer, super::align_controls(s));
    let layout = match measured {
        Ok(layout) => layout,
        Err(error) => {
            return Some(widgets::section(
                "Line up",
                vec![],
                vec![actions, super::note(reason(error))],
            ));
        }
    };
    let base = s.revision();
    let ids = s.selection.clone();
    let mut options = vec![("row", "Row"), ("column", "Column")];
    if layout.count() > 2 {
        options.push(("grid", "Grid"));
    }
    let mode = if layout.columns() == 1 {
        "column"
    } else if layout.columns() == layout.count() {
        "row"
    } else {
        "grid"
    };
    let direction = select(
        s,
        layer,
        "tidy-arrangement",
        "",
        &options,
        Some(mode),
        move |s, mode, _| arrange(s, mode, base, &ids),
    );
    let x = || field(s, X, "X gap", "Horizontal gap");
    let y = || field(s, Y, "Y gap", "Vertical gap");
    let mut body = vec![spacing::loose(s, layout), actions];
    body.extend(match mode {
        "grid" => vec![
            pair(direction, field(s, COLUMNS, "Cols", "Number of columns")),
            pair(x(), y()),
        ],
        "row" => vec![pair(direction, x())],
        _ => vec![pair(direction, y())],
    });
    let ids = s.selection.clone();
    body.push(
        Button::new(t("Tidy up"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Large)
            .on_press(move |s: &mut Ink| arrange(s, mode, base, &ids))
            .build(&kit())
            .key(ink_agent::operations::Operation::TidySelection.id())
            .w_full(),
    );
    Some(widgets::section("Line up", vec![], body))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Handle {
    pub axis: usize,
    pub(super) target: Option<Target>,
    pub(super) divider: usize,
}

pub(super) fn enabled(s: &Ink) -> bool {
    s.tool == crate::state::Tool::Select
        && s.editing.is_none()
        && s.writing.is_none()
        && !crate::appearance::active(s)
        && !s.ext.canvas_tools.scaling
        && matches!(s.gesture, Gesture::Idle | Gesture::Gap { .. })
}

pub fn handles(s: &Ink) -> impl Iterator<Item = (Loose, [f32; 2], Transform)> + '_ {
    let enabled = enabled(s);
    s.tidy
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .filter(move |_| enabled)
        .into_iter()
        .flat_map(move |layout| {
            let parent = s.shown().parent_world(layout.first());
            layout
                .handles()
                .map(move |handle| (handle, s.view.to_screen(parent.apply(handle.at)), parent))
        })
}

pub fn hit(s: &Ink, at: [f32; 2]) -> Option<(Handle, Transform)> {
    handles(s)
        .find_map(|(handle, [x, y], parent)| {
            let d = parent.inverse().turn(point(at[0] - x, at[1] - y));
            let delta = [d.x.abs(), d.y.abs()];
            (delta[handle.axis] <= 7. && delta[1 - handle.axis] <= 11.).then_some((
                Handle {
                    target: None,
                    axis: handle.axis,
                    divider: handle.divider,
                },
                parent,
            ))
        })
        .or_else(|| spacing::hit(s, at))
}

pub fn drag(s: &mut Ink, grab: &Grab, handle: Handle, by: ink_model::Point) {
    if let Some(target) = handle.target {
        let Some(id) = grab.ids.first() else { return };
        let by = s.committed().world(id).inverse().turn(by);
        return spacing::scrub(
            s,
            grab,
            target,
            target.delta(handle.axis, by).round(),
            false,
        );
    }
    let Ok(layout) = current(s, grab.base, &grab.ids) else {
        s.cancel_preview();
        return;
    };
    let local = s
        .committed()
        .parent_world(layout.first())
        .inverse()
        .turn(by);
    let mut gaps = layout.gaps();
    let delta = [local.x, local.y][handle.axis] / handle.divider as f32;
    if delta.abs() < 0.001 {
        s.cancel_preview();
        return;
    }
    gaps[handle.axis] = (gaps[handle.axis] + delta).max(0.);
    s.preview(commands(s, &layout, layout.columns(), gaps));
}

pub fn finish(s: &mut Ink, grab: Grab, handle: Handle, commands: Vec<Command>) {
    if grab.base != s.revision() || grab.ids != s.selection {
        s.cancel_preview();
        s.say(t("Spacing didn’t change"), t(STALE));
    } else if handle.target.is_some() {
        s.apply_spacing(grab.base, "Change layout", commands);
    } else {
        s.tidy_selection(grab.base, commands);
    }
}
