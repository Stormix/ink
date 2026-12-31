//! Timeline controls for Wet ink. The full animation inspector is available from Motion.

use ink_model::{Animated, Endless, Repeat};
use rune::{El, Tx, el, row, text};
use rune_kit::{ButtonVariant, Menu, MenuItem, Placement, Popover};
use serde_json::{Value, json};

use super::{
    ADD, HEADER, Of, Sizes, add_track, animation, auto_key, change, checks, focus, keys, lanes,
    own, toggle,
};
use crate::{
    icons,
    settings::{t, tf, tn},
    state::{Ink, Open, patch},
    theme::{kit, menu_kit},
    wet::Pours,
    widgets::{Button, accent_button, mini, mini_action},
};

const REPEAT: &str = "timeline-loop";
const CHECK: &str = "timeline-summary";
const PROPERTIES: [(&str, &str); 5] = [
    ("y", "Down"),
    ("x", "Across"),
    ("scale", "Scale"),
    ("rotation", "Turn"),
    ("opacity", "Opacity"),
];

pub(super) fn label(property: &Animated) -> Option<&'static str> {
    PROPERTIES
        .iter()
        .find_map(|&(id, name)| (id == property.as_str()).then_some(name))
}

pub(super) fn header(
    s: &Ink,
    layer: &mut Vec<El>,
    sizes: Sizes,
    play: Option<El>,
    time: El,
    length: Option<El>,
) -> El {
    let k = &*kit();
    let advanced = s.ext.motion.timeline.shows_side || checks::is_open(s);
    let motion = Button::new(t("Motion"))
        .variant(ButtonVariant::Ghost)
        .pressed(advanced)
        .help(t("Animation settings and more properties"))
        .on_press(|s: &mut Ink| {
            if checks::is_open(s) {
                checks::close(s);
            } else {
                let timeline = &mut s.ext.motion.timeline;
                timeline.shows_side = !timeline.shows_side;
                timeline.picks = None;
            }
        })
        .build(k)
        .key("timeline/side")
        .h(28.);
    let wide = sizes.width >= 700.;
    let mut bar = row()
        .w_full()
        .h(HEADER)
        .shrink_by(0.)
        .pl(8.)
        .pr(10.)
        .gap(6.)
        .items_center()
        .border_sides([1., 0., 1., 0.], k.c.border_base)
        .child(motion)
        .children(play.map(|p| p.size(24., 28.)));
    if advanced {
        bar = bar.children(mini_action(&icons::STOP, "stop-motion"));
    }
    bar = bar.child(time.size(46., HEADER - 2.).shrink_by(0.));
    if wide {
        bar = bar.children(length);
    }
    if !advanced {
        bar = bar.children(repeat(s, layer));
    }
    bar = bar.child(auto_key(s, !wide)).child(el().grow(1.));
    if advanced {
        bar = bar
            .child(checks::switch(s))
            .child(super::add_menu(s, layer, 32.));
    } else {
        bar = bar.child(summary(s, layer)).child(animate(s, layer, wide));
    }
    bar.child(
        mini(
            "timeline/close".into(),
            &icons::CLOSE,
            "Close timeline",
            toggle,
        )
        .size(24., 28.),
    )
}

fn repeat(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let of = focus(s)?;
    let repeat = animation(s, &of)?.repeat;
    let open = s.open == Some(Open::Select(REPEAT));
    let caption = match repeat {
        Repeat::Times(n) => tn(n as usize, "Once", "{0} times"),
        Repeat::Endless(_) => t("Again and again").to_owned(),
    };
    let k = &*kit();
    let trigger = k
        .interactive(row().key("timeline/repeat").h(28.).px(8.).center())
        .role("button")
        .label(t("Repeat"))
        .help(t("Repeat"))
        .child(text(caption).font(k.ty.ui).color(k.c.text_muted));
    let mut menu = Menu::new(REPEAT)
        .label(t("Repeat"))
        .trigger(trigger)
        .open(open)
        .placement(Placement::TopStart)
        .min_width(170.)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(REPEAT)))
        .on_close(|s: &mut Ink| s.open = None);
    for (name, value) in [
        ("Once", Repeat::Times(1)),
        ("Again and again", Repeat::Endless(Endless::Forever)),
    ] {
        let of = of.clone();
        menu = menu.item(MenuItem::new(t(name)).checked(value == repeat).on_select(
            move |s: &mut Ink| {
                s.open = None;
                change(s, &of, "Change repeat", |animation| {
                    animation.repeat = value
                });
            },
        ));
    }
    Some(menu.pour_up(&menu_kit(), layer))
}

