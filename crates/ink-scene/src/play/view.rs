//! A screen as it is right now: its variants, values, what is on top and how far it is scrolled,
//! all laid out as one picture.

use super::*;
use crate::{
    boolean,
    deck::Picture,
    geometry::{self, intersect},
};
use ink_model::{
    Along, Direction, Fill, IN, Moment, Node, Pin, Place, Scroll, State, Tie, VariantFamily,
};
use std::collections::HashMap;

/// Stands around a screen that is cut off or has something on top. No layer can have this ID,
/// because it has a slash.
pub(super) const PLAYER: &str = "player/";
const DIM: &str = "player/dim/";
/// How many times values can switch variants that switch others.
const MOST_TURNS: usize = 6;

/// One picture a prototype can show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shot {
    pub screen: String,
    /// How instances look, on the screen and on what is on top.
    pub looks: Looks,
    /// What is on top, from the bottom up.
    pub sheets: Vec<Sheet>,
    /// How far frames are scrolled, by layer.
    pub scroll: BTreeMap<String, [f32; 2]>,
    /// Values that were set, by the layer they belong to and their name.
    pub values: Values,
    /// States that show because of the pointer, as the layer that has it and its name.
    pub states: BTreeSet<(String, String)>,
    /// The room for the screen, when it has to fit.
    pub room: Option<Room>,
    /// Draws only the frame on top, on nothing, for moving it over the rest.
    pub top_only: bool,
    /// What someone does to layers that react to it, as the layer and the trigger.
    pub active: BTreeSet<(String, String)>,
    /// How far reactions have come that a spring still moves, by layer and name.
    pub lags: BTreeMap<(String, String), f32>,
    /// Where dragged layers are, unless a value says so.
    pub offsets: BTreeMap<String, [f32; 2]>,
    /// Values as layers on their way to a stop have them.
    pub live: Values,
}

pub type Values = BTreeMap<(String, String), Scalar>;

/// The part of the player that shows a screen, in units of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// Lays the screen out this wide. Without one it keeps the width it is drawn at.
    pub width: Option<f32>,
    pub height: f32,
}

/// A frame on top of the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub overlay: Overlay,
    /// The layer that opened it.
    pub opener: Option<String>,
    /// It closes when the pointer leaves or lets go.
    pub held: bool,
}

/// A frame that scrolls.
#[derive(Clone, Debug)]
pub(super) struct Port {
    pub id: String,
    pub range: [f32; 2],
    pub offset: [f32; 2],
}

/// Where the pointer is among a screen and what is on top of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ground<'a> {
    /// On the screen or a frame on top of it.
    On(&'a str),
    /// Outside this many frames that close then.
    Outside(usize),
    /// On what darkens the rest.
    Blocked,
}

/// A screen laid out the way it looks now.
pub struct View {
    pub(super) shot: Shot,
    pub(super) slide: Slide,
    pub(super) revision: u64,
    /// How each instance looks, or `None` when all are as in the document.
    instances: Option<Looks>,
    pub(super) ports: Vec<Port>,
}

impl View {
    /// `scene` is the whole document's. A screen that looks as designed is lifted from it, and any
    /// other is laid out on its own.
    pub fn new(document: &Document, scene: &Scene, shot: Shot) -> Result<Self, String> {
        if !shows(scene, &shot.screen) {
            return Err(format!("{} is not a frame that can be played", shot.screen));
        }
        if shot.looks.is_empty() && shot.sheets.is_empty() && shot.room.is_none() {
            let slide = Slide::new(scene, &shot.screen)?;
            let mut items = slide.scene().items.iter();
            if !items.any(|item| item.node.design.is_live() || template::may_read(&item.node)) {
                return Ok(Self {
                    shot,
                    slide,
                    revision: document.revision,
                    instances: None,
                    ports: vec![],
                });
            }
        }
        Self::staged(document, scene, shot)
    }

