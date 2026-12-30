mod drawing;
mod geometry;
pub(super) mod layout;

pub use drawing::{bands, diagram, hover, labels, leave, refresh};
pub(super) use drawing::{hit, loose};

pub use geometry::Axis;
use geometry::Run;
use ink_model::{Command, Direction};
use layout::Target;
use rune::{El, col, row, text};
use serde_json::json;

use crate::{
    edit::{is_flowed, outermost, translate},
    icons,
    overlay::number,
    settings::t,
    state::{Grab, Ink, Shown, is_virtual, patch},
    theme::{ink, kit, space},
    widgets::{self, CONTROL, action_choices, field, mini, pair},
};

#[derive(Default)]
pub struct Spacing {
    pub open: bool,
    pub key: Option<String>,
    hovered: Option<super::tidy::Handle>,
    measured: Vec<layout::Band>,
}

pub(super) fn layout_commands(
    s: &Ink,
    base: u64,
    ids: &[String],
    update: impl Fn(&ink_model::Layout) -> Option<ink_model::Layout>,
) -> Result<Vec<Command>, &'static str> {
    if base != s.revision() || ids != s.selection {
        return Err(STALE);
    }
    let mut commands = Vec::new();
    for id in ids {
        let item = s.committed().item(id).ok_or(STALE)?;
        if item.locked || item.node.layout.direction == Direction::Free {
            return Err(STALE);
        }
        if let Some(layout) = update(&item.node.layout) {
            commands.extend(s.set(id, patch([("layout", json!(layout))])));
        }
    }
    Ok(commands)
}

pub(super) fn scrub(s: &mut Ink, grab: &Grab, target: Target, delta: f32, done: bool) {
    match layout_commands(s, grab.base, &grab.ids, |layout| {
        target.offset(layout, delta)
    }) {
        Ok(commands) if !done => s.preview(commands),
        Ok(commands) => {
            s.apply_spacing(grab.base, "Change layout", commands);
        }
        Err(message) => {
            s.cancel_preview();
            s.say(t("Spacing didn’t change"), t(message));
        }
    }
}

const X: &str = "spacing-x";
const Y: &str = "spacing-y";
pub const FIELDS: &[&str] = &[X, Y];
const STALE: &str = "The selection or design changed. Check the spacing and try again.";

pub fn axis(key: &str) -> Option<Axis> {
    match key {
        X => Some(Axis::Horizontal),
        Y => Some(Axis::Vertical),
        _ => None,
    }
}

fn layers(shown: &Shown, ids: &[String]) -> Result<Vec<String>, &'static str> {
    let ids = outermost(shown, ids);
    if ids.len() < 2 {
        return Err("Select at least two separate layers.");
    }
    for id in &ids {
        if is_virtual(id) {
            return Err("Select the instance instead of layers inside it.");
        }
        let item = shown.item(id).ok_or(STALE)?;
        if !item.visible {
            return Err("Select visible layers.");
        }
        if item.locked {
            return Err("Unlock the selected layers and their parents.");
        }
        if is_flowed(shown, id) {
            return Err("Edit the gap on the parent or select freely positioned layers.");
        }
    }
    Ok(ids)
}

pub fn ready(s: &Ink) -> Result<(), &'static str> {
    if layers(s.shown(), &s.selection)?.len() < 3 {
        return Err("Select at least three layers to distribute spacing.");
    }
    Ok(())
}

fn measure<'a>(shown: &Shown, ids: &'a [String], axis: Axis) -> Run<'a> {
    Run::new(
        axis,
        ids.iter()
            .map(|id| (id.as_str(), shown.item(id).unwrap().bounds)),
    )
}

pub fn value(s: &Ink, axis: Axis) -> Option<String> {
    let key = s.spacing.key.as_ref()?;
    let ids = layers(s.shown(), &s.selection).ok()?;
    if !ids.contains(key) {
        return None;
    }
    measure(s.shown(), &ids, axis).common_gap().map(number)
}

