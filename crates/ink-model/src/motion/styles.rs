//! Motion styles: animations that layers share by name, each with an optional version for people
//! who ask for less motion.
//!
//! A layer follows one with `{"style": "Enter"}` in place of an animation in `design.motion`.
//! Resolving the document writes the style's animation there, so everything that plays or edits
//! motion sees an ordinary one. `NodeDesign::shared_motion` then says where it came from.

use super::*;

/// The document's motion styles by name.
pub type MotionStyles = BTreeMap<String, Open<MotionStyle>>;

const MOST_STYLES: usize = 4096;

/// An animation that layers share by name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionStyle {
    pub animation: Animation,
    /// What plays instead for people who ask for less motion. The same animation when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduced: Option<ReducedMotion>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The name it had at first, when it was renamed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ReducedMotion {
    /// The layer stays as it is at rest.
    Rest(AtRest),
    Animation(Animation),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtRest {
    Still,
}

/// What a layer stores to follow a motion style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionLink {
    pub style: String,
    /// How long this layer waits first, instead of what the style says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<f32>,
}

/// The style behind an animation of a resolved layer.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedAnimation {
    pub style: String,
    pub reduced: Option<ReducedMotion>,
}

/// The animations of a resolved layer that come from styles, by name.
pub type SharedMotion = BTreeMap<String, SharedAnimation>;

impl Animated {
    /// Whether changing it fades or recolors the layer without moving anything. Properties that
    /// aren't listed count as movement.
    fn is_calm(&self) -> bool {
        let parts = self.parts();
        self.kind() == AnimatedKind::Color
            || parts.last() == Some(&"opacity")
            || matches!(
                parts[..],
                ["appearance", "adjust", _]
                    | ["appearance", "headroom"]
                    | [.., "model", "light", "strength" | "fill" | "shadow"]
            )
    }
}

impl Animation {
    /// Only its fades and color changes. `None` when it has none.
    pub fn without_movement(&self) -> Option<Self> {
        let mut out = self.clone();
        out.tracks.retain(|track| track.property.is_calm());
        (!out.tracks.is_empty()).then_some(out)
    }
}

impl MotionStyle {
    pub fn new(animation: Animation) -> Self {
        Self {
            animation,
            reduced: None,
            description: String::new(),
            origin: None,
        }
    }

    /// Whether its version for less motion is what `without_movement` makes of it.
    pub fn drops_movement(&self) -> bool {
        match &self.reduced {
            Some(ReducedMotion::Animation(own)) => {
                self.animation.without_movement().as_ref() == Some(own)
            }
            _ => false,
        }
    }

    /// Another animation under the same name. A version without movement follows it.
    pub fn with_animation(&self, animation: Animation) -> Self {
        let reduced = if self.drops_movement() {
            let calm = animation.without_movement();
            Some(calm.map_or(ReducedMotion::Rest(AtRest::Still), ReducedMotion::Animation))
        } else {
            self.reduced.clone()
        };
        Self {
            animation,
            reduced,
            ..self.clone()
        }
    }

    /// Why a command that writes this is refused.
    pub fn check(&self) -> Result<(), String> {
        self.animation.check()?;
        match &self.reduced {
            Some(ReducedMotion::Animation(animation)) => animation
                .check()
                .map_err(|reason| format!("in reduced, {reason}")),
            _ => Ok(()),
        }
    }
}

impl MotionLink {
    pub fn to(style: &str) -> Self {
        Self {
            style: style.into(),
            delay_ms: None,
        }
    }

    /// Reads an entry of `design.motion` that follows a style.
    pub fn of(entry: &Open<Animation>) -> Option<Self> {
        match entry {
            Open::Known(_) => None,
            Open::Later(value) => Self::read(value),
        }
    }

    pub fn read(value: &Value) -> Option<Self> {
        value.get("style")?;
        serde_json::from_value(value.clone()).ok()
    }

    /// The style's animation as this layer plays it.
    pub fn animation(&self, style: &MotionStyle) -> Animation {
        self.timed(&style.animation)
    }

    fn timed(&self, animation: &Animation) -> Animation {
        Animation {
            delay_ms: self.delay_ms.unwrap_or(animation.delay_ms),
            ..animation.clone()
        }
    }

    fn check(&self) -> Result<(), String> {
        let limits = -LONGEST_ANIMATION..=LONGEST_ANIMATION;
        if self.delay_ms.is_some_and(|ms| !limits.contains(&ms)) {
            return Err(format!(
                "delay_ms must be from -{LONGEST_ANIMATION} to {LONGEST_ANIMATION}"
            ));
        }
        Ok(())
    }
}

/// Checks an entry of `design.motion` that names a style. Whether there is such a style shows once
/// every command of an edit is in.
pub(super) fn check_link(value: &Value) -> Result<(), String> {
    match serde_json::from_value::<MotionLink>(value.clone()) {
        Ok(link) => link.check(),
        Err(error) => Err(format!(
            "{error}. An animation that follows a style has style and delay_ms, and nothing else"
        )),
    }
}

