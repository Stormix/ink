//! 3D model fills: choosing a file, the camera and light in the inspector, and turning the model
//! on the canvas. The reference is `design/3D model.ink`.

use std::collections::HashMap;

use ink_model::{
    Asset, Command, MODEL_LENGTH, MODEL_LENSES, MODEL_LIGHT_PITCH, MODEL_PITCH, ModelCamera,
    ModelView, Paint, Source,
};
use rune::{El, FileDialogOptions, Tx, WakeKey, row, text};

use super::{
    Spot, Stack, action, artwork, clips,
    field::{Field, build},
    glyphs,
    handles::{self, Mode},
    images,
    paints::{change_source, handle_toggle, note},
    picker,
    shaders::Target,
    stack::{edit_paint, paint, paints, size},
};
use crate::{
    blender,
    files::{self, OpenedModel},
    overlay::number,
    settings::{t, tf},
    shapes::turned,
    state::{Ink, Shown, new_id},
    tabs,
    theme::kit,
    widgets::{CONTROL, control_inset, is_tight, mini, pair, word_pair},
};

/// How far a drag across the whole layer turns the model, in degrees.
const SWEEP: f32 = 240.;
/// Percent, where 100 fits the whole model in.
const ZOOMS: std::ops::RangeInclusive<f32> = 5.0..=2000.;
/// Scrolling that rests this long, in seconds, becomes one undo step.
const REST: f64 = 0.4;
const ZOOMED: WakeKey = WakeKey::new(0x7a6f_6f6d);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    Yaw,
    Pitch,
    Lens,
    Zoom,
    Blur,
    Focus,
    LightYaw,
    LightPitch,
    Color,
    Strength,
    Fill,
    Shadow,
    /// The moment of a clip, by its place in the list.
    Pose(u8),
}

/// Scrolling over a model that isn't an undo step yet.
#[derive(Clone, Copy)]
pub struct Scrolled {
    spot: Spot,
    factor: f32,
    until: f64,
}

fn view(paint: &mut Paint) -> Option<&mut ModelView> {
    match &mut paint.source {
        Source::Model { model } => Some(model),
        _ => None,
    }
}

/// The camera as it is drawn, and how far one that fits the whole model in would be.
fn camera(shown: &Shown, view: &ModelView, size: [f32; 2]) -> Option<(ink_scene::Camera, f32)> {
    let model = shown.scene.opened_model(&view.asset)?.as_ref().ok()?;
    let aspect = size[0] / size[1].max(1e-3);
    let fitted = ModelCamera {
        distance: None,
        ..view.camera.clone()
    };
    let at = |camera| ink_scene::model_camera(camera, model.bounds(), aspect);
    Some((at(&view.camera), at(&fitted).distance))
}

/// Keeps a camera where it is, so that turning it neither moves nor resizes the model.
fn hold(view: &mut ModelView, camera: ink_scene::Camera) {
    let tenth = |angle: f32| (angle * 10.).round() / 10.;
    let near = |at: f32| at.clamp(-MODEL_LENGTH, MODEL_LENGTH);
    view.camera = ModelCamera {
        yaw: turned(tenth(camera.yaw)),
        pitch: tenth(camera.pitch).clamp(-MODEL_PITCH, MODEL_PITCH),
        lens: camera.lens,
        target: Some(camera.target.map(near)),
        distance: Some(near(camera.distance)),
        blur: camera.blur,
        focus: camera.focus,
    };
}

// Fields

pub fn read(shown: &Shown, id: &str, spot: Spot, knob: Knob) -> Option<String> {
    let mut paint = paint(shown, id, spot)?;
    let view = view(&mut paint)?;
    Some(number(match knob {
        Knob::Yaw => view.camera.yaw,
        Knob::Pitch => view.camera.pitch,
        Knob::Lens => view.camera.lens,
        Knob::Zoom => {
            let (camera, fitted) = camera(shown, view, size(shown, id))?;
            (fitted / camera.distance * 100.).round()
        }
        Knob::Blur => view.camera.blur * 100.,
        Knob::Focus => view.camera.focus * 100.,
        Knob::LightYaw => view.light.yaw,
        Knob::LightPitch => view.light.pitch,
        Knob::Color => return Some(view.light.color.clone()),
        Knob::Strength => view.light.strength * 100.,
        Knob::Fill => view.light.fill * 100.,
        Knob::Shadow => view.light.shadow * 100.,
        Knob::Pose(index) => view.poses.get(usize::from(index))?.at * 100.,
    }))
}

