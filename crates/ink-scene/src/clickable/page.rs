//! The markup of the screens, with every look a layer can have, and what the player reads.

use super::{
    MOST_BYTES, add,
    found::{self, Found, MOST_LOOKS, look, too_many},
    too_large,
};
use crate::{
    Item, Scene,
    export::label,
    html::{Live, live_layer},
    play::{self, Shot, View, template},
    svg::{escape, n},
};
use ink_model::{
    Document, IN, Kind, Look, Moment, Motion, Node, NodeDesign, Open, Pin, SETTINGS, Scalar,
    Scroll, Sizing, State, Transition, is_trigger,
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write,
    sync::Arc,
};

/// States that follow values and can show together in every combination.
const MOST_TOGETHER: usize = 3;

/// The CSS variable that holds an image.
pub fn image_name(document: &Document, asset: &str) -> Option<String> {
    let at = document.assets.keys().position(|id| id == asset)?;
    Some(format!("--picture-{at}"))
}

/// One way a screen can look.
#[derive(Clone, Default)]
struct Pose {
    /// The component of each instance that shows another one than it is drawn with.
    looks: BTreeMap<String, Look>,
    /// Layers with a state they are in, in the order the states apply.
    states: Vec<(String, String)>,
    /// Layers that values show or hide.
    shown: BTreeMap<String, bool>,
}

/// A screen that is laid out in a pose.
struct Stage {
    pose: Pose,
    scene: Scene,
    /// The component each instance shows.
    components: BTreeMap<String, String>,
}

pub struct Pages<'a> {
    document: &'a Document,
    scene: &'a Scene,
    /// What each layer does, by its expanded path.
    pub layers: Map<String, Value>,
    pub values: BTreeMap<String, BTreeMap<String, Scalar>>,
    /// Values that something in the file names.
    pub used: BTreeSet<String>,
    /// Layers with an element in the file.
    pub written: HashSet<String>,
    pub families: BTreeSet<String>,
    pub warnings: Vec<String>,
    /// Pieces of markup so far, which keeps the names in them apart.
    pieces: usize,
    problem: Option<String>,
    // The rest belongs to the screen that is being written.
    screen: String,
    found: Found,
    stages: usize,
    now: Option<Arc<Stage>>,
    /// Layers that need an element the player can find.
    needed: HashSet<String>,
    /// Text layers that show a value, with its name.
    bound: BTreeMap<String, String>,
    /// The layer that stands for this one while another variant rests, by that component.
    rests: BTreeMap<String, BTreeMap<String, String>>,
    /// Attributes for the element of the look that is written next.
    next: Option<(String, String)>,
}

impl<'a> Pages<'a> {
    pub fn new(document: &'a Document, scene: &'a Scene, warnings: Vec<String>) -> Self {
        Self {
            document,
            scene,
            layers: Map::new(),
            values: BTreeMap::new(),
            used: BTreeSet::new(),
            written: HashSet::new(),
            families: BTreeSet::new(),
            warnings,
            pieces: 0,
            problem: None,
            screen: String::new(),
            found: Found::default(),
            stages: 0,
            now: None,
            needed: HashSet::new(),
            bound: BTreeMap::new(),
            rests: BTreeMap::new(),
            next: None,
        }
    }

    /// The section of a screen, with its size and how it scrolls.
    pub fn screen(
        &mut self,
        id: &str,
        found: Found,
    ) -> Result<(String, [f32; 2], Option<Scroll>), String> {
        self.screen = id.into();
        self.found = found;
        self.stages = 0;
        self.needed = HashSet::from([id.to_owned()]);
        self.bound.clear();
        self.rests.clear();
        let pose = self.first()?;
        let stage = Arc::new(self.lay_out(pose)?);
        let size = stage.scene.items[0].local;
        self.now = Some(stage.clone());
        let mut markup = String::new();
        match self.looks(&stage.scene, &stage.scene.items[0]) {
            Some(looks) => markup.push_str(&looks),
            None => markup.push_str(&self.piece(&stage, id, String::new())),
        }
        if let Some(problem) = self.problem.take() {
            return Err(problem);
        }
        let section = format!(
            "<section data-screen=\"{}\" style=\"position:relative;width:{}px;height:{}px\" \
             hidden>{markup}</section>\n",
            escape(id),
            n(size.width),
            n(size.height),
        );
        let scroll = stage.scene.items[0].node.design.scroll();
        Ok((section, [size.width, size.height], scroll))
    }