/// Checks the motion styles that a change to the document writes. One that is there already passes
/// unchanged, so an edit can carry along what a newer Ink wrote.
pub(crate) fn check_styles(document: &Document, patch: &Patch) -> Result<(), String> {
    let styles = patch
        .get("design")
        .and_then(|design| design.get("motion_styles"));
    let Some(styles) = styles.filter(|styles| !styles.is_null()) else {
        return Ok(());
    };
    let styles = styles
        .as_object()
        .ok_or("motion_styles must be an object with names as keys")?;
    for (name, value) in styles.iter().filter(|(_, value)| !value.is_null()) {
        let known = document.design.motion_styles.get(name);
        if known
            .and_then(|known| serde_json::to_value(known).ok())
            .as_ref()
            == Some(value)
        {
            continue;
        }
        let fail = |reason: String| format!("The motion style {name} is invalid: {reason}");
        // Read on its own, because the error of a choice between types doesn't say what is wrong.
        if let Some(reduced) = value.get("reduced").filter(|reduced| reduced.is_object()) {
            serde_json::from_value::<Animation>(reduced.clone())
                .map_err(|error| fail(format!("in reduced, {error}")))?;
        }
        let style: MotionStyle =
            serde_json::from_value(value.clone()).map_err(|error| fail(error.to_string()))?;
        style.check().map_err(fail)?;
    }
    Ok(())
}

pub(crate) fn validate_styles(styles: &MotionStyles) -> Result<(), String> {
    if styles.len() > MOST_STYLES {
        return Err("The design system exceeds its limits".into());
    }
    if !styles.keys().all(|name| crate::design::named(name)) {
        return Err("Motion styles need a name of up to 256 characters".into());
    }
    Ok(())
}

/// Puts the animations of the styles a layer follows in place of their names.
pub(crate) fn apply_motion_styles(node: &mut Node, system: &DesignSystem) -> Result<(), String> {
    let mut shared = SharedMotion::new();
    for (name, entry) in &mut node.design.motion {
        let Some(link) = MotionLink::of(entry) else {
            continue;
        };
        let style = system
            .motion_styles
            .get(&link.style)
            .ok_or_else(|| format!("{}: There is no motion style {}", node.id, link.style))?;
        // A style of a newer Ink stays unread, and so does what follows it.
        let Some(style) = style.known() else {
            continue;
        };
        *entry = Open::Known(link.animation(style));
        let reduced = style.reduced.clone().map(|reduced| match reduced {
            ReducedMotion::Animation(own) => ReducedMotion::Animation(link.timed(&own)),
            rest => rest,
        });
        let style = link.style;
        shared.insert(name.clone(), SharedAnimation { style, reduced });
    }
    node.design.shared_motion = shared;
    Ok(())
}

impl NodeDesign {
    /// Whether an animation follows a style. Only layers that aren't resolved can say so.
    pub fn follows_motion_style(&self) -> bool {
        self.motion
            .values()
            .any(|entry| MotionLink::of(entry).is_some())
    }

    /// Whether a style of this resolved layer has a version for less motion.
    pub fn has_reduced_motion(&self) -> bool {
        self.shared_motion.values().any(|own| own.reduced.is_some())
    }

    /// Plays what the styles have for people who ask for less motion. Animations without such a
    /// version stay as they are.
    pub fn reduce_motion(&mut self) {
        for (name, shared) in &mut self.shared_motion {
            match shared.reduced.take() {
                Some(ReducedMotion::Rest(_)) => {
                    self.motion.remove(name);
                }
                Some(ReducedMotion::Animation(animation)) => {
                    self.motion.insert(name.clone(), Open::Known(animation));
                }
                None => {}
            }
        }
    }
}

impl DesignSystem {
    /// Gives a layer from another document its own copy of each animation whose style isn't here.
    /// `source` has the styles it came with.
    pub fn settle_motion(&self, node: &mut Node, source: &MotionStyles) {
        settle(&mut node.design.motion, self, source);
        for patch in node.overrides.values_mut() {
            let motion = patch
                .get_mut("design")
                .and_then(|design| design.get_mut("motion")?.as_object_mut());
            for value in motion.into_iter().flat_map(|motion| motion.values_mut()) {
                if let Some(link) = MotionLink::read(value)
                    && !self.motion_styles.contains_key(&link.style)
                {
                    let own = own_copy(&link, source);
                    *value = own
                        .and_then(|own| serde_json::to_value(own).ok())
                        .unwrap_or_default();
                }
            }
        }
        for content in node.design.replacements.values_mut() {
            for inner in content.nodes.values_mut() {
                self.settle_motion(inner, source);
            }
        }
    }
}

fn own_copy(link: &MotionLink, source: &MotionStyles) -> Option<Animation> {
    let style = source.get(&link.style)?.known()?;
    Some(link.animation(style))
}

fn settle(motion: &mut Animations, system: &DesignSystem, source: &MotionStyles) {
    motion.retain(|_, entry| {
        let Some(link) = MotionLink::of(entry) else {
            return true;
        };
        if system.motion_styles.contains_key(&link.style) {
            return true;
        }
        match own_copy(&link, source) {
            Some(own) => {
                *entry = Open::Known(own);
                true
            }
            None => false,
        }
    });
}