    /// Lays out a screen apart from what is around it, which still gives it a theme and a size.
    pub fn staged(document: &Document, scene: &Scene, shot: Shot) -> Result<Self, String> {
        let on_top = shot
            .sheets
            .iter()
            .filter(|sheet| shows(scene, &sheet.overlay.to));
        let on_top: Vec<&Sheet> = on_top.collect();
        let tops = on_top.iter().map(|sheet| sheet.overlay.to.as_str());
        let frames: Vec<&str> = std::iter::once(shot.screen.as_str()).chain(tops).collect();
        let (mut nodes, instances) = expand(document, &frames, &shot)?;
        apply_states(document, &shot, &frames, &mut nodes);
        apply_values(document, &shot, &frames, &mut nodes);
        for frame in &frames {
            let (Some(root), Some(item)) = (nodes.get_mut(*frame), scene.get(frame)) else {
                continue;
            };
            (root.rotation, root.x, root.y) = (0., 0., 0.);
            root.visible = true;
            // There is no parent left to fill.
            if root.width_mode == Sizing::Fill {
                (root.width, root.width_mode) = (item.local.width, Sizing::Fixed);
            }
            if root.height_mode == Sizing::Fill {
                (root.height, root.height_mode) = (item.local.height, Sizing::Fixed);
            }
        }
        let bends = bends(&nodes, &shot.screen);
        if let Some(root) = nodes.get_mut(&shot.screen)
            && let Some(width) = shot.room.and_then(|room| room.width).filter(|_| bends)
        {
            (root.width, root.width_mode) = (width, Sizing::Fixed);
        }
        let mut alone = Document {
            roots: vec![shot.screen.clone()],
            nodes,
            assets: document.assets.clone(),
            fonts: document.fonts.clone(),
            design: crate::light::only(document),
            ..Document::default()
        };
        let lay_out = |alone: &Document| crate::resolve_expanded(alone, &scene.images);
        let mut laid = lay_out(&alone);
        let size = laid.get(&shot.screen).map(|item| item.local);
        let size = size.ok_or("The screen has no size")?;
        let scrolls = alone.nodes[&shot.screen].design.scroll();
        let cut = scrolls.is_some_and(|scroll| scroll.axes()[1]);
        let height = shot.room.filter(|room| cut || room.width.is_some());
        let height = height.map_or(size.height, |room| size.height.min(room.height));
        let height = if cut {
            height.min(alone.nodes[&shot.screen].design.fold().unwrap_or(height))
        } else {
            height
        };
        let seen = [size.width, height];
        if !on_top.is_empty() || height < size.height {
            let mut children = vec![shot.screen.clone()];
            for sheet in &on_top {
                let to = &sheet.overlay.to;
                if sheet.overlay.dim {
                    let mut dim = plain(&format!("{DIM}{to}"), Kind::Rectangle, seen);
                    dim.fill = Some(Fill::Solid {
                        color: SHADE.into(),
                    });
                    children.push(dim.id.clone());
                    alone.nodes.insert(dim.id.clone(), dim);
                }
                children.push(to.clone());
                // Next to a layer it keeps its own size.
                if let Some(root) = alone.nodes.get_mut(to)
                    && let Some(stored) = document.nodes.get(to)
                    && !matches!(place_of(&sheet.overlay), Place::Beside(_))
                {
                    if stored.width_mode == Sizing::Fill {
                        root.width = seen[0];
                    }
                    if stored.height_mode == Sizing::Fill {
                        root.height = seen[1];
                    }
                }
            }
            // A mask directly on a page masks nothing, so it must not start to in here.
            for id in &children {
                if let Some(screen) = alone.nodes.get_mut(id) {
                    screen.appearance.mask = None;
                }
            }
            let mut player = plain(PLAYER, Kind::Frame, seen);
            player.clip = true;
            player.children = children;
            alone.nodes.insert(PLAYER.into(), player);
            alone.roots = vec![PLAYER.into()];
            laid = lay_out(&alone);
        }
        // Patterns repeat layers as they are designed.
        laid.patterns = scene.patterns.clone();
        let root = alone.roots[0].clone();
        let ports = pose(&mut laid, &shot, seen);
        if alone.nodes.values().any(reactions::can_move) {
            let values = shot.followed();
            let reader = Reader::new(document, &values, &frames, &alone.nodes);
            let read = |id: &str, name: &str| reader.read(id, name);
            reactions::bring(&mut laid, &ports, &shot, &read);
        }
        for sheet in &on_top {
            let place = beside(&laid, sheet, seen);
            if let Some(index) = laid.index.get(&sheet.overlay.to).copied() {
                shift(&mut laid, index, place);
            }
        }
        if !ports.is_empty() {
            raise(&mut laid);
        }
        let slide = Slide::new(&laid, &root)?;
        Ok(Self {
            shot,
            slide,
            revision: document.revision,
            instances: Some(instances),
            ports,
        })
    }

    pub fn shot(&self) -> &Shot {
        &self.shot
    }

    pub fn slide(&self) -> &Slide {
        &self.slide
    }

    pub(super) fn scene(&self) -> &Scene {
        self.slide.scene()
    }

    /// Draws the screen as the shot says.
    pub fn picture(&self, document: &Document, scale: f32) -> Result<Picture, String> {
        if !self.shot.top_only {
            return self.slide.picture(document, scale);
        }
        let top = self.shot.sheets.last();
        let top = top.map(|sheet| sheet.overlay.to.as_str());
        let keep = |item: &Item| item.node.id == PLAYER || top == Some(item.node.id.as_str());
        self.slide.part(document, scale, keep)
    }

    /// Where a layer is on the screen, upright.
    pub fn bounds(&self, layer: &str) -> Option<Rect> {
        Some(self.scene().get(layer)?.bounds)
    }

    pub fn node(&self, layer: &str) -> Option<&Node> {
        Some(&self.scene().get(layer)?.node)
    }