pub fn write(s: &Ink, ids: &[String], spot: Spot, knob: Knob, value: f32) -> Vec<Command> {
    let shown = s.committed();
    let share = (value / 100.).max(0.);
    edit_paint(s, ids, spot, |paint, size| {
        let Some(view) = view(paint) else {
            return false;
        };
        match knob {
            Knob::Yaw => view.camera.yaw = turned(value),
            Knob::Pitch => view.camera.pitch = value.clamp(-MODEL_PITCH, MODEL_PITCH),
            Knob::Lens => {
                let before = camera(shown, view, size);
                view.camera.lens = value.clamp(*MODEL_LENSES.start(), *MODEL_LENSES.end());
                // The model stays as large as it was, and only its perspective changes.
                if view.camera.distance.is_some()
                    && let Some((_, old)) = before
                    && let Some((camera, new)) = camera(shown, view, size)
                {
                    view.camera.distance = Some(camera.distance * new / old);
                }
            }
            Knob::Blur => view.camera.blur = share.min(1.),
            Knob::Focus => view.camera.focus = share.min(1.),
            Knob::Zoom => return zoom(shown, view, size, value),
            Knob::LightYaw => view.light.yaw = turned(value),
            Knob::LightPitch => {
                let [low, high] = [MODEL_LIGHT_PITCH.start(), MODEL_LIGHT_PITCH.end()];
                view.light.pitch = value.clamp(*low, *high);
            }
            Knob::Strength => view.light.strength = share.min(10.),
            Knob::Fill => view.light.fill = share.min(10.),
            Knob::Shadow => view.light.shadow = share.min(1.),
            Knob::Pose(index) => match view.poses.get_mut(usize::from(index)) {
                Some(pose) => pose.at = share.min(1.),
                None => return false,
            },
            Knob::Color => return false,
        }
        true
    })
}

pub fn write_color(s: &Ink, ids: &[String], spot: Spot, color: &str) -> Vec<Command> {
    edit_paint(s, ids, spot, |paint, _| {
        view(paint).is_some_and(|view| {
            view.light.color = color.into();
            true
        })
    })
}

fn zoom(shown: &Shown, view: &mut ModelView, size: [f32; 2], percent: f32) -> bool {
    let Some((mut camera, fitted)) = camera(shown, view, size) else {
        return false;
    };
    camera.distance = fitted / (percent.clamp(*ZOOMS.start(), *ZOOMS.end()) / 100.);
    hold(view, camera);
    true
}

// On the canvas

/// Turns or slides a model by a drag across its layer.
pub fn drag(shown: &Shown, source: &mut Source, by: [f32; 2], size: [f32; 2], slides: bool) {
    let Source::Model { model: view } = source else {
        return;
    };
    let Some((mut camera, _)) = camera(shown, view, size) else {
        return;
    };
    if slides {
        let [right, down] = [by[0] / size[0].max(1.), by[1] / size[1].max(1.)];
        camera.pan(right, down, size[0] / size[1].max(1e-3));
    } else {
        let degrees = SWEEP / size[0].max(1.);
        camera.orbit(-by[0] * degrees, by[1] * degrees);
    }
    let is_fitted = view.camera.target.is_none() && view.camera.distance.is_none();
    hold(view, camera);
    if shown.pose.is_some() && is_fitted && !slides {
        // Auto-key can only key a turn when nothing else about the camera changes.
        (view.camera.target, view.camera.distance) = (None, None);
    }
}

/// The fill whose model is being turned on the canvas.
pub fn turning(s: &Ink) -> Option<Spot> {
    let tool = handles::current(s).filter(|tool| tool.mode == Mode::Model)?;
    match tool.target {
        Target::Paint(spot) => Some(spot),
        Target::Effect(_) => None,
    }
}

/// Zooms the model that is being turned instead of the canvas. False when the pointer is
/// somewhere else.
pub fn wheel(s: &mut Ink, at: [f32; 2], turn: f32, tx: &mut Tx) -> bool {
    let Some(spot) = turning(s).filter(|_| handles::is_over(s, at)) else {
        return false;
    };
    // The drag goes on from the camera it began with.
    if s.ext.appearance.drag.is_some() {
        return true;
    }
    let before = s.ext.appearance.scrolled.filter(|old| old.spot == spot);
    let factor = before.map_or(1., |old| old.factor) * (turn * 0.0025).exp();
    let until = tx.clock() + REST;
    s.ext.appearance.scrolled = Some(Scrolled {
        spot,
        factor,
        until,
    });
    let commands = zoomed(s, spot, factor);
    s.preview(commands);
    tx.wake_at_key(ZOOMED, until);
    true
}