    /// How the screen looks before anyone does something, going by what its values are at first.
    fn first(&self) -> Result<Pose, String> {
        let shot = Shot {
            screen: self.screen.clone(),
            ..Shot::default()
        };
        let view = View::staged(self.document, self.scene, shot)?;
        let mut pose = Pose::default();
        for item in &view.slide().scene().items {
            let id = &item.node.id;
            if item.node.design.shows_when().is_some() {
                pose.shown.insert(id.clone(), item.node.visible);
            }
            if item.node.design.tie().is_some()
                && let Some(now) = view.look(self.document, id).and_then(|look| look.lasting)
            {
                pose.looks.insert(id.clone(), look(&now));
            }
        }
        Ok(pose)
    }

    fn lay_out(&mut self, pose: Pose) -> Result<Stage, String> {
        self.stages += 1;
        if self.stages > MOST_LOOKS {
            return Err(too_many(self.document, &self.screen));
        }
        let staged = self.document.staged(&self.screen, &pose.looks)?;
        let components = staged.instances.into_iter();
        let components =
            components.filter_map(|(id, look)| Some((id, look.held.or(look.lasting)?)));
        let mut alone = Document {
            roots: vec![self.screen.clone()],
            nodes: staged.nodes,
            assets: self.document.assets.clone(),
            fonts: self.document.fonts.clone(),
            design: crate::light::only(self.document),
            ..Document::default()
        };
        for (owner, state) in &pose.states {
            alone.pose(owner, state);
        }
        for (id, visible) in &pose.shown {
            if let Some(node) = alone.nodes.get_mut(id) {
                node.visible = *visible;
            }
        }
        if let (Some(root), Some(item)) = (
            alone.nodes.get_mut(&self.screen),
            self.scene.get(&self.screen),
        ) {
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
        let mut scene = crate::resolve_expanded(&alone, &self.scene.images).into_srgb();
        scene.patterns = self.scene.patterns.clone();
        if scene.items.is_empty() {
            return Err("The screen has no size".into());
        }
        let stage = Stage {
            pose,
            scene,
            components: components.collect(),
        };
        self.note(&stage);
        Ok(stage)
    }

    /// Keeps what the player has to know about the layers of a stage.
    fn note(&mut self, stage: &Stage) {
        for (index, item) in stage.scene.items.iter().enumerate() {
            let design = &item.node.design;
            if item.node.kind == Kind::Text && item.visible {
                let first = ink_model::families(&item.node.font_family).next();
                self.families.extend(first.map(str::to_owned));
                if template::may_read(&item.node) {
                    self.need(&stage.scene, index);
                    for (_, formula) in template::formulas(&item.node.text) {
                        self.used.insert(formula.raw.trim().to_owned());
                        for token in formula.tokens {
                            if let template::Token::Name { value } = token {
                                self.used.insert(value);
                            }
                        }
                    }
                }
            }
            if let Some(shown) = design.text_value()
                && let Some(text) = text_in(&stage.scene, index)
            {
                self.need(&stage.scene, text);
                let id = stage.scene.items[text].node.id.clone();
                self.bound.entry(id).or_insert(shown.value);
                let text = &stage.scene.items[text];
                if text.node.width_mode == Sizing::Fit && flows(&stage.scene, text) {
                    add(
                        &mut self.warnings,
                        format!(
                            "{}: layers next to it stay where they are when its text changes",
                            label(text)
                        ),
                    );
                }
            }
            for (name, first) in design.values() {
                let own = self.values.entry(item.node.id.clone()).or_default();
                own.entry(name).or_insert(first);
            }
            let id = &item.node.id;
            let turns = self.found.turns.contains_key(id);
            if turns || !design.interactions.is_empty() || plays(design) {
                self.need(&stage.scene, index);
            }
        }
        for item in &stage.scene.items {
            let id = &item.node.id;
            if !self.needed.contains(id) || self.layers.contains_key(id) {
                continue;
            }
            let component = stage.components.get(id);
            let entry = self.entry(item, component);
            self.layers.insert(id.clone(), entry);
            let warnings = differences(&item.node);
            for warning in warnings {
                add(&mut self.warnings, format!("{}: {warning}", label(item)));
            }
        }
    }

    /// Gives a layer and the ones around it an element the player can find.
    fn need(&mut self, scene: &Scene, index: usize) {
        let chain = std::iter::successors(Some(index), |index| scene.items[*index].parent_index);
        for index in chain {
            if !self.needed.insert(scene.items[index].node.id.clone()) {
                break;
            }
        }
    }

    fn entry(&self, item: &Item, component: Option<&String>) -> Value {
        let mut names = Map::new();
        let turns = self.found.turns.get(&item.node.id);
        for component in turns.iter().flat_map(|turns| turns.looks().into_keys()) {
            let mut built_on = self.document.built_on(component);
            let own = built_on.find_map(|id| {
                let (_, family) = self.document.family_of(id)?;
                family.variants.get(id)
            });
            names.insert(component.into(), json!(own.cloned().unwrap_or_default()));
        }
        json!({
            "interactions": item.node.design.interactions,
            "prototype": settings(&item.node.design),
            "component": component,
            "name": item.node.name,
            "names": names,
        })
    }

    /// One look of a layer, with everything in it.
    fn piece(&mut self, stage: &Arc<Stage>, id: &str, attributes: String) -> String {
        let Some(index) = stage.scene.index.get(id).copied() else {
            return String::new();
        };
        if !stage.scene.items[index].node.visible {
            // A look can be that nothing shows.
            self.written.insert(id.into());
            return format!("<div data-id=\"{}\"{attributes}></div>", escape(id));
        }
        self.pieces += 1;
        let name = format!("ink-{}", self.pieces);
        let before = self.now.replace(stage.clone());
        self.next = Some((id.into(), attributes));
        let markup = live_layer(self.document, &stage.scene, index, name, self);
        self.now = before;
        if markup.len() > MOST_BYTES {
            self.problem.get_or_insert_with(too_large);
        }
        markup
    }

    /// Another way for the screen to look, unless that failed.
    fn another(&mut self, pose: Pose) -> Option<Arc<Stage>> {
        match self.lay_out(pose) {
            Ok(stage) => Some(Arc::new(stage)),
            Err(problem) => {
                self.problem.get_or_insert(problem);
                None
            }
        }
    }

    /// Notes what the layers of a variant stand for while it only shows for a moment.
    fn pair(&mut self, stage: &Stage, instance: &str, to: &str) {
        let look = stage.pose.looks.get(instance);
        if look.is_some_and(|look| look.held.is_some()) {
            return;
        }
        let turns = self.found.turns.get(instance).into_iter();
        let pairs = turns.flat_map(|turns| &turns.held);
        let rests: Vec<String> = pairs
            .filter(|(_, held)| held == to)
            .map(|(rest, _)| rest.clone())
            .collect();
        for rest in rests {
            let mut looks = stage.pose.looks.clone();
            let held = Look {
                lasting: Some(rest.clone()),
                held: Some(to.into()),
            };
            looks.insert(instance.into(), held);
            let Ok(held) = self.document.staged(&self.screen, &looks) else {
                continue;
            };
            let scene = &stage.scene;
            let Some(root) = scene.index.get(instance) else {
                continue;
            };
            let mut stack = vec![(*root, instance.to_owned())];
            while let Some((index, other)) = stack.pop() {
                let Some(node) = held.nodes.get(&other) else {
                    continue;
                };
                let item = &scene.items[index];
                let id = &item.node.id;
                let does = !node.design.interactions.is_empty() || plays(&node.design);
                if *id != other && (does || self.needed.contains(id)) {
                    self.need(scene, index);
                    let own = self.rests.entry(id.clone()).or_default();
                    own.insert(rest.clone(), other.clone());
                }
                let children = item.children.iter().copied();
                stack.extend(children.zip(node.children.iter().cloned()));
            }
        }
    }

    /// Warns when a look would move layers that are not part of it, which stay in the file.
    fn compare(&mut self, before: &Stage, after: &Stage, id: &str) {
        let Some(index) = before.scene.index.get(id).copied() else {
            return;
        };
        let items = &before.scene.items;
        let around: Vec<usize> =
            std::iter::successors(items[index].parent_index, |at| items[*at].parent_index)
                .collect();
        let inside = items[index + 1..].iter();
        let inside = inside.take_while(|item| item.parent_index.is_some_and(|at| at >= index));
        let inside = index..=index + inside.count();
        let moves = items.iter().enumerate().any(|(at, item)| {
            if inside.contains(&at) || around.contains(&at) || !item.visible {
                return false;
            }
            let other = after.scene.get(&item.node.id).map(|item| item.local);
            other.is_some_and(|to| {
                let far = |a: f32, b: f32| (a - b).abs() > 0.5;
                let from = item.local;
                far(from.x, to.x)
                    || far(from.y, to.y)
                    || far(from.width, to.width)
                    || far(from.height, to.height)
            })
        });
        if moves {
            let name = label(&items[index]);
            add(
                &mut self.warnings,
                format!("{name}: layers around it stay where they are when it changes"),
            );
        }
    }

    /// The states of a layer as other looks of it.
    fn states(&mut self, out: &mut String, stage: &Arc<Stage>, id: &str, of: Option<&str>) {
        let Some(item) = stage.scene.get(id) else {
            return;
        };
        let states = item.node.design.states();
        let count = states.values().filter(|state| state.on.is_none()).count();
        if count > MOST_TOGETHER {
            let name = label(item);
            add(
                &mut self.warnings,
                format!("{name}: only one of its states that follow values shows at a time"),
            );
        }
        for (label, names) in mixes(&states) {
            let mut pose = stage.pose.clone();
            pose.states
                .extend(names.into_iter().map(|name| (id.to_owned(), name)));
            let Some(posed) = self.another(pose) else {
                return;
            };
            self.compare(stage, &posed, id);
            let of = of.map_or_else(String::new, |of| format!(" data-of=\"{}\"", escape(of)));
            let attributes = format!(" data-look=\"state:{}\"{of} hidden", escape(&label));
            out.push_str(&self.piece(&posed, id, attributes));
        }
    }
}

impl Live for Pages<'_> {
    fn looks(&mut self, _: &Scene, item: &Item) -> Option<String> {
        if self.problem.is_some() {
            return Some(String::new());
        }
        let id = item.node.id.as_str();
        let drawn = self.now.clone()?;
        let is_conditional = item.node.design.shows_when().is_some();
        let is_hidden = !item.node.visible;
        if is_hidden && !is_conditional && !comes(&item.node.design) {
            return None;
        }
        let now = drawn.components.get(id).cloned();
        let turns = self.found.turns.get(id).filter(|_| now.is_some());
        let turns = turns.cloned();
        let has_states = !item.node.design.states().is_empty();
        if turns.is_none() && !has_states && !is_conditional {
            return None;
        }
        let mut stage = drawn.clone();
        if is_conditional && (is_hidden || flows(&drawn.scene, item)) {
            let mut pose = drawn.pose.clone();
            pose.shown.insert(id.into(), is_hidden);
            let other = self.another(pose)?;
            self.compare(&drawn, &other, id);
            if is_hidden {
                stage = other;
            }
        }
        let hidden = if is_hidden { " hidden" } else { "" };
        let mut out = String::new();
        let Some(turns) = turns else {
            let look = if has_states { " data-look=\"\"" } else { "" };
            out.push_str(&self.piece(&stage, id, format!("{look}{hidden}")));
            self.states(&mut out, &stage, id, None);
            return Some(out);
        };
        let now = now.unwrap_or_default();
        let parents = drawn.scene.items[drawn.scene.index[id]].parent_index;
        let around = std::iter::successors(parents, |at| drawn.scene.items[*at].parent_index);
        let around: Vec<&String> = around
            .filter_map(|at| drawn.components.get(&drawn.scene.items[at].node.id))
            .collect();
        let looks = turns.looks().into_iter();
        let others = looks.filter(|(to, _)| *to != now && !around.iter().any(|id| *id == to));
        let first = std::iter::once((now.as_str(), None));
        for (component, look) in first.chain(others.map(|(to, look)| (to, Some(look)))) {
            let is_now = look.is_none();
            let turned = if let Some(look) = look {
                let mut pose = stage.pose.clone();
                pose.looks.insert(id.into(), look);
                let turned = self.another(pose)?;
                self.compare(&stage, &turned, id);
                turned
            } else {
                stage.clone()
            };
            self.pair(&turned, id, component);
            let hidden = if is_now { hidden } else { " hidden" };
            let attributes = format!(" data-look=\"{}\"{hidden}", escape(component));
            out.push_str(&self.piece(&turned, id, attributes));
            self.states(&mut out, &turned, id, Some(component));
        }
        Some(out)
    }