    pub fn item(&self, layer: &str) -> Option<&Item> {
        self.scene().get(layer)
    }

    /// The text layer that typing into a layer changes.
    pub fn text_of(&self, layer: &str) -> Option<&Item> {
        let mut inside = self.scene().items.iter();
        inside.find(|item| item.node.kind == Kind::Text && self.holds(layer, &item.node.id))
    }

    /// Layers that take typing, in the order they are drawn.
    pub fn inputs(&self) -> impl Iterator<Item = &str> {
        let items = self.scene().items.iter().filter(|item| item.visible);
        let inputs = items.filter(|item| item.node.design.input().is_some());
        inputs.map(|item| item.node.id.as_str())
    }

    /// What typing into a layer has made of its value.
    pub fn typed(&self, document: &Document, layer: &str) -> Option<String> {
        let input = self.node(layer)?.design.input()?;
        Some(self.value(document, layer, &input.value)?.1.shown())
    }

    /// Whether the screen is cut off by the player, so that it scrolls.
    pub fn is_cut(&self) -> bool {
        self.ports.iter().any(|port| port.id == self.shot.screen)
    }

    /// Distance from the top of the current screen and the last offset it can reach.
    pub fn vertical_scroll(&self) -> Option<(f32, f32)> {
        let port = self.ports.iter().find(|port| port.id == self.shot.screen)?;
        (port.range[1] > 0.).then_some((port.offset[1], port.range[1]))
    }

    /// How an instance looks, with the component it rests at in `lasting`.
    pub(crate) fn look(&self, document: &Document, instance: &str) -> Option<Look> {
        match &self.instances {
            Some(instances) => instances.get(instance).cloned(),
            None => Some(Look {
                lasting: Some(document.nested(instance).ok()?.master?),
                held: None,
            }),
        }
    }

    /// The nearest instance around a layer that can show `component`.
    pub(super) fn variable(
        &self,
        document: &Document,
        layer: &str,
        component: &str,
    ) -> Option<String> {
        let item = self.scene().get(layer)?;
        let mut around = self.around(item).map(|item| &item.node.id);
        let found = around.find(|id| {
            let look = self.look(document, id).unwrap_or_default();
            let mut own = [look.held, look.lasting].into_iter().flatten();
            own.any(|own| document.can_change(&own, component))
        });
        found.cloned()
    }

    /// Whether only what a layer itself shows differs in a later view of the same document. The
    /// layer then moved away by itself, or went.
    pub(super) fn turned(&self, now: &Self, layer: &str) -> bool {
        let by_path = |id: &str| is_near(layer, id);
        let opened = |sheet: &&Sheet| sheet.opener.as_deref().is_some_and(by_path);
        // Any layer can have states, and paths only tell what is in what within an instance.
        let near = |id: &str| by_path(id) || self.holds(layer, id) || self.holds(id, layer);
        let pick = |view: &Self, wanted: bool| -> (Looks, BTreeSet<_>, Vec<Sheet>) {
            let looks = view.shot.looks.iter();
            let looks = looks.filter(|(id, _)| near(id) == wanted);
            let states = view.shot.states.iter();
            let states = states.filter(|(id, _)| near(id) == wanted);
            let sheets = view
                .shot
                .sheets
                .iter()
                .filter(|sheet| opened(sheet) == wanted);
            (
                looks.map(|(id, look)| (id.clone(), look.clone())).collect(),
                states.cloned().collect(),
                sheets.cloned().collect(),
            )
        };
        let [own, rest] = self.shot.moves_apart(&now.shot, &near);
        self.revision == now.revision
            && !rest
            && self.shot.scroll == now.shot.scroll
            && self.shot.values == now.shot.values
            && self.shot.room == now.shot.room
            && (own || pick(self, true) != pick(now, true))
            && pick(self, false) == pick(now, false)
    }

    /// Whether values gave an instance around a layer another variant since an earlier view.
    pub(super) fn switched(&self, document: &Document, since: &Self, layer: &str) -> bool {
        if self.shot.values == since.shot.values {
            return false;
        }
        let around = self.item(layer).into_iter();
        let mut around = around.flat_map(|item| self.around(item));
        around.any(|item| {
            let rest = |view: &Self| view.look(document, &item.node.id)?.lasting;
            rest(self) != rest(since)
        })
    }

    pub(super) fn has(&self, layer: &str) -> bool {
        self.scene().get(layer).is_some()
    }

    /// The screen or the frame on top of it that a layer is in.
    pub(super) fn surface(&self, layer: &str) -> &str {
        let found = self.scene().get(layer).and_then(|item| {
            let mut around = self.around(item);
            around.find_map(|item| self.frames().find(|frame| *frame == item.node.id))
        });
        found.unwrap_or(&self.shot.screen)
    }