pub fn edit(
    s: &mut Ink,
    base: u64,
    ids: &[String],
    axis: Axis,
    gap: Option<f32>,
    done: bool,
) -> bool {
    let commands = || -> Result<Vec<Command>, &'static str> {
        if base != s.revision() || ids != s.selection {
            return Err(STALE);
        }
        let ids = layers(s.committed(), ids)?;
        let key = s.spacing.key.as_ref();
        if key.is_some_and(|id| !ids.contains(id)) || (gap.is_some() && key.is_none()) {
            return Err(STALE);
        }
        let run = measure(s.committed(), &ids, axis);
        Ok(run
            .offsets(key.map(String::as_str), gap)
            .into_iter()
            .flat_map(|(id, by)| translate(s, &[id.to_owned()], by))
            .collect())
    };
    match commands() {
        Ok(commands) if !done => {
            s.preview(commands);
            true
        }
        Ok(commands) => {
            let label = match axis {
                Axis::Horizontal => "Distribute horizontal spacing",
                Axis::Vertical => "Distribute vertical spacing",
            };
            s.apply_spacing(base, label, commands)
        }
        Err(message) => {
            s.cancel_preview();
            s.fail(t("Spacing didn’t change"), t(message));
            false
        }
    }
}

pub fn distribute(s: &mut Ink, axis: Axis) {
    if s.finish_drafts() && ready(s).is_ok() {
        edit(s, s.revision(), &s.selection.clone(), axis, None, true);
    }
}

pub fn start(s: &Ink, axis: Axis) -> Option<f32> {
    let ids = layers(s.committed(), &s.selection).ok()?;
    Some(measure(s.committed(), &ids, axis).average_gap() as f32)
}

pub fn controls(s: &Ink, layer: &mut Vec<El>, align: El) -> El {
    if s.selection.len() < 2 {
        return align;
    }
    let more = mini("align-more".into(), &icons::MORE, "More actions", |s, _| {
        if s.finish_drafts() {
            s.spacing.open = !s.spacing.open;
            s.spacing.key = None;
        }
    })
    .expanded(s.spacing.open)
    .size(CONTROL, CONTROL)
    .fill(ink().field);
    let k = &*kit();
    let mut body = col()
        .key("spacing-actions")
        .fill(k.c.bg_base)
        .gap(space::ROW)
        .child(
            row()
                .gap(space::ROW)
                .child(align.grow(1.).min_w(0.))
                .child(more),
        );
    if !s.spacing.open {
        return body;
    }
    let ids = match layers(s.shown(), &s.selection) {
        Ok(ids) => ids,
        Err(message) => return body.child(super::note(message)),
    };
    let actions = action_choices(
        s,
        "distribute",
        &[
            (&icons::DISTRIBUTE_X, "distribute-horizontal-spacing"),
            (&icons::DISTRIBUTE_Y, "distribute-vertical-spacing"),
        ],
    );
    body = body.child(
        row()
            .gap(space::ROW)
            .items_center()
            .child(
                text(t("Distribute spacing"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(actions.w(if widgets::is_tight() { 74. } else { 110. })),
    );
    let names = ids
        .iter()
        .map(|id| s.shown().node(id).unwrap().name.as_str());
    let mut counts = std::collections::HashMap::new();
    for name in names.clone() {
        *counts.entry(name).or_insert(0) += 1;
    }
    let labels: Vec<_> = ids
        .iter()
        .zip(names)
        .map(|(id, name)| {
            if name.is_empty() {
                id.clone()
            } else if counts[name] > 1 || name == t("None") {
                format!("{name} ({id})")
            } else {
                name.to_owned()
            }
        })
        .collect();
    let mut options = vec![("", t("None"))];
    options.extend(
        ids.iter()
            .zip(&labels)
            .map(|(id, label)| (id.as_str(), label.as_str())),
    );
    let key = s.spacing.key.as_ref().filter(|id| ids.contains(id));
    body = body.child(widgets::select_names(
        s,
        layer,
        "spacing-key",
        "Key object",
        &options,
        Some(key.map_or("", String::as_str)),
        |s, id, _| {
            if s.finish_drafts() {
                s.spacing.key = (!id.is_empty()).then(|| id.to_owned());
                super::refresh(s);
            }
        },
    ));
    if key.is_some() {
        body = body.child(pair(
            field(s, X, "X gap", "Horizontal gap"),
            field(s, Y, "Y gap", "Vertical gap"),
        ));
    }
    body
}
