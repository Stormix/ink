//! Motion styles in the timeline: which one an animation follows, and what it plays for people who
//! ask for less motion. The reference is `design/Motion styles.ink`.

use ink_model::{
    Animation, AtRest, Command, MotionLink, MotionStyle, ReducedMotion, Repeat, SharedAnimation,
};
use rune::{El, Tx, row};
use serde_json::{Value, json};

use super::{What, editable, item, menu, run, start, value};
use crate::{
    motion::timeline::title,
    overlay::number,
    settings::{t, tf},
    state::Ink,
    widgets::select,
};

/// How many properties a summary names.
const NAMED: usize = 3;

fn shared<'a>(s: &'a Ink, id: &str, animation: &str) -> Option<&'a SharedAnimation> {
    s.shown().node(id)?.design.shared_motion.get(animation)
}

fn known<'a>(s: &'a Ink, name: &str) -> Option<&'a MotionStyle> {
    s.full().design.motion_styles.get(name)?.known()
}

/// The motion styles this version can play.
pub fn names(s: &Ink) -> Vec<String> {
    let styles = s.full().design.motion_styles.iter();
    let known = styles.filter(|(_, style)| style.known().is_some());
    known.map(|(name, _)| name.clone()).collect()
}

/// Whether it comes from a library, whose next refresh would undo a change made here.
fn is_copied(s: &Ink, name: &str) -> bool {
    let mut links = s.full().design.libraries.keys();
    links.any(|id| {
        let short = name.strip_prefix(id.as_str());
        short.is_some_and(|short| short.starts_with('/'))
    })
}

/// Adds the animation of a style to the selected layer.
pub fn add(s: &mut Ink, name: &str) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    run(s, "Use motion style", |doc| {
        doc.apply_motion_style(&id, None, name, None)
    });
}

/// What to store for an animation that was edited in the timeline. It goes on following its style
/// when only its delay is different.
pub fn stored(s: &mut Ink, id: &str, animation: &str, to: Option<&Animation>) -> Value {
    let Some(to) = to else {
        return Value::Null;
    };
    let node = s.committed().node(id);
    let shared = node.and_then(|node| node.design.shared_motion.get(animation));
    let Some(name) = shared.map(|own| own.style.clone()) else {
        return json!(to);
    };
    if let Some(style) = known(s, &name) {
        let waits = to.delay_ms != style.animation.delay_ms;
        let link = MotionLink {
            style: name.clone(),
            delay_ms: waits.then_some(to.delay_ms),
        };
        if link.animation(style) == *to {
            return json!(link);
        }
    }
    s.ext.design.left_motion = Some([id.to_owned(), animation.to_owned(), name]);
    json!(to)
}

/// The style that an animation followed before it was changed by hand.
fn before(s: &Ink, id: &str, animation: &str) -> Option<String> {
    let left = s.ext.design.left_motion.as_ref();
    let left = left.filter(|[layer, own, _]| layer == id && own == animation);
    let left = left.map(|[_, _, style]| style.clone());
    // An animation is called after the style it began with.
    let named = || {
        let mut names = names(s).into_iter();
        names.find(|name| name.rsplit('/').next() == Some(animation))
    };
    left.filter(|name| known(s, name).is_some())
        .or_else(named)
        .filter(|name| !is_copied(s, name))
}

/// What a style does, in a few words.
fn summary(s: &Ink, id: &str, style: &MotionStyle) -> String {
    let node = s.shown().node(id);
    let animation = &style.animation;
    let tracks = animation.tracks.iter().take(NAMED);
    let mut properties: Vec<String> = tracks
        .map(|track| match node {
            Some(node) => title(node, &track.property),
            None => track.property.to_string(),
        })
        .collect();
    if animation.tracks.len() > NAMED {
        properties.push("…".into());
    }
    let words = [properties.join(", "), number(animation.ms)];
    let words = [words[0].as_str(), words[1].as_str()];
    match animation.repeat {
        Repeat::Endless(_) => tf("{0} in {1} ms, forever", &words),
        Repeat::Times(_) => tf("{0} in {1} ms", &words),
    }
}

/// Which style an animation follows, and what plays instead for less motion.
pub fn rows(s: &Ink, layer: &mut Vec<El>, id: &str, animation: &str) -> Vec<El> {
    let mut out = vec![picker(s, layer, id, animation)];
    let follows = shared(s, id, animation).and_then(|own| {
        let style = known(s, &own.style)?;
        Some((own.style.clone(), style))
    });
    if let Some((name, style)) = follows {
        out.push(reduced(s, layer, name, style));
    }
    out
}