    /// The screen, and then what is on top from the bottom up.
    pub(super) fn frames(&self) -> impl DoubleEndedIterator<Item = &str> {
        let sheets = self
            .shot
            .sheets
            .iter()
            .map(|sheet| sheet.overlay.to.as_str());
        std::iter::once(self.shot.screen.as_str()).chain(sheets)
    }

    pub(super) fn ground(&self, point: Point) -> Ground<'_> {
        let mut closing = 0;
        for sheet in self.shot.sheets.iter().rev() {
            let frame = sheet.overlay.to.as_str();
            if !self.has(frame) {
                continue;
            }
            if self.is_on(frame, point) {
                return match closing {
                    0 => Ground::On(frame),
                    _ => Ground::Outside(closing),
                };
            }
            // What the pointer opened never takes it away.
            if sheet.held {
                continue;
            }
            if sheet.overlay.is_dismissed_outside() {
                closing += 1;
            } else if sheet.overlay.dim {
                return match closing {
                    0 => Ground::Blocked,
                    _ => Ground::Outside(closing),
                };
            }
        }
        match closing {
            0 => Ground::On(&self.shot.screen),
            _ => Ground::Outside(closing),
        }
    }

    /// Whether a frame on top was opened from another one, or from one that was, or is it.
    pub(super) fn came_from(&self, frame: &str, other: &str) -> bool {
        let sheet = |id: &str| self.shot.sheets.iter().find(|sheet| sheet.overlay.to == id);
        let before = |id: &&str| {
            let opener = sheet(id)?.opener.as_deref()?;
            Some(self.surface(opener)).filter(|next| next != id)
        };
        let mut chain = std::iter::successors(Some(frame), before);
        chain
            .by_ref()
            .take(self.shot.sheets.len() + 1)
            .any(|id| id == other)
    }

    /// Whether a point is in the gap between a frame and the layer it opened next to.
    pub(super) fn is_between(&self, sheet: &Sheet, point: Point) -> bool {
        let Place::Beside(beside) = place_of(&sheet.overlay) else {
            return false;
        };
        self.bounds(&sheet.overlay.to).is_some_and(|area| {
            let area = geometry::grow(area, beside.gap.clamp(0., 40.) + 1.);
            (area.x..=area.x + area.width).contains(&point.x)
                && (area.y..=area.y + area.height).contains(&point.y)
        })
    }

    /// The nearest frame around a point that can scroll that way, and by how much.
    pub(super) fn port(&self, point: Point, by: [f32; 2]) -> Option<(&Port, [f32; 2])> {
        let Ground::On(frame) = self.ground(point) else {
            return None;
        };
        let is_port = |item: &Item| self.ports.iter().any(|port| port.id == item.node.id);
        let mut under = self.under(frame, point);
        let item = under.find(|item| is_port(item) || self.stops(item, point))?;
        let around = || {
            let around = self.around(item);
            around.filter_map(|item| self.ports.iter().find(|port| port.id == item.node.id))
        };
        let moved = |port: &Port, by: [f32; 2]| {
            let to = [0, 1].map(|axis| (port.offset[axis] + by[axis]).clamp(0., port.range[axis]));
            (to != port.offset).then_some(to)
        };
        let straight = around().find_map(|port| Some((port, moved(port, by)?)));
        // A wheel that only turns one way moves what only scrolls the other way, unless something
        // around it scrolls the way it turns.
        let tall = || around().any(|port| port.range[1] > 0.);
        straight.or_else(|| {
            let turned = [by[1], 0.];
            let port = around().find(|port| port.range[0] > 0.)?;
            let to = moved(port, turned).filter(|_| by[0] == 0. && !tall())?;
            Some((port, to))
        })
    }

    /// Frames around a layer that scroll, with the offsets that bring it into view.
    pub(super) fn reveal(&self, layer: &str) -> Vec<(String, [f32; 2])> {
        let Some(item) = self.scene().get(layer) else {
            return vec![];
        };
        let mut middle = item.to_world(Point {
            x: item.local.width / 2.,
            y: item.local.height / 2.,
        });
        let mut offsets = vec![];
        let mut inside = item;
        for frame in self.around(item).skip(1) {
            let child = std::mem::replace(&mut inside, frame);
            let Some(port) = self.ports.iter().find(|port| port.id == frame.node.id) else {
                continue;
            };
            let at = frame.to_local(middle);
            let at = [at.x, at.y];
            let view = [frame.local.width, frame.local.height.min(self.slide.height)];
            let to = [0, 1].map(|axis| {
                let to = port.offset[axis] + at[axis] - view[axis] / 2.;
                to.clamp(0., port.range[axis])
            });
            // The frames around this one have to show the layer where it is after that.
            let place = [child.local.x, child.local.y];
            let moves = |offset: [f32; 2], axis: usize| match child.node.design.pin() {
                None => offset[axis],
                Some(Pin::Sticky) => offset[axis].min(place[axis]),
                Some(Pin::Fixed) => 0.,
            };
            let [x, y] = [0, 1].map(|axis| at[axis] + moves(port.offset, axis) - moves(to, axis));
            middle = frame.to_world(Point { x, y });
            offsets.push((port.id.clone(), to));
        }
        offsets
    }

    /// What a value is now, looked up from a layer outwards, with the layer it belongs to.
    pub fn value(
        &self,
        document: &Document,
        layer: &str,
        name: &str,
    ) -> Option<((String, String), Scalar)> {
        let item = self.scene().get(layer)?;
        let mut around = self.around(item).map(|item| (&item.node.id, &item.node));
        let own = around.find_map(|(id, node)| Some((id.clone(), first_of(node, name)?)));
        let shown = || {
            let mut frames = self.frames();
            frames.find_map(|id| Some((id.to_owned(), first_of(self.node(id)?, name)?)))
        };
        let far = || elsewhere(document, &self.shot.values, name);
        let (owner, first) = own.or_else(shown).or_else(far)?;
        let key = (owner, name.to_owned());
        let now = self.shot.values.get(&key).cloned().unwrap_or(first);
        Some((key, now))
    }
}