    fn marks(&mut self, item: &Item) -> Option<String> {
        let id = &item.node.id;
        let look = self.next.take_if(|(next, _)| next == id);
        if look.is_none() && !self.needed.contains(id) {
            return None;
        }
        self.written.insert(id.clone());
        let mut marks = format!(" data-id=\"{}\"", escape(id));
        match item.node.design.pin() {
            Some(Pin::Fixed) => marks.push_str(" data-pin=\"fixed\""),
            Some(Pin::Sticky) => marks.push_str(" data-pin=\"sticky\""),
            None => {}
        }
        // It can do something else than in the look the player reads first.
        let own = json!({
            "interactions": item.node.design.interactions,
            "prototype": settings(&item.node.design),
        });
        name_values(&own, &mut self.used);
        let known = self.layers.get(id);
        let same = |part: &str| known.and_then(|known| known.get(part)) == own.get(part);
        if !(same("interactions") && same("prototype")) {
            let _ = write!(marks, " data-own=\"{}\"", escape(&own.to_string()));
        }
        if let Some(rests) = self.rests.get(id) {
            let _ = write!(
                marks,
                " data-rest=\"{}\"",
                escape(&json!(rests).to_string())
            );
        }
        marks.push_str(&look.map(|(_, attributes)| attributes).unwrap_or_default());
        Some(marks)
    }

