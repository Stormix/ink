//! The timeline under the canvas: the layers that move, their keys, and the curve between two of
//! them. The reference is `design/Ink window layouts.ink`.

mod checks;
mod follow;
mod lanes;
mod side;

pub use checks::CHECK;
pub use follow::overlay;

use std::collections::HashSet;

use ink_model::{Animated, Animation, KeyValue, LONGEST_ANIMATION, animatable};
use ink_scene::Item;
use rune::{Cx, El, Key, KeyEvent, LiveShape, RetainedRegion, Tx, col, el, icon, row, text};
use rune_kit::{Menu, MenuItem, Placement};
use serde_json::json;

use super::{
    elapsed, is_running,
    keys::{self, Pick},
    own, seek,
};
use crate::{
    design::motion_styles,
    icons,
    overlay::number,
    prototype::{self, posing},
    settings::{Action, Group, ready, t},
    state::{Ink, Open, patch},
    theme::{kit, menu_kit},
    widgets::{keyboard_button, mini, mini_action},
};

const HEADER: f32 = 40.;
const RULER: f32 = 24.;
const ROW: f32 = 28.;
const SIDE: f32 = 216.;
/// Before the first moment and after the last one.
const LANE_INSET: f32 = 12.;
/// From here the keys and the curve fit beside each other.
const WIDE: f32 = 560.;
/// The shortest time the ruler shows, in milliseconds.
const SHORTEST: f32 = 1_000.;
const ADD: &str = "timeline-add";
const PANEL: &str = "timeline";

#[derive(Default)]
pub struct State {
    pub open: bool,
    /// Edits to layers become keys.
    pub armed: bool,
    picks: Option<Picks>,
    /// Layers that were folded or unfolded by hand. The selected ones start unfolded.
    toggled: HashSet<String>,
    /// The curve covers the keys, in a window too small for both.
    shows_side: bool,
    /// The animation whose settings show, of a layer with several.
    chosen: Option<String>,
    checks: checks::State,
    hold: Option<Hold>,
    head: LiveShape,
    time: RetainedRegion,
    values: RetainedRegion,
    /// The moment those two show.
    said: Option<f64>,
}

/// The selected keys, which belong to one animation.
#[derive(Clone, PartialEq)]
struct Picks {
    tab: u64,
    of: Of,
    keys: Vec<Pick>,
}

/// An animation by its layer and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Of {
    layer: String,
    name: String,
}

/// An animation as it was when a drag began.
#[derive(Clone)]
struct Hold {
    base: u64,
    of: Of,
    before: Animation,
}

pub const SHOW: Action = Action {
    id: "timeline",
    title: "Show timeline",
    group: Group::Canvas,
    keys: "Alt+T",
    words: "motion animation animate keyframe keys easing curve playhead",
    ready: can_show,
    run: |s, tx| toggle(s, tx),
};

pub const AUTO_KEY: Action = Action {
    id: "auto-key",
    title: "Turn automatic keys on or off",
    group: Group::Canvas,
    keys: "",
    words: "motion animation record keyframe autokey timeline",
    ready: can_show,
    run: |s, _| arm(s),
};

fn can_show(s: &Ink) -> ready::Ready {
    ready::document(s)?;
    if posing::current(s).is_some() {
        return Err("Finish editing the state first");
    }
    Ok(())
}

fn toggle(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let before = s.insets();
    let state = &mut s.ext.motion.timeline;
    state.open = !state.open;
    if !state.open {
        state.armed = false;
        state.picks = None;
        tx.blur();
    }
    s.refit_if_needed(before);
}

fn arm(s: &mut Ink) {
    if !s.finish_drafts() {
        return;
    }
    let state = &mut s.ext.motion.timeline;
    state.armed = !(state.armed && state.open);
    state.open = true;
}

pub fn is_shown(s: &Ink) -> bool {
    s.ext.motion.timeline.open
        && !s.at_home
        && posing::current(s).is_none()
        && !crate::browser::panel::is_expanded(s)
}

/// Where the parts of the panel are, and what its ruler shows.
#[derive(Clone, Copy)]
struct Sizes {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    label: f32,
    side: f32,
    /// How many milliseconds the lanes show.
    span: f32,
}