const SHADE: &str = "#00000066";

fn plain(id: &str, kind: Kind, [width, height]: [f32; 2]) -> Node {
    Node {
        id: id.into(),
        kind,
        width,
        height,
        ..Node::default()
    }
}

fn place_of(overlay: &Overlay) -> Place {
    overlay.place.known().copied().unwrap_or_default()
}

fn first_of(node: &Node, name: &str) -> Option<Scalar> {
    if !node.design.prototype.contains_key("values") {
        return None;
    }
    node.design.values().remove(name)
}

/// A value that another screen has, so that one screen can show what was typed on another. One
/// that someone set comes first.
fn elsewhere(document: &Document, values: &Values, name: &str) -> Option<(String, Scalar)> {
    let of = |id: &String| {
        let node = document.nodes.get(id).filter(|node| !node.component)?;
        Some((id.clone(), first_of(node, name)?))
    };
    let set = |id: &&String| values.contains_key(&((*id).clone(), name.to_owned()));
    let mut known = document.roots.iter().filter(set);
    known
        .find_map(of)
        .or_else(|| document.roots.iter().find_map(of))
}

/// Reads values from an expanded tree, from a layer outwards.
struct Reader<'a> {
    document: &'a Document,
    values: &'a Values,
    /// The screen and what is on top.
    frames: &'a [&'a str],
    parents: HashMap<&'a str, &'a str>,
    /// Layers that have values, with what those are at first.
    owners: HashMap<&'a str, BTreeMap<String, Scalar>>,
}

impl<'a> Reader<'a> {
    fn new(
        document: &'a Document,
        values: &'a Values,
        frames: &'a [&'a str],
        nodes: &'a BTreeMap<String, Node>,
    ) -> Self {
        let children = |(id, node): (&'a String, &'a Node)| {
            let children = node.children.iter();
            children.map(move |child| (child.as_str(), id.as_str()))
        };
        let owners = nodes
            .iter()
            .filter(|(_, node)| node.design.prototype.contains_key("values"));
        Self {
            document,
            values,
            frames,
            parents: nodes.iter().flat_map(children).collect(),
            owners: owners
                .map(|(id, node)| (id.as_str(), node.design.values()))
                .collect(),
        }
    }

    /// A layer and every layer it is in.
    fn around<'b>(&'b self, layer: &'b str) -> impl Iterator<Item = &'b str> {
        std::iter::successors(Some(layer), |id| self.parents.get(id).copied())
    }

    fn read(&self, layer: &str, name: &str) -> Option<Scalar> {
        let mut places = self.around(layer).chain(self.frames.iter().copied());
        let own = places.find_map(|id| {
            let first = self.owners.get(id)?.get(name)?;
            Some((id.to_owned(), first.clone()))
        });
        let (owner, first) = own.or_else(|| elsewhere(self.document, self.values, name))?;
        let now = self.values.get(&(owner, name.to_owned()));
        Some(now.cloned().unwrap_or(first))
    }
}

/// The variant that a tied instance shows, from the one it shows otherwise.
pub(crate) fn tied<'a>(
    document: &'a Document,
    component: &str,
    tie: &Tie,
    on: bool,
) -> Option<&'a str> {
    let (_, family): (_, &VariantFamily) = document
        .built_on(component)
        .find_map(|id| document.family_of(id))?;
    let member = document
        .built_on(component)
        .find(|id| family.variants.contains_key(*id))?;
    let value = if on { &tie.on } else { &tie.off };
    let to = family.switch(member, &tie.property, value)?;
    document.is_component(to).then_some(to)
}