    fn text(&self, item: &Item) -> Option<String> {
        if !self.bound.contains_key(&item.node.id) && template::may_read(&item.node) {
            let formulas: Vec<_> = template::formulas(&item.node.text)
                .map(|(_, formula)| formula)
                .collect();
            if !formulas.is_empty() {
                let data = json!([item.node.text, formulas]).to_string();
                return Some(format!(
                    " data-text=\"\" data-formulas=\"{}\"",
                    escape(&data)
                ));
            }
        }
        let value = self.bound.get(&item.node.id)?;
        Some(format!(" data-text=\"{}\"", escape(value)))
    }

    fn content(&self, scene: &Scene, index: usize) -> [f32; 2] {
        play::content(scene, index)
    }

    fn image(&self, asset: &str) -> Option<String> {
        self.document.assets.get(asset)?;
        Some(format!("var({})", image_name(self.document, asset)?))
    }

    fn warned(&mut self, warnings: Vec<String>) {
        for warning in warnings {
            add(&mut self.warnings, warning);
        }
    }
}

/// Every combination of states that can show, with what the player calls it and its states in the
/// order they apply.
fn mixes(states: &BTreeMap<String, State>) -> Vec<(String, Vec<String>)> {
    let on = |moment: Option<Moment>| -> Vec<&str> {
        let states = states.iter().filter(|(_, state)| state.on == moment);
        states.map(|(name, _)| name.as_str()).collect()
    };
    let (tests, hover, press) = (on(None), on(Some(Moment::Hover)), on(Some(Moment::Press)));
    let mut sets: Vec<Vec<&str>> = vec![vec![]];
    for name in &tests {
        if tests.len() > MOST_TOGETHER {
            sets.push(vec![name]);
            continue;
        }
        let with = sets.iter().map(|set| [set.as_slice(), &[*name]].concat());
        let with: Vec<_> = with.collect();
        sets.extend(with);
    }
    // Who presses a layer is on it, so what it shows under the pointer stays.
    let mut moments = vec![(vec![], vec![])];
    if !hover.is_empty() {
        moments.push((hover.clone(), hover.clone()));
    }
    if !press.is_empty() {
        moments.push((press.clone(), [hover, press].concat()));
    }
    let mut mixes = vec![];
    for set in &sets {
        for (called, drawn) in &moments {
            let label = [set.as_slice(), called].concat().join("|");
            let names = set.iter().chain(drawn).map(|name| (*name).to_owned());
            if !label.is_empty() {
                mixes.push((label, names.collect()));
            }
        }
    }
    mixes
}