impl Sizes {
    fn of(s: &Ink) -> Option<Self> {
        let rect = s.place().timeline?;
        let width = rect.w;
        let is_wide = width >= WIDE;
        let ends = moving(s).flat_map(|item| {
            let animations = keys::known(&item.node.design.motion);
            animations.map(|(_, animation)| keys::start(animation) + animation.ms)
        });
        Some(Self {
            left: rect.x,
            top: rect.y,
            width,
            height: rect.h,
            label: if is_wide { 176. } else { 148. },
            side: if is_wide { SIDE } else { 0. },
            span: ends.fold(SHORTEST, f32::max),
        })
    }

    fn is_wide(self) -> bool {
        self.side > 0.
    }

    fn body(self) -> f32 {
        self.height - HEADER
    }

    /// The width of the rows, with their names.
    fn rows(self) -> f32 {
        self.width - self.side
    }

    fn lane(self) -> f32 {
        (self.rows() - self.label).max(LANE_INSET * 3.)
    }

    /// Points for each millisecond.
    fn scale(self) -> f32 {
        (self.lane() - LANE_INSET * 2.) / self.span
    }

    /// Where a moment is in a lane.
    fn x(self, ms: f32) -> f32 {
        LANE_INSET + ms * self.scale()
    }

    fn ms(self, x: f32) -> f32 {
        ((x - LANE_INSET) / self.scale()).clamp(0., self.span)
    }
}

/// The layers of the page that move, front to back.
fn moving(s: &Ink) -> impl Iterator<Item = &Item> {
    let items = s.shown().scene.items.iter().rev();
    items.filter(|item| keys::known(&item.node.design.motion).next().is_some())
}

/// A layer without its motion.
fn rest<'a>(s: &'a Ink, id: &str) -> Option<&'a Item> {
    let shown = s.committed();
    let scene = shown.pose.as_ref().map_or(&shown.scene, |pose| &pose.scene);
    scene.get(id)
}

/// An animation on screen, with the edit in progress.
fn animation<'a>(s: &'a Ink, of: &Of) -> Option<&'a Animation> {
    let node = s.shown().node(&of.layer)?;
    node.design.motion.get(&of.name)?.known()
}

/// The selected keys that still exist.
fn picks(s: &Ink) -> Option<&Picks> {
    let picks = s.ext.motion.timeline.picks.as_ref()?;
    let animation = animation(s, &picks.of).filter(|_| picks.tab == s.tab_id)?;
    let exists = |(property, index): &Pick| {
        let track = animation.track(property);
        track.is_some_and(|track| *index < track.keys.len())
    };
    picks.keys.iter().all(exists).then_some(picks)
}

fn is_picked(s: &Ink, of: &Of, property: &Animated, index: usize) -> bool {
    let picks = picks(s).filter(|picks| picks.of == *of);
    picks.is_some_and(|picks| picks.keys.iter().any(|(p, i)| *i == index && p == property))
}

fn pick(s: &mut Ink, of: &Of, keys: Vec<Pick>) {
    s.ext.motion.timeline.picks = (!keys.is_empty()).then(|| Picks {
        tab: s.tab_id,
        of: of.clone(),
        keys,
    });
}

/// The animation that the settings and the playhead follow.
fn focus(s: &Ink) -> Option<Of> {
    if let Some(picks) = picks(s) {
        return Some(picks.of.clone());
    }
    let layer = s
        .selection
        .iter()
        .find_map(|id| s.shown().node(id).zip(Some(id)));
    let (node, id) = layer?;
    let motion = &node.design.motion;
    let chosen = s.ext.motion.timeline.chosen.as_ref();
    let chosen = keys::known(motion).find(|(name, _)| Some(*name) == chosen);
    let (name, _) = chosen.or_else(|| keys::known(motion).next())?;
    Some(Of {
        layer: id.clone(),
        name: name.clone(),
    })
}

/// Where the playhead is, in milliseconds. After the last moment on the ruler it follows the
/// rounds of the animation being edited, or else of the longest.
fn head(s: &Ink, sizes: Sizes) -> f32 {
    let now = elapsed(s);
    if now <= f64::from(sizes.span) {
        return now as f32;
    }
    let focused = focus(s);
    let focused = focused.as_ref().and_then(|of| animation(s, of));
    let all = moving(s).flat_map(|item| keys::known(&item.node.design.motion));
    let longest = || {
        all.map(|(_, animation)| animation)
            .max_by(|a, b| a.ms.total_cmp(&b.ms))
    };
    match focused.or_else(longest) {
        Some(animation) => keys::when(animation, animation.place(now)).clamp(0., sizes.span),
        None => (now % f64::from(sizes.span)) as f32,
    }
}