/// The layers of the screen and what is on top, with variants that values choose.
fn expand(
    document: &Document,
    frames: &[&str],
    shot: &Shot,
) -> Result<(BTreeMap<String, Node>, Looks), String> {
    let mut looks = shot.looks.clone();
    let mut turns = 0;
    loop {
        let mut nodes = BTreeMap::new();
        let mut instances = Looks::new();
        for frame in frames {
            let staged = document.staged(frame, &looks)?;
            nodes.extend(staged.nodes);
            instances.extend(staged.instances);
        }
        let mut changed = false;
        let reader = Reader::new(document, &shot.values, frames, &nodes);
        for (id, look) in &instances {
            let Some(tie) = nodes.get(id).and_then(|node| node.design.tie()) else {
                continue;
            };
            let on = tie.pass(&|name| reader.read(id, name));
            let now = look.lasting.as_deref();
            let to = now.and_then(|now| tied(document, now, &tie, on));
            if let Some(to) = to.filter(|to| Some(*to) != now) {
                looks.entry(id.clone()).or_default().lasting = Some(to.into());
                changed = true;
            }
        }
        turns += 1;
        if !changed || turns == MOST_TURNS {
            return Ok((nodes, instances));
        }
    }
}

/// Shows layers the way they look in the states that values and the pointer bring.
fn apply_states(
    document: &Document,
    shot: &Shot,
    frames: &[&str],
    nodes: &mut BTreeMap<String, Node>,
) {
    let posed: Vec<Node> = {
        let reader = Reader::new(document, &shot.values, frames, nodes);
        let owners = nodes
            .iter()
            .filter(|(_, node)| node.design.prototype.contains_key("states"));
        let owners: HashMap<&str, BTreeMap<String, State>> = owners
            .map(|(id, node)| (id.as_str(), node.design.states()))
            .collect();
        // States that show, with their turn. A later one wins where both change something.
        let mut shown: BTreeMap<(&str, &str), u8> = BTreeMap::new();
        for (id, states) in &owners {
            for (name, state) in states {
                let caused = || shot.states.contains(&((*id).to_owned(), name.clone()));
                let (turn, shows) = match state.on {
                    None => (0, state.passes(&|value| reader.read(id, value))),
                    Some(Moment::Hover) => (1, caused()),
                    Some(Moment::Press) => (2, caused()),
                };
                if shows {
                    shown.insert((id, name), turn);
                }
            }
        }
        if shown.is_empty() {
            return;
        }
        let pose = |(id, node): (&String, &Node)| {
            let settings = node.design.prototype.keys();
            let names = settings.filter_map(|setting| setting.strip_prefix(IN));
            let mut turns: Vec<(u8, &str)> = names
                .filter_map(|name| {
                    // The nearest layer that has the state decides, also when it doesn't show.
                    let has = |id: &&str| owners.get(id).is_some_and(|own| own.contains_key(name));
                    let owner = reader.around(id).find(has)?;
                    Some((*shown.get(&(owner, name))?, name))
                })
                .collect();
            turns.sort_unstable();
            turns
                .into_iter()
                .fold(None, |posed: Option<Node>, (_, name)| {
                    let now = posed.as_ref().unwrap_or(node);
                    now.in_state(name).or(posed)
                })
        };
        nodes.iter().filter_map(pose).collect()
    };
    for node in posed {
        nodes.insert(node.id.clone(), node);
    }
}

/// Shows values in text layers, and the layers whose conditions are met.
fn apply_values(
    document: &Document,
    shot: &Shot,
    frames: &[&str],
    nodes: &mut BTreeMap<String, Node>,
) {
    let mut texts = vec![];
    let mut templates = vec![];
    let mut shown = vec![];
    {
        let reader = Reader::new(document, &shot.values, frames, nodes);
        for (id, node) in nodes.iter() {
            if template::may_read(node)
                && let Some(text) = template::fill(&node.text, |name| reader.read(id, name))
            {
                templates.push((id.to_owned(), text));
            }
            if let Some(tests) = node.design.shows_when() {
                shown.push((id.clone(), tests.pass(&|name| reader.read(id, name))));
            }
            if let Some(input) = node.design.text_value()
                && let Some(value) = reader.read(id, &input.value)
                && !value.is_empty()
                && let Some(text) = text_in(nodes, id)
            {
                texts.push((text.to_owned(), value.shown()));
            }
        }
    }
    for (id, visible) in shown {
        if let Some(node) = nodes.get_mut(&id) {
            node.visible = visible;
        }
    }
    // Explicit bindings and fields take precedence over their placeholder text.
    for (id, text) in templates.into_iter().chain(texts) {
        if let Some(node) = nodes.get_mut(&id) {
            node.set_text(text);
        }
    }
}

/// The text layer that shows a value: the layer itself, or the first one in it.
fn text_in<'a>(nodes: &'a BTreeMap<String, Node>, id: &'a str) -> Option<&'a str> {
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        let node = nodes.get(id)?;
        if node.kind == Kind::Text {
            return Some(id);
        }
        stack.extend(node.children.iter().rev().map(String::as_str));
    }
    None
}

