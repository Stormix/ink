//! The Motion blur section, for the smear over a finished layer.

use ink_model::{Command, MotionBlur, Patch};
use rune::El;
use serde_json::json;

use super::{
    act,
    field::{Field, linked},
    paints::eye,
};
use crate::{
    icons,
    state::Ink,
    widgets::{mini, section, word_pair},
};

pub fn edit(
    s: &Ink,
    ids: &[String],
    edit: impl Fn(&mut Option<MotionBlur>) -> bool,
) -> Vec<Command> {
    let one = |id: &String| {
        let mut blur = s.committed().node(id)?.appearance.motion_blur;
        if !edit(&mut blur) {
            return None;
        }
        let look = json!({ "motion_blur": blur });
        Some(s.set(id, Patch::from_iter([("appearance".to_owned(), look)])))
    };
    ids.iter().filter_map(one).flatten().collect()
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> El {
    let shown = s.shown();
    let nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let blurs: Option<Vec<_>> = nodes.map(|node| node.appearance.motion_blur).collect();
    let Some(blurs) = blurs else {
        let add = mini(
            "add-motion-blur".into(),
            &icons::PLUS,
            "Add motion blur",
            |s, _| {
                act(s, "Add motion blur", |s, ids| {
                    edit(s, ids, |blur| {
                        let missing = blur.is_none();
                        blur.get_or_insert_default();
                        missing
                    })
                });
            },
        );
        return section("Motion blur", vec![add], vec![]);
    };
    let visible = blurs.iter().any(|blur| blur.visible);
    let show = eye("motion-blur-eye".into(), visible, move |s| {
        act(s, "Change motion blur", |s, ids| {
            edit(s, ids, |blur| {
                blur.as_mut().is_some_and(|blur| {
                    blur.visible = !visible;
                    true
                })
            })
        });
    });
    let remove = mini(
        "remove-motion-blur".into(),
        &icons::MINUS,
        "Remove",
        |s, _| {
            act(s, "Remove motion blur", |s, ids| {
                edit(s, ids, |blur| blur.take().is_some())
            });
        },
    );
    let body = word_pair(
        linked(
            s,
            layer,
            Field::MotionLength,
            "Length",
            "How far the layer smears",
        ),
        linked(
            s,
            layer,
            Field::MotionAngle,
            "∠",
            "Direction of the motion blur",
        ),
    );
    section("Motion blur", vec![show, remove], vec![body])
}