/// Shows a moment. The very end still belongs to the round that ends there.
fn scrub(s: &mut Ink, ms: f32) {
    let Some(sizes) = Sizes::of(s) else { return };
    let most = f64::from(sizes.span) - 0.01;
    seek(s, f64::from(ms).min(most));
}

/// Moves the playhead without building the window again.
pub fn paint(s: &mut Ink) {
    let Some(sizes) = Sizes::of(s) else {
        s.ext.motion.timeline.said = None;
        return;
    };
    let now = elapsed(s);
    let shape = lanes::playhead(s, sizes, head(s, sizes));
    let state = &mut s.ext.motion.timeline;
    state.head.set(shape);
    if state.said.replace(now) != Some(now) {
        state.time.invalidate();
        state.values.invalidate();
    }
}

// Edits

/// Shows or stores an animation in place of the one a layer has. Nothing removes it.
fn write(s: &mut Ink, base: u64, of: &Of, label: &str, to: Option<Animation>, done: bool) {
    let entry = motion_styles::stored(s, &of.layer, &of.name, to.as_ref());
    let design = json!({ "motion": { of.name.as_str(): entry } });
    let commands = own(s, &of.layer, patch([("design", design)]));
    if done {
        s.apply_from(base, label, commands);
    } else {
        s.preview(commands);
    }
}

/// Stores a change to an animation that is not being dragged.
fn change(s: &mut Ink, of: &Of, label: &str, edit: impl FnOnce(&mut Animation)) {
    if !s.finish_drafts() {
        return;
    }
    let Some(mut to) = animation(s, of).cloned() else {
        return;
    };
    edit(&mut to);
    if animation(s, of) != Some(&to) {
        let base = s.revision();
        write(s, base, of, label, Some(to), true);
    }
}

fn grab(s: &mut Ink, of: &Of) {
    s.finish_drafts();
    s.cancel_preview();
    let before = animation(s, of).cloned();
    s.ext.motion.timeline.hold = before.map(|before| Hold {
        base: s.revision(),
        of: of.clone(),
        before,
    });
}

/// Shows what a drag makes of the animation it began with, and stores it when the drag is over.
fn drag(s: &mut Ink, label: &str, done: bool, edit: impl FnOnce(&mut Animation)) {
    let Some(hold) = s.ext.motion.timeline.hold.clone() else {
        return;
    };
    let mut to = hold.before.clone();
    edit(&mut to);
    if done {
        s.ext.motion.timeline.hold = None;
    }
    if to == hold.before {
        s.cancel_preview();
    } else {
        write(s, hold.base, &hold.of, label, Some(to), done);
    }
}

fn let_go(s: &mut Ink) {
    s.ext.motion.timeline.hold = None;
    s.cancel_preview();
}

fn remove_picked(s: &mut Ink) {
    let Some(Picks { of, keys, .. }) = picks(s).cloned() else {
        return;
    };
    remove(s, &of, &keys);
}

fn remove(s: &mut Ink, of: &Of, picked: &[Pick]) {
    if !s.finish_drafts() {
        return;
    }
    let Some(before) = animation(s, of).cloned() else {
        return;
    };
    s.ext.motion.timeline.picks = None;
    let label = if picked.len() == 1 {
        "Remove key"
    } else {
        "Remove keys"
    };
    let base = s.revision();
    write(s, base, of, label, keys::remove(before, picked), true);
}

/// Adds a key that changes nothing yet, at a place in the round.
fn add_key(s: &mut Ink, of: &Of, property: &Animated, at: f32) {
    let mut added = None;
    change(s, of, "Add key", |animation| {
        let mut tracks = animation.tracks.iter();
        let Some(index) = tracks.position(|track| track.property == *property) else {
            return;
        };
        if animation.tracks[index].keys.len() >= ink_model::MOST_KEYS {
            return;
        }
        if let Some(value) = animation.tracks[index].value(at, animation.ms) {
            added = Some(keys::insert(animation, index, at, value));
        }
    });
    match added {
        Some(index) => pick(s, of, vec![(property.clone(), index)]),
        None => s.say(t("This property has no room for more keys"), ""),
    }
}