/// Whether one of its own states shows a layer that is hidden otherwise.
fn comes(design: &NodeDesign) -> bool {
    let mut names = design.states().into_keys();
    names.any(|name| {
        let patch = design.changes_in(&name);
        patch.is_some_and(|patch| patch.get("visible") == Some(&Value::Bool(true)))
    })
}

/// The values that tests, settings and actions name, which all do that in `value`.
fn name_values(json: &Value, names: &mut BTreeSet<String>) {
    match json {
        Value::Object(map) => {
            for (key, inner) in map {
                match inner {
                    Value::String(name) if key == "value" => {
                        names.insert(name.clone());
                    }
                    inner => name_values(inner, names),
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|inner| name_values(inner, names)),
        _ => {}
    }
}

/// Settings the player reads. Looks are drawn already, and tests only run in Ink.
fn settings(design: &NodeDesign) -> Map<String, Value> {
    let settings = design.prototype.iter();
    let settings = settings.filter(|(name, _)| !(name.starts_with(IN) || *name == "tests"));
    settings
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn plays(design: &NodeDesign) -> bool {
    !settings(design).is_empty()
}

/// Whether other layers make room for this one.
fn flows(scene: &Scene, item: &Item) -> bool {
    let parent = item.parent_index.map(|parent| &scene.items[parent]);
    parent.is_some_and(|parent| {
        let direction = parent.node.layout.direction;
        direction != ink_model::Direction::Free
            && !item.node.flow.absolute
            && parent.children.len() > 1
    })
}

/// The text layer that shows a value: the layer itself, or the first one in it.
fn text_in(scene: &Scene, index: usize) -> Option<usize> {
    let mut stack = vec![index];
    while let Some(index) = stack.pop() {
        let item = &scene.items[index];
        if item.node.kind == Kind::Text {
            return Some(index);
        }
        stack.extend(item.children.iter().rev());
    }
    None
}

/// What a layer does differently in the file.
fn differences(node: &Node) -> Vec<&'static str> {
    let design = &node.design;
    let mut morphs = false;
    let mut newer = design
        .prototype
        .keys()
        .any(|name| !SETTINGS.contains(&name.as_str()) && !name.starts_with(IN));
    let mut meet = |transition: &Open<Transition>| match transition {
        Open::Known(transition) => morphs |= transition.kind == Motion::Morph,
        Open::Later(_) => newer = true,
    };
    for (trigger, entry) in &design.interactions {
        let Open::Known(entry) = entry else {
            meet(&Open::Later(Value::Null));
            continue;
        };
        if !is_trigger(trigger) || has_later(&entry.actions) {
            meet(&Open::Later(Value::Null));
        }
        found::each(&entry.actions, &mut |action| {
            if let Some(transition) = action.transition() {
                meet(transition);
            }
        });
    }
    for state in design.states().into_values() {
        if let Some(transition) = state.transition {
            meet(&Open::Known(transition));
        }
    }
    let mut found = vec![];
    if morphs {
        found.push("layers dissolve instead of moving to their new places");
    }
    if !design.motion.is_empty() {
        found.push("animations show at rest");
    }
    if ["reactions", ink_model::DRAG]
        .iter()
        .any(|name| design.prototype.contains_key(*name))
    {
        found.push("reactions and dragging only work in Ink");
    }
    if newer {
        found.push("something from a newer Ink does nothing in the file");
    }
    found
}

fn has_later(actions: &[Open<ink_model::Action>]) -> bool {
    actions.iter().any(|action| match action {
        Open::Later(_) => true,
        Open::Known(ink_model::Action::When(when)) => {
            has_later(&when.then) || has_later(&when.otherwise)
        }
        Open::Known(_) => false,
    })
}