/// Whether a screen looks different at another width.
fn bends(nodes: &BTreeMap<String, Node>, screen: &str) -> bool {
    nodes.get(screen).is_some_and(|root| {
        let mut children = root.children.iter().filter_map(|id| nodes.get(id));
        root.layout.direction != Direction::Free
            || children.any(|child| child.visible && child.width_mode == Sizing::Fill)
    })
}

/// Moves a layer and everything in it.
fn shift(scene: &mut Scene, index: usize, by: [f32; 2]) {
    if by == [0.; 2] {
        return;
    }
    let inside = scene.items[index + 1..].iter();
    let inside = inside.take_while(|item| item.parent_index.is_some_and(|parent| parent >= index));
    let end = index + 1 + inside.count();
    for item in &mut scene.items[index..end] {
        item.world = item.world.post_translate(by[0], by[1]);
        for area in [&mut item.bounds, &mut item.reach] {
            area.x += by[0];
            area.y += by[1];
        }
    }
}

/// Scrolls the frames that do, and gives where they are. `seen` is the size of the player.
fn pose(scene: &mut Scene, shot: &Shot, seen: [f32; 2]) -> Vec<Port> {
    let mut ports = vec![];
    for index in 0..scene.items.len() {
        let item = &scene.items[index];
        let size = [item.local.width, item.local.height];
        let mut scroll = item.node.design.scroll();
        // What the player cuts off can always be seen in full.
        let mut sheets = shot.sheets.iter();
        let is_frame =
            item.node.id == shot.screen || sheets.any(|sheet| sheet.overlay.to == item.node.id);
        if is_frame && size[1] > seen[1] {
            scroll = Some(match scroll {
                None | Some(Scroll::Vertical) => Scroll::Vertical,
                Some(_) => Scroll::Both,
            });
        }
        let Some(scroll) = scroll.filter(|_| item.node.kind == Kind::Frame) else {
            continue;
        };
        let mut view = size;
        if is_frame {
            view[1] = view[1].min(seen[1]);
        }
        let content = content(scene, index);
        let axes = scroll.axes();
        let range = [0, 1].map(|axis| {
            let room = (content[axis] - view[axis]).max(0.);
            if axes[axis] { room } else { 0. }
        });
        let item = &mut scene.items[index];
        item.node.clip = true;
        let wanted = shot.scroll.get(&item.node.id).copied().unwrap_or_default();
        let offset = [0, 1].map(|axis| wanted[axis].clamp(0., range[axis]));
        let id = item.node.id.clone();
        let world = item.world;
        for child in item.children.clone() {
            let child_item = &scene.items[child];
            let place = [child_item.local.x, child_item.local.y];
            let own = [child_item.local.width, child_item.local.height];
            let by = [0, 1].map(|axis| {
                let at = place[axis];
                match child_item.node.design.pin() {
                    None => -offset[axis],
                    // Until it reaches the edge, and never past it.
                    Some(Pin::Sticky) => (offset[axis] - at).max(0.) - offset[axis],
                    Some(Pin::Fixed) if range[axis] == 0. => 0.,
                    // It keeps its distance to the edge it is drawn closer to.
                    Some(Pin::Fixed) => {
                        let far = at + own[axis] / 2. > size[axis] / 2.;
                        let to = if far {
                            view[axis] - (size[axis] - at)
                        } else {
                            at
                        };
                        to.clamp(0., (view[axis] - own[axis]).max(0.)) - at
                    }
                }
            });
            let by = geometry::map(world, Point { x: by[0], y: by[1] });
            let origin = geometry::map(world, Point { x: 0., y: 0. });
            shift(scene, child, [by.x - origin.x, by.y - origin.y]);
        }
        ports.push(Port { id, range, offset });
    }
    ports
}

/// How far the layers in a frame go, in its own space.
pub(crate) fn content(scene: &Scene, index: usize) -> [f32; 2] {
    let root = &scene.items[index];
    let mut far = [root.local.width, root.local.height];
    let [_, right, bottom, _] = match root.node.layout.direction {
        Direction::Free => [0.; 4],
        _ => root.node.layout.padding,
    };
    let mut stack: Vec<(usize, [f32; 2])> = vec![(index, [0.; 2])];
    while let Some((at, from)) = stack.pop() {
        for child in &scene.items[at].children {
            let item = &scene.items[*child];
            let floats = root.node.layout.direction == Direction::Free || item.node.flow.absolute;
            let own = at == index;
            if !item.visible || floats && own && item.node.design.pin() == Some(Pin::Fixed) {
                continue;
            }
            let place = [from[0] + item.local.x, from[1] + item.local.y];
            let padding = if own && !floats {
                [right, bottom]
            } else {
                [0.; 2]
            };
            let size = [item.local.width, item.local.height];
            for axis in [0, 1] {
                far[axis] = far[axis].max(place[axis] + size[axis] + padding[axis]);
            }
            if !item.node.clip && item.node.design.scroll().is_none() {
                stack.push((*child, place));
            }
        }
    }
    far
}