/// Starts to animate a property of the selected layer.
fn add_track(s: &mut Ink, property: &Animated) {
    if !s.finish_drafts() {
        return;
    }
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let now = elapsed(s);
    let Some(item) = rest(s, &id) else { return };
    let Some(value) = item.node.animated_value(item.local, property) else {
        return;
    };
    let motion = &item.node.design.motion;
    let name = keys::target(motion, property);
    let known = name.as_ref().and_then(|name| motion[name].known().cloned());
    let mut animation = known.unwrap_or_else(|| keys::fresh(0.));
    let at = animation.place(now);
    animation.record(property, at, value.clone(), value);
    let of = Of {
        layer: id,
        name: name.unwrap_or_else(|| keys::free_name(motion)),
    };
    let track = animation.track(property);
    let index = track.and_then(|track| keys::key_at(&animation, track, at));
    let base = s.revision();
    write(s, base, &of, "Animate property", Some(animation), true);
    let added = index.map(|index| (property.clone(), index));
    pick(s, &of, added.into_iter().collect());
}

/// Plays a share of the selected layer from start to end once, in this many milliseconds, and shows
/// it here. One that moves already only plays.
pub fn play_through(s: &mut Ink, property: &Animated, ms: f32) {
    if !s.finish_drafts() {
        return;
    }
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let Some(item) = rest(s, &id) else { return };
    let motion = &item.node.design.motion;
    let has = |(_, animation): (_, &Animation)| animation.track(property).is_some();
    let is_still = !keys::known(motion).any(has);
    if is_still {
        let mut animation = keys::fresh(0.);
        animation.ms = ms.clamp(1., LONGEST_ANIMATION);
        let [start, end] = [0., 1.].map(KeyValue::Number);
        animation.record(property, 1., end, start);
        let of = Of {
            layer: id,
            name: keys::free_name(motion),
        };
        let base = s.revision();
        write(s, base, &of, "Animate clip", Some(animation), true);
        if s.revision() == base {
            return;
        }
        pick(s, &of, vec![]);
        s.ext.motion.timeline.chosen = Some(of.name);
    }
    let before = s.insets();
    s.ext.motion.timeline.open = true;
    s.refit_if_needed(before);
    super::stop(s);
    super::toggle(s);
}

// Words

fn is_share(property: &Animated) -> bool {
    use ink_model::AnimatedKind::Number;
    property.as_str() == "scale"
        || property.is_along()
        || matches!(property.kind(), Number { min: 0., max: 1. })
}

/// A value the way the inspector writes it.
fn said(property: &Animated, value: &KeyValue) -> String {
    match value {
        KeyValue::Number(value) if is_share(property) => format!("{}%", number(value * 100.)),
        KeyValue::Number(value) => number(*value),
        KeyValue::Color(color) => color.trim_start_matches('#').to_owned(),
        KeyValue::Path(outline) => outline.to_string(),
    }
}

fn property_label(label: &str) -> &str {
    if label == "Opacity" {
        "Strength"
    } else {
        label
    }
}

/// The name of a property, with the part of the layer it belongs to.
pub fn title(node: &ink_model::Node, property: &Animated) -> String {
    let mut known = animatable(node).into_iter();
    let Some(entry) = known.find(|entry| entry.property == *property) else {
        return property.to_string();
    };
    if property.as_str().contains(".poses.") {
        // A clip has the name someone gave it.
        format!("{} {}", entry.group, entry.label)
    } else if entry.group == "Layer" {
        property_label(&entry.label).to_owned()
    } else {
        format!(
            "{} {}",
            entry.group,
            property_label(&entry.label).to_lowercase()
        )
    }
}

fn seconds(ms: f32) -> String {
    format!("{:.2} s", ms / 1000.)
}

// The panel

