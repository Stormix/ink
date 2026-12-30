//! Clips that a 3D model is held in. The reference is **Clips** in `design/3D model.ink`.

use ink_model::{Animated, MODEL_POSES, ModelPose, ModelView};
use rune::{El, row, text};

use super::{
    artwork::chooser,
    field::{Field, build},
    model::{Knob, change_view},
    paints::note,
    stack::{Spot, source_path},
};
use crate::{icons, motion, settings::t, state::Ink, theme::kit, widgets::mini};

/// Nothing for a model without clips, or for several layers, which can hold different ones.
pub fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, view: &ModelView) -> Vec<El> {
    let node = s.single().and_then(|id| s.shown().node(id));
    let (Some(node), Some(Ok(model))) = (node, s.shown().scene.opened_model(&view.asset)) else {
        return vec![];
    };
    let clips: Vec<_> = model.clips().collect();
    if clips.is_empty() && view.poses.is_empty() {
        return vec![];
    }
    let k = &*kit();
    let mut out = vec![text(t("Clips")).font(k.ty.ui).color(k.c.text_muted)];
    for (index, ModelPose { clip: name, .. }) in view.poses.iter().enumerate() {
        let known = clips.iter().find(|clip| clip.name == *name);
        let field = Field::Model(spot, Knob::Pose(index as u8));
        let position = build(
            s,
            field,
            &format!("{name} %"),
            "How far into the clip, in percent",
        );
        let mut line = row()
            .gap(4.)
            .items_center()
            .child(position.grow(1.).min_w(0.));
        let path = source_path(node, spot);
        let property = path.map(|path| Animated::new(&format!("{path}.model.poses.{name}.at")));
        if let (Some(clip), Some(Ok(property))) = (known, property) {
            let ms = clip.ms;
            line = line.child(mini(
                format!("clip/{name}/play"),
                &icons::PLAY,
                "Play on the timeline",
                move |s, _| motion::timeline::play_through(s, &property, ms),
            ));
        }
        let gone = name.clone();
        line = line.child(mini(
            format!("clip/{name}/remove"),
            &icons::MINUS,
            "Remove clip",
            move |s, _| {
                change_view(s, spot, |model| {
                    let before = model.poses.len();
                    model.poses.retain(|pose| pose.clip != gone);
                    model.poses.len() < before
                });
            },
        ));
        out.push(line);
        if known.is_none() {
            out.push(note(t("The model no longer has this clip.")));
        }
    }
    let is_held = |name: &str| view.poses.iter().any(|pose| pose.clip == name);
    let free = clips.iter().filter(|clip| !is_held(&clip.name));
    let free: Vec<_> = free
        .map(|clip| (clip.name.clone(), clip.name.clone()))
        .collect();
    if !free.is_empty() && view.poses.len() < MODEL_POSES {
        let choose = move |s: &mut Ink, name: &str| {
            change_view(s, spot, |model| {
                model.poses.push(ModelPose {
                    clip: name.to_owned(),
                    at: 0.,
                });
                true
            });
        };
        out.push(chooser(s, layer, "model-clip", "Add a clip", free, choose));
    }
    out
}