/// Puts pinned layers in front of the ones that scroll under them, for drawing and for the
/// pointer.
fn raise(scene: &mut Scene) {
    let rank = |item: &Item| match item.node.design.pin() {
        None => 0,
        Some(Pin::Sticky) => 1,
        Some(Pin::Fixed) => 2,
    };
    let mut order = vec![];
    let roots = 0..scene.items.len();
    let roots = roots.filter(|index| scene.items[*index].parent_index.is_none());
    let mut stack: Vec<usize> = roots.rev().collect();
    while let Some(index) = stack.pop() {
        order.push(index);
        let mut children = if scene.items[index].node.is_boolean() {
            boolean::members(&scene.items, index).collect()
        } else {
            scene.items[index].children.clone()
        };
        children.sort_by_key(|child| rank(&scene.items[*child]));
        stack.extend(children.iter().rev());
    }
    let mut now = vec![0; order.len()];
    for (at, old) in order.iter().enumerate() {
        now[*old] = at;
    }
    let mut items: Vec<Option<Item>> = std::mem::take(&mut scene.items)
        .into_iter()
        .map(Some)
        .collect();
    scene.items = order.iter().filter_map(|old| items[*old].take()).collect();
    for item in &mut scene.items {
        item.parent_index = item.parent_index.map(|parent| now[parent]);
        for child in &mut item.children {
            *child = now[*child];
        }
        item.children.sort_unstable();
    }
    let ids = scene.items.iter().enumerate();
    scene.index = ids.map(|(at, item)| (item.node.id.clone(), at)).collect();
}

/// Where a frame on top goes, which is laid out at the top left.
fn beside(scene: &Scene, sheet: &Sheet, [width, height]: [f32; 2]) -> [f32; 2] {
    let Some(item) = scene.get(&sheet.overlay.to) else {
        return [0.; 2];
    };
    let own = [item.local.width, item.local.height];
    let room = [width - own[0], height - own[1]];
    let middle = room.map(|room| room / 2.);
    let at = match place_of(&sheet.overlay) {
        Place::Center => middle,
        Place::Top => [middle[0], 0.],
        Place::Bottom => [middle[0], room[1]],
        Place::Left => [0., middle[1]],
        Place::Right => [room[0], middle[1]],
        Place::TopLeft => [0.; 2],
        Place::TopRight => [room[0], 0.],
        Place::BottomLeft => [0., room[1]],
        Place::BottomRight => room,
        Place::Beside(beside) => {
            let opener = sheet.opener.as_ref().and_then(|id| scene.get(id));
            let Some(area) = opener.map(|item| item.bounds) else {
                return middle;
            };
            let start = [area.x, area.y];
            let end = [area.x + area.width, area.y + area.height];
            let (axis, mut after) = match beside.side {
                Edge::Left => (0, false),
                Edge::Right => (0, true),
                Edge::Top => (1, false),
                Edge::Bottom => (1, true),
            };
            let free = |after: bool| {
                let all = [width, height][axis];
                let room = if after { all - end[axis] } else { start[axis] };
                room - beside.gap - own[axis]
            };
            // On the other side when it doesn't fit and there is more room.
            if free(after) < 0. && free(!after) > free(after) {
                after = !after;
            }
            let mut at = [0.; 2];
            at[axis] = if after {
                end[axis] + beside.gap
            } else {
                start[axis] - beside.gap - own[axis]
            };
            let across = 1 - axis;
            at[across] = match beside.align {
                Along::Start => start[across],
                Along::Center => (start[across] + end[across] - own[across]) / 2.,
                Along::End => end[across] - own[across],
            };
            at
        }
    };
    [0, 1].map(|axis| at[axis].clamp(0., room[axis].max(0.)))
}

impl Slide {
    /// Draws the layers that `keep` picks and what is in them, on nothing.
    fn part(
        &self,
        document: &Document,
        scale: f32,
        keep: impl Fn(&Item) -> bool,
    ) -> Result<Picture, String> {
        let mut scene = self.scene().clone();
        for index in 0..scene.items.len() {
            let parent = scene.items[index].parent_index;
            let inside =
                parent.is_some_and(|p| scene.items[p].visible && scene.items[p].parent.is_some());
            let item = &mut scene.items[index];
            item.visible &= inside || keep(item);
            item.node.visible = item.visible;
        }
        self.drawn(document, &scene, scale)
    }
}

/// The part of a layer that shows on the screen.
pub(super) fn seen(view: &View, item: &Item) -> Option<Rect> {
    let screen = Rect {
        x: 0.,
        y: 0.,
        width: view.slide.width,
        height: view.slide.height,
    };
    let clips = view.around(item).skip(1).filter(|layer| layer.node.clip);
    clips
        .map(|layer| layer.bounds)
        .try_fold(intersect(item.bounds, screen)?, |area, clip| {
            intersect(area, clip)
        })
}