pub fn panel(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let sizes = Sizes::of(s)?;
    let k = &*kit();
    let covers = !sizes.is_wide() && s.ext.motion.timeline.shows_side;
    let mut body = row().w_full().h(sizes.body());
    if checks::is_open(s) {
        body = body.child(checks::build(s, layer, sizes));
    } else if moving(s).next().is_none() {
        body = body.child(empty(s));
    } else if covers {
        body = body.child(side::build(s, layer, sizes, sizes.width));
    } else {
        body = body.child(lanes::build(s, sizes));
        if sizes.is_wide() {
            let edge = [0., 0., 0., 1.];
            let side = side::build(s, layer, sizes, SIDE);
            body = body.child(side.border_sides(edge, k.c.border_base));
        }
    }
    let panel = col()
        .key(PANEL)
        .absolute(sizes.left, sizes.top)
        .size(sizes.width, sizes.height)
        .fill(k.c.bg_base)
        .hit()
        .on_background_press(|_: &mut Ink| {})
        .role("region")
        .label(t("Motion timeline"))
        .focusable(true)
        .keyboard_focus_only()
        .no_focus_ring()
        .on_key(key)
        .child(header(s, layer, sizes))
        .child(body);
    Some(panel)
}

fn header(s: &Ink, layer: &mut Vec<El>, sizes: Sizes) -> El {
    let k = &*kit();
    let state = &s.ext.motion.timeline;
    let tight = sizes.width < 354.;
    let button = if tight { 26. } else { 32. };
    let (glyph, label) = if is_running(s) {
        (&icons::PAUSE, "Pause motion")
    } else {
        (&prototype::PLAY, "Play motion")
    };
    let play = Action::find("play-motion").map(|action| {
        mini("timeline/play".into(), glyph, label, move |s, tx| {
            action.perform(s, tx)
        })
        .size(30., 32.)
        .help_keys(action.caps())
    });
    let time = state
        .time
        .view("timeline-time", |s: &Ink, _: &mut Cx<Ink>| {
            let k = &*kit();
            let Some(sizes) = Sizes::of(s) else {
                return el();
            };
            row().w(50.).h(HEADER - 2.).items_center().child(
                text(seconds(head(s, sizes)))
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .truncate(),
            )
        });
    let has_motion = moving(s).next().is_some();
    let length = (sizes.is_wide() && has_motion).then(|| {
        let length = format!("of {}", seconds(sizes.span));
        text(length).ml(3.).font(k.ty.ui).color(k.c.text_muted)
    });
    let curve = (!sizes.is_wide() && has_motion && !checks::is_open(s)).then(|| {
        let shows = state.shows_side;
        let toggle = mini(
            "timeline/side".into(),
            &icons::EASING,
            "Key and curve",
            |s, _| {
                let state = &mut s.ext.motion.timeline;
                state.shows_side = !state.shows_side;
            },
        );
        let toggle = toggle.size(button, 32.).a11y_selected(shows);
        if shows {
            toggle.fill(k.c.surface_raised)
        } else {
            toggle
        }
    });
    row()
        .w_full()
        .h(HEADER)
        .shrink_by(0.)
        .px(if tight { 4. } else { 8. })
        .items_center()
        .border_sides([1., 0., 1., 0.], k.c.border_base)
        .children(play)
        .children(mini_action(&icons::STOP, "stop-motion").map(|stop| stop.size(30., 32.)))
        .children((sizes.width >= 268.).then(|| time.size(50., HEADER - 2.).ml(10.).shrink_by(0.)))
        .children(length)
        .child(el().grow(1.))
        .child(auto_key(s, tight))
        .children(curve)
        .child(checks::switch(s).size(button, 32.))
        .child(add_menu(s, layer, button))
        .child(
            mini(
                "timeline/close".into(),
                &icons::CLOSE,
                "Close timeline",
                toggle,
            )
            .size(button, 32.),
        )
}

fn auto_key(s: &Ink, tight: bool) -> El {
    let k = &*kit();
    let on = s.ext.motion.timeline.armed;
    let dot = el().size(10., 10.);
    let (dot, color) = if on {
        (dot.fill(k.c.danger.icon), k.c.danger.fg)
    } else {
        (dot.border(1.5, k.c.icon_muted), k.c.text_muted)
    };
    let button = keyboard_button(
        row()
            .key("timeline/auto-key")
            .size(if tight { 26. } else { 82. }, 28.)
            .mr(if tight { 0. } else { 8. })
            .px(if tight { 8. } else { 5. })
            .gap(8.)
            .items_center()
            .radius(k.radius.sm)
            .role("button")
            .label(t("Automatic keys"))
            .a11y_selected(on)
            .help(t("Turn edits to layers into keys at the playhead"))
            .on_press(|s: &mut Ink| arm(s))
            .child(dot)
            .children((!tight).then(|| text(t("Auto-key")).font(k.ty.ui).color(color))),
    );
    if on {
        button.fill(k.c.danger.bg)
    } else {
        k.interactive(button)
    }
}