fn picker(s: &Ink, layer: &mut Vec<El>, id: &str, animation: &str) -> El {
    let current = shared(s, id, animation).map(|own| own.style.clone());
    let place = || (id.to_owned(), animation.to_owned());
    let naming = What::NewMotion(id.to_owned(), animation.to_owned());
    let renaming = current.clone().map(What::MotionStyle);
    let typing = s.ext.design.editing.as_ref().map(|editing| &editing.what);
    if typing == Some(&naming) {
        return editable(s, naming, "", t("Style name"));
    }
    if let Some(renaming) = renaming.filter(|what| typing == Some(what)) {
        return editable(s, renaming, "", t("Style name"));
    }
    let shown = current.as_deref().unwrap_or(t("None"));
    menu(
        s,
        layer,
        "motion-style".into(),
        t("Motion style"),
        value(t("Style"), shown),
        |mut menu| {
            let all = names(s);
            for name in &all {
                let Some(style) = known(s, name) else {
                    continue;
                };
                let (chosen, (layer, own)) = (name.clone(), place());
                let pick = move |s: &mut Ink, _: &mut Tx| {
                    run(s, "Use motion style", |doc| {
                        doc.apply_motion_style(&layer, Some(&own), &chosen, None)
                    });
                };
                menu = menu.item(
                    item(name.clone(), pick)
                        .description(summary(s, id, style))
                        .checked(current.as_ref() == Some(name)),
                );
            }
            if !all.is_empty() {
                menu = menu.separator();
            }
            let what = naming.clone();
            menu = menu.item(item(t("Create style…"), move |s, tx| {
                start(s, what.clone(), String::new(), tx);
            }));
            let Some(name) = current.clone() else {
                let Some(name) = before(s, id, animation) else {
                    return menu;
                };
                let (id, animation) = place();
                let label = tf("Update {0} from this layer", &[&name]);
                return menu.item(item(label, move |s, _| {
                    run(s, "Update motion style", |doc| {
                        doc.update_motion_style(&name, &id, &animation)
                    });
                }));
            };
            let own = !is_copied(s, &name);
            if own {
                let from = name.clone();
                menu = menu.item(item(t("Rename style…"), move |s, tx| {
                    start(s, What::MotionStyle(from.clone()), from.clone(), tx);
                }));
            }
            let (id, animation) = place();
            menu = menu.item(item(t("Detach, and keep the motion"), move |s, _| {
                run(s, "Detach motion style", |doc| {
                    doc.detach_motion_style(&id, &animation)
                });
            }));
            if own {
                menu = menu.item(item(t("Delete style"), move |s, _| {
                    run(s, "Delete motion style", |doc| {
                        doc.delete_motion_style(&name)
                    });
                }));
            }
            menu
        },
    )
}

const SAME: &str = "same";
const CALM: &str = "no_movement";
const STILL: &str = "still";
const CUSTOM: &str = "custom";

fn reduced(s: &Ink, layer: &mut Vec<El>, name: String, style: &MotionStyle) -> El {
    let current = match &style.reduced {
        None => SAME,
        Some(ReducedMotion::Rest(_)) => STILL,
        Some(_) if style.drops_movement() => CALM,
        Some(_) => CUSTOM,
    };
    let calm = style.animation.without_movement();
    let mut options = vec![(SAME, "Same motion")];
    if calm.is_some() {
        options.push((CALM, "No movement"));
    }
    options.push((STILL, "Stay still"));
    if current == CUSTOM {
        options.push((CUSTOM, "Custom"));
    }
    let pick = move |s: &mut Ink, choice: &str, _: &mut Tx| {
        if is_copied(s, &name) {
            s.say(
                t("This style comes from a library"),
                t("Change it there, or detach it from this layer first"),
            );
            return;
        }
        let reduced = match choice {
            SAME => None,
            CALM => calm.clone().map(ReducedMotion::Animation),
            STILL => Some(ReducedMotion::Rest(AtRest::Still)),
            _ => return,
        };
        run(s, "Change reduced motion", |doc| {
            doc.reduce_motion_style(&name, reduced)
        });
    };
    let choice = select(
        s,
        layer,
        "motion-reduced",
        "Reduced",
        &options,
        Some(current),
        pick,
    );
    row()
        .w_full()
        .help(t("What plays for people who ask for less motion"))
        .child(choice)
}

/// Commands for the name of a new style, or the new name of one.
pub(super) fn typed(s: &Ink, what: &What, typed: &str) -> Result<Vec<Command>, String> {
    let doc = s.full();
    match what {
        What::NewMotion(id, animation) => doc.create_motion_style(id, animation, typed),
        What::MotionStyle(from) => doc.rename_motion_style(from, typed),
        _ => Ok(vec![]),
    }
}