fn zoomed(s: &Ink, spot: Spot, factor: f32) -> Vec<Command> {
    let shown = s.committed();
    edit_paint(s, &s.selection, spot, |paint, size| {
        let Some(view) = view(paint) else {
            return false;
        };
        let Some((camera, fitted)) = camera(shown, view, size) else {
            return false;
        };
        zoom(shown, view, size, fitted / camera.distance * 100. * factor)
    })
}

/// Turns scrolling that has stopped into an undo step.
pub fn poll(s: &mut Ink, now: f64) -> bool {
    let is_over = |scrolled: &Scrolled| now >= scrolled.until;
    let ends = s.ext.appearance.scrolled.as_ref().is_some_and(is_over);
    if ends {
        settle(s);
    }
    ends
}

/// Commits scrolling at once. It belongs to the tab in front.
pub fn settle(s: &mut Ink) {
    if tabs::is_background(s) {
        return;
    }
    if let Some(Scrolled { spot, factor, .. }) = s.ext.appearance.scrolled.take() {
        if (factor - 1.).abs() < 0.005 {
            return s.cancel_preview();
        }
        let commands = zoomed(s, spot, factor);
        s.apply(action(spot.stack), commands);
    }
}

/// How to turn a model, below it for as long as that is possible.
pub fn hint(s: &Ink) -> Option<El> {
    turning(s)?;
    let k = &*kit();
    let bounds = s.bounds(&s.selection)?;
    let [x, y] = s.view.to_screen(ink_model::Point {
        x: bounds.x + bounds.width / 2.,
        y: bounds.y + bounds.height,
    });
    const WIDTH: f32 = 420.;
    let label = text(t(
        "Drag to turn. Shift-drag to move. Scroll to zoom. Esc when done.",
    ));
    Some(
        row()
            .key("model-hint")
            .absolute(x - WIDTH / 2., y + 12.)
            .w(WIDTH)
            .justify_center()
            .child(
                row()
                    .h(CONTROL)
                    .px(control_inset())
                    .items_center()
                    .radius(k.radius.sm)
                    .fill(k.c.bg_base)
                    .child(label.font(k.ty.ui).color(k.c.text_base)),
            ),
    )
}

pub fn change_view(s: &mut Ink, spot: Spot, edit: impl Fn(&mut ModelView) -> bool) {
    change_source(s, spot, |source, _| match source {
        Source::Model { model } => edit(model),
        _ => false,
    });
}

// Inspector

pub fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, view: &ModelView) -> Vec<El> {
    let k = &*kit();
    let heading = |label| text(t(label)).font(k.ty.ui).color(k.c.text_muted);
    let mut camera = row()
        .gap(4.)
        .items_center()
        .child(heading("Camera").grow(1.))
        .child(handle_toggle(s, spot, Mode::Model, "Turn on the canvas"));
    if view.camera.target.is_some() || view.camera.distance.is_some() {
        camera = camera.child(mini(
            "model-fit".into(),
            &glyphs::FIT,
            "Fit the whole model",
            move |s, _| {
                change_view(s, spot, |model| {
                    let target = model.camera.target.take().is_some();
                    model.camera.distance.take().is_some() || target
                });
            },
        ));
    }
    let field = |knob, label, help| build(s, Field::Model(spot, knob), label, help);
    let mut out = vec![
        camera,
        word_pair(
            field(Knob::Yaw, "Turn °", "Camera around the model in degrees"),
            field(Knob::Pitch, "Tilt °", "Camera above the ground in degrees"),
        ),
        word_pair(
            field(Knob::Lens, "Lens mm", "Focal length in millimeters"),
            field(Knob::Zoom, "Zoom %", "Zoom in percent"),
        ),
        word_pair(
            field(
                Knob::Blur,
                "Blur %",
                "How soft things out of focus get, in percent",
            ),
            field(
                Knob::Focus,
                "Focus %",
                "What is sharp, from the nearest point at 0 to the farthest at 100",
            ),
        ),
        heading("Light"),
        picker::color(s, layer, Field::Model(spot, Knob::Color)),
        word_pair(
            field(
                Knob::LightYaw,
                "Turn °",
                "Light around the model in degrees",
            ),
            field(
                Knob::LightPitch,
                "Height °",
                "Light above the ground in degrees",
            ),
        ),
        word_pair(
            field(Knob::Strength, "Strength %", "Light strength in percent"),
            field(Knob::Fill, "Studio %", "Studio brightness in percent"),
        ),
        if is_tight() {
            field(Knob::Shadow, "Shadow %", "Ground shadow in percent")
        } else {
            pair(
                field(Knob::Shadow, "Shadow %", "Ground shadow in percent"),
                row(),
            )
        },
    ];
    out.extend(clips::settings(s, layer, spot, view));
    out.extend(artwork::settings(s, layer, spot, view));
    if blender::is_linked(&view.asset) {
        out.push(
            row()
                .gap(4.)
                .items_center()
                .child(heading("Linked to Blender").grow(1.))
                .child(mini(
                    "model-unlink".into(),
                    &glyphs::UNLINK,
                    "Unlink from Blender",
                    move |s, _| unlink(s, spot),
                )),
        );
    }
    match s.shown().scene.opened_model(&view.asset) {
        Some(Ok(model)) if !model.missing().is_empty() => {
            let missing: Vec<_> = model.missing().iter().map(|name| t(name)).collect();
            out.push(note(&tf("Not shown: {0}", &[&missing.join(", ")])));
        }
        Some(Err(error)) => out.push(note(error)),
        Some(Ok(_)) => {}
        None => {
            let link = s.link.clone();
            s.shown().scene.want_model(&view.asset, move || link.wake());
        }
    }
    out
}