/// The properties of the selected layer that don't move yet.
fn add_menu(s: &Ink, layer: &mut Vec<El>, width: f32) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(ADD));
    let label = t("Animate a property");
    let trigger = k
        .overlay_state(row().key("timeline/add"), rune_kit::State::Rest, open, true)
        .size(width, 32.)
        .center()
        .radius(k.radius.sm)
        .role("button")
        .label(label)
        .help(label)
        .child(icon(&icons::PLUS, 16.).color(k.c.icon_muted));
    let mut menu = Menu::new(ADD)
        .label(label)
        .open(open)
        .trigger(trigger)
        .placement(Placement::TopEnd)
        .min_width(200.)
        .on_toggle(|s: &mut Ink| {
            if s.open == Some(Open::Select(ADD)) {
                s.open = None;
            } else if s.single().is_some() {
                s.open = Some(Open::Select(ADD));
            } else {
                s.say(t("Select one layer to animate it"), "");
            }
        })
        .on_close(|s: &mut Ink| s.open = None);
    let node = s
        .single()
        .filter(|_| open)
        .and_then(|id| s.shown().node(id));
    let styles = node.map(|_| motion_styles::names(s)).unwrap_or_default();
    if !styles.is_empty() {
        menu = menu.group_label(t("Motion styles"));
    }
    for style in styles {
        menu = menu.item(MenuItem::new(style.clone()).on_select_tx(
            move |s: &mut Ink, _: &mut Tx| {
                s.open = None;
                motion_styles::add(s, &style);
            },
        ));
    }
    let paths = if open { follow::choices(s) } else { vec![] };
    if !paths.is_empty() {
        menu = menu.group_label(t("Follow a path"));
    }
    for (id, name) in paths {
        menu = menu.item(
            MenuItem::new(name).on_select_tx(move |s: &mut Ink, _: &mut Tx| {
                s.open = None;
                follow::follow(s, &id);
            }),
        );
    }
    let mut group = String::new();
    for entry in node.map(animatable).unwrap_or_default() {
        let mut known = keys::known(&node.expect("listed from it").design.motion);
        if known.any(|(_, animation)| animation.track(&entry.property).is_some()) {
            continue;
        }
        if entry.group != group {
            menu = menu.group_label(t(&entry.group));
            group = entry.group;
        }
        let property = entry.property;
        menu = menu.item(MenuItem::new(t(property_label(&entry.label))).on_select_tx(
            move |s: &mut Ink, _: &mut Tx| {
                s.open = None;
                add_track(s, &property);
            },
        ));
    }
    menu.build(&menu_kit(), layer)
}

fn empty(s: &Ink) -> El {
    let k = &*kit();
    let hint = if s.single().is_some() {
        "Press + to animate a property of the selected layer."
    } else {
        "Select a layer, then press + to animate one of its properties."
    };
    col()
        .w_full()
        .h_full()
        .px(20.)
        .gap(8.)
        .center()
        .child(
            text(t("Nothing moves on this page yet"))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(text(t(hint)).font(k.ty.ui).color(k.c.text_muted).wrap())
}

/// Keys while the panel or something in it has focus. The canvas would delete the layer.
fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.text_focused() || e.mods.cmd || e.mods.alt {
        return false;
    }
    if checks::is_open(s) && e.key != Key::Escape {
        // The selected keys are out of sight.
        return matches!(e.key, Key::Delete | Key::Backspace);
    }
    match e.key {
        Key::Delete | Key::Backspace => {
            remove_picked(s);
            tx.focus(PANEL, false);
        }
        Key::Left | Key::Right => {
            let Some(Picks { of, keys, .. }) = picks(s).cloned() else {
                return false;
            };
            let step = if e.mods.shift { 100. } else { 10. };
            let step = if e.key == Key::Left { -step } else { step };
            change(s, &of, "Move keys", |animation| {
                lanes::nudge(animation, &keys, step)
            });
        }
        Key::Escape => {
            s.ext.motion.timeline.picks = None;
            tx.blur();
        }
        _ => return false,
    }
    true
}