fn summary(s: &Ink, layer: &mut Vec<El>) -> El {
    let open = s.open == Some(Open::Select(CHECK));
    let trigger = Button::new(t("Check motion"))
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(CHECK)))
        .build(&kit())
        .key("timeline/checks")
        .h(28.);
    let mut panel = Popover::new(CHECK)
        .label(t("Check motion"))
        .trigger(trigger)
        .open(open)
        .placement(Placement::TopEnd)
        .width(300.)
        .padding(0.)
        .gutter(8.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        panel = panel.child(checks::reading(s));
    }
    panel.pour_up(&kit(), layer)
}

fn animate(s: &Ink, layer: &mut Vec<El>, wide: bool) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(ADD));
    let node = s.single().and_then(|id| s.shown().node(id));
    let caption = match node {
        Some(node) if wide => tf("Animate {0}", &[&node.name]),
        _ => t("Animate").to_owned(),
    };
    let trigger = accent_button(row().key("timeline/add").h(28.).px(10.).center())
        .max_w(if wide { 160. } else { 90. })
        .role("button")
        .label(caption.clone())
        .help(caption.clone())
        .child(
            text(caption)
                .font(k.ty.ui_medium)
                .color(k.c.submit_fg)
                .truncate(),
        );
    let mut menu = Menu::new(ADD)
        .label(t("Animate a property"))
        .trigger(trigger)
        .open(open)
        .placement(Placement::TopEnd)
        .min_width(190.)
        .on_toggle(move |s: &mut Ink| {
            if open {
                s.open = None;
            } else if let Some(id) = s.single() {
                if s.shown().is_locked(id) {
                    let name = s.shown().node(id).map_or(id, |n| n.name.as_str());
                    s.say(tf("{0} is locked", &[name]), "");
                } else {
                    s.open = Some(Open::Select(ADD));
                }
            } else {
                s.say(t("Select one layer to animate it"), "");
            }
        })
        .on_close(|s: &mut Ink| s.open = None);
    if let Some(node) = node.filter(|_| open) {
        let motion = &node.design.motion;
        for (path, name) in PROPERTIES {
            let Ok(property) = Animated::new(path) else {
                continue;
            };
            let existing = keys::known(motion).find_map(|(name, animation)| {
                let track = animation.track(&property)?;
                let first = if animation.direction == ink_model::Playback::Reverse {
                    track.keys.len().checked_sub(1)?
                } else {
                    0
                };
                Some((
                    Of {
                        layer: node.id.clone(),
                        name: name.clone(),
                    },
                    first,
                ))
            });
            let mut item = MenuItem::new(t(name)).key(format!("animate-{path}"));
            if existing.is_some() {
                item = item.shortcut(t("Moves"));
            }
            menu = menu.item(item.on_select_tx(move |s: &mut Ink, tx: &mut Tx| {
                s.open = None;
                if let Some((of, first)) = &existing {
                    s.ext.motion.timeline.toggled.remove(&of.layer);
                    lanes::show(s, of, &property, *first);
                } else {
                    add_track(s, &property);
                }
                tx.focus(super::PANEL, false);
            }));
        }
        if keys::known(motion).next().is_some() {
            let id = node.id.clone();
            menu = menu.separator().item(
                MenuItem::new(t("Stop moving"))
                    .key("stop-moving")
                    .icon(&icons::TRASH)
                    .on_select(move |s: &mut Ink| {
                        s.open = None;
                        if !s.finish_drafts() || s.shown().is_locked(&id) {
                            return;
                        }
                        let Some(node) = s.shown().node(&id) else {
                            return;
                        };
                        let entries: serde_json::Map<String, Value> =
                            keys::known(&node.design.motion)
                                .map(|(name, _)| (name.clone(), Value::Null))
                                .collect();
                        if entries.is_empty() {
                            return;
                        }
                        let fields = patch([("design", json!({ "motion": entries }))]);
                        let commands = own(s, &id, fields);
                        if s.apply_from(s.revision(), "Stop moving", commands) {
                            s.ext.motion.timeline.picks = None;
                        }
                    }),
            );
        }
    }
    menu.pour_up(&menu_kit(), layer)
}