/// Puts a model from a file in a paint. One that is there already keeps its camera and light.
pub fn choose(s: &mut Ink, spot: Spot, tx: &mut Tx) {
    let target = images::Target::new(s, spot);
    let kinds = files::MODELS.iter().map(|kind| kind.to_string());
    let options = FileDialogOptions {
        title: t("Fill with 3D model").into(),
        filters: vec![(t("3D models").into(), kinds.collect())],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => return s.fail("The file dialog couldn’t open", error.to_string()),
        };
        s.link.run(
            move || files::read_model(&path),
            move |s, read, _| {
                tabs::with(s, target.tab, |s| put(s, &target, read));
            },
        );
    });
}

fn put(s: &mut Ink, target: &images::Target, read: Result<(Asset, OpenedModel), String>) {
    let failure = "The model couldn’t be used";
    let (asset, _opened) = match read {
        Ok(read) => read,
        Err(error) => return s.fail(failure, error),
    };
    let id = new_id("asset");
    let assets = vec![(id.clone(), asset)];
    images::put_source(s, target, ["Fill with 3D model", failure], assets, |old| {
        let mut model = match old {
            Source::Model { model } => model.clone(),
            _ => ModelView::new(String::new()),
        };
        model.asset.clone_from(&id);
        Source::Model { model }
    });
}

/// Gives the selected layers copies of their models that Blender no longer updates.
fn unlink(s: &mut Ink, spot: Spot) {
    let target = images::Target::new(s, spot);
    let mut copies = HashMap::new();
    for id in &s.selection {
        let mut paint = paint(s.committed(), id, spot);
        let Some(view) = paint.as_mut().and_then(view) else {
            continue;
        };
        if blender::is_linked(&view.asset) {
            let copy = || new_id("asset");
            copies.entry(view.asset.clone()).or_insert_with(copy);
        }
    }
    let assets = &s.full().assets;
    let assets = copies
        .iter()
        .filter_map(|(old, new)| Some((new.clone(), assets.get(old)?.clone())))
        .collect();
    let label = ["Unlink from Blender", "The model couldn’t be unlinked"];
    images::put_source(s, &target, label, assets, |source| {
        let mut source = source.clone();
        if let Source::Model { model } = &mut source
            && let Some(copy) = copies.get(&model.asset)
        {
            model.asset.clone_from(copy);
        }
        source
    });
}

/// The top visible fill of the selected layer, when that is a model.
fn turnable(s: &Ink) -> Option<Spot> {
    let id = s.single().filter(|id| !s.shown().is_locked(id))?;
    let shown = s.shown();
    let fills = paints(shown.node(id)?, size(shown, id), Stack::Fill);
    let is_model = |paint: &Paint| paint.visible && matches!(paint.source, Source::Model { .. });
    Some(Spot {
        stack: Stack::Fill,
        index: fills.iter().rposition(is_model)?,
    })
}

pub fn can_turn(s: &Ink) -> bool {
    turnable(s).is_some()
}

/// Starts turning the model of the selected layer. False when it has none.
pub fn turn_selected(s: &mut Ink) -> bool {
    let spot = turnable(s);
    if let Some(spot) = spot {
        handles::start(s, spot, Mode::Model);
    }
    spot.is_some()
}
