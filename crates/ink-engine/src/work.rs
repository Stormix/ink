use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ink_model::{
    BooleanOp, Command, DEFAULT_PAGE, Direction, Document, Flow, Kind, Looks, Node, Page, Patch,
    PathEdit, Point, merge_patch,
};
use serde_json::{Value, json};

use crate::alone::alone;
use crate::instances::{self, Overrides};
use crate::lists::{self, List, PAGES, members};
use crate::record::{Moved, is_position, leaves, parent_entries};
use crate::stamps::{DOCUMENT, Slot};

mod boolean;

/// How many components can be based on one another. The model allows fewer.
const MAX_CHAIN: usize = 128;

/// Something a command read or is about to replace. A stale batch fails when any of it changed.
pub enum Input {
    Slot(String, Slot),
    /// Every property of a node that is about to be removed or copied.
    Whole(String),
    /// Everything in a list, in order.
    Members(List),
    /// The first members of a list, which give an insertion index its meaning.
    Leading(List, usize),
    /// Overrides at or below a target, or all of them.
    Overrides(String, Option<String>),
    Asset(String),
}

/// A batch in progress. Later commands see the effect of earlier ones.
pub struct Work {
    pub doc: Document,
    pub moved: Moved,
    /// Where layers without a parent go.
    page: String,
    /// Pages whose layers the batch may name, or `None` with `DocumentScope`.
    scope: Option<BTreeSet<String>>,
    parents: HashMap<String, Option<String>>,
    relisted: BTreeSet<List>,
    /// Edited paths whose box is refitted once the batch no longer addresses their coordinates.
    unfitted: BTreeSet<String>,
    /// Pages the batch made.
    created: BTreeSet<String>,
    /// The same for paths inside instances, keyed by virtual ID.
    virtual_paths: BTreeMap<String, Node>,
    /// What each duplication copied, by the original's ID.
    duplicated: Vec<BTreeMap<String, String>>,
    /// Copies with links, which duplication made them and the links it left them with.
    linked: BTreeMap<String, (usize, Vec<(String, String)>)>,
}

impl Work {
    pub fn new(doc: &Document, page: &str, commands: &[Command]) -> Self {
        let whole = commands
            .iter()
            .any(|command| matches!(command, Command::DocumentScope));
        let index = || {
            let mut parents = HashMap::with_capacity(doc.nodes.len());
            parents.extend(
                parent_entries(doc).map(|(id, parent)| (id.into(), parent.map(str::to_owned))),
            );
            parents
        };
        let (doc, parents) = if doc.nodes.len() >= 4096 {
            std::thread::scope(|scope| {
                let parents = scope.spawn(index);
                (
                    doc.clone(),
                    parents
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                )
            })
        } else {
            (doc.clone(), index())
        };
        Self {
            doc,
            moved: Moved::default(),
            page: page.into(),
            scope: (!whole).then(|| BTreeSet::from([page.to_owned()])),
            parents,
            relisted: BTreeSet::new(),
            unfitted: BTreeSet::new(),
            created: BTreeSet::new(),
            virtual_paths: BTreeMap::new(),
            duplicated: Vec::new(),
            linked: BTreeMap::new(),
        }
    }

    /// The first layer a command names on a page the batch is not for, and that page.
    pub fn out_of_scope<'a>(&'a self, command: &'a Command) -> Option<(&'a str, &'a str)> {
        let scope = self.scope.as_ref()?;
        named(command).into_iter().find_map(|id| {
            let id = split(id).0;
            let root = self.ancestors(Some(id)).pop()?;
            let page = &self.doc.nodes.get(root)?.page_id;
            (!scope.contains(page)).then_some((id, page.as_str()))
        })
    }

    /// Where a command puts a layer with this parent.
    fn place(&self, parent: &Option<String>) -> List {
        match parent {
            Some(parent) => List::Layer(parent.clone()),
            None => List::Page(self.page.clone()),
        }
    }

    /// The same for a new layer, which can also name a page made earlier in the batch.
    fn place_new(&self, node: &Node, parent: &Option<String>) -> List {
        let page = &node.page_id;
        if parent.is_none() && page != DEFAULT_PAGE && self.created.contains(page) {
            return List::Page(page.clone());
        }
        self.place(parent)
    }

    /// The list a layer is in.
    fn home(&self, id: &str) -> Option<List> {
        Some(match self.parents.get(id)? {
            Some(parent) => List::Layer(parent.clone()),
            None => List::Page(self.doc.nodes.get(id)?.page_id.clone()),
        })
    }

    pub fn inputs(&self, command: &Command) -> Vec<Input> {
        let mut inputs = Vec::new();
        match command {
            Command::CreatePage { id, .. } => inputs.push(page(id)),
            Command::DuplicatePage { id, new_id, .. } => {
                let list = List::Page(id.clone());
                inputs.extend([page(new_id), page(id)]);
                for id in members(&self.doc, &list).unwrap_or_default() {
                    self.copy_inputs(&id, &mut inputs);
                }
                inputs.push(Input::Members(list));
            }
            Command::RenamePage { id, .. } => {
                let (list, key) = (PAGES.to_owned(), id.clone());
                inputs.push(page(id));
                inputs.push(Input::Slot(DOCUMENT.into(), Slot::Content { list, key }));
            }
            Command::ReorderPage { id, index } => {
                let (list, key) = (PAGES.to_owned(), id.clone());
                inputs.push(page(id));
                inputs.push(Input::Slot(DOCUMENT.into(), Slot::Place { list, key }));
                self.leading(List::Document(PAGES.into()), *index, 2, &mut inputs);
            }
            Command::DeletePage { id } => {
                let list = List::Page(id.clone());
                inputs.push(page(id));
                for id in members(&self.doc, &list).unwrap_or_default() {
                    inputs.extend(self.subtree(&id).into_iter().map(Input::Whole));
                }
                inputs.push(Input::Members(list));
            }
            Command::DocumentScope => {}
            // What the patch changes is compared with later work once it is applied.
            Command::SetDocument { .. } => {}
            Command::SwapComponent { id, master } => {
                inputs.push(Input::Slot(id.clone(), Slot::Node));
                inputs.push(Input::Whole(id.clone()));
                component(master, &mut inputs);
            }
            Command::Create {
                node,
                parent,
                index,
            } => {
                inputs.push(Input::Slot(node.id.clone(), Slot::Node));
                self.destination(&self.place_new(node, parent), *index, 1, &mut inputs);
                if let Some(master) = &node.master {
                    component(master, &mut inputs);
                }
            }
            Command::Update { id, patch } => self.update_inputs(id, patch, &mut inputs),
            Command::Override { id, target, patch } => {
                self.update_inputs(&self.virtual_id(id, target), patch, &mut inputs);
            }
            Command::Reparent { id, parent, index } => {
                for slot in [Slot::Node, Slot::Parent, Slot::Index] {
                    inputs.push(Input::Slot(id.clone(), slot));
                }
                let list = self.place(parent);
                let extra = if self.home(id).as_ref() == Some(&list) {
                    2
                } else {
                    1
                };
                self.destination(&list, *index, extra, &mut inputs);
                let ancestors = self.ancestors(parent.as_deref());
                if ancestors.contains(&id.as_str()) {
                    for ancestor in ancestors {
                        inputs.push(Input::Slot(ancestor.into(), Slot::Parent));
                    }
                }
            }
            Command::Reorder { id, index } => {
                for slot in [Slot::Node, Slot::Parent, Slot::Index] {
                    inputs.push(Input::Slot(id.clone(), slot));
                }
                if let Some(list) = self.home(id) {
                    self.destination(&list, Some(*index), 2, &mut inputs);
                }
            }
            Command::Delete { id } => {
                inputs.push(Input::Slot(id.clone(), Slot::Node));
                inputs.extend(self.subtree(id).into_iter().map(Input::Whole));
            }
            Command::Duplicate { id, new_id, .. } => {
                inputs.push(Input::Slot(new_id.clone(), Slot::Node));
                self.copy_inputs(id, &mut inputs);
            }
            Command::PutAsset { id, .. } => inputs.push(Input::Asset(id.clone())),
            Command::EditPath { id, .. } => {
                let patch = Patch::from_iter([("path".to_owned(), json!(null))]);
                self.update_inputs(id, &patch, &mut inputs);
            }
            Command::Boolean { ids, new_id, .. } | Command::BooleanGroup { ids, new_id, .. } => {
                inputs.push(Input::Slot(new_id.clone(), Slot::Node));
                for id in ids {
                    self.copy_inputs(id, &mut inputs);
                }
                if let Some(Some(parent)) = ids.first().and_then(|id| self.parents.get(id)) {
                    inputs.push(Input::Slot(parent.clone(), Slot::field("layout")));
                }
            }
            Command::Flatten { id } => {
                self.copy_inputs(id, &mut inputs);
                if let Some(Some(parent)) = self.parents.get(id) {
                    inputs.push(Input::Slot(parent.clone(), Slot::field("layout")));
                }
            }
            Command::MakeComponent { id } | Command::UnmakeComponent { id } => {
                for slot in [Slot::Node, Slot::field("component"), Slot::field("kind")] {
                    inputs.push(Input::Slot(id.clone(), slot));
                }
            }
            Command::Instantiate {
                master, id, parent, ..
            } => {
                inputs.push(Input::Slot(id.clone(), Slot::Node));
                component(master, &mut inputs);
                for field in [
                    "name",
                    "width",
                    "height",
                    "width_mode",
                    "height_mode",
                    "flow.width_fallback",
                    "flow.height_fallback",
                    "flow.min_width",
                    "flow.max_width",
                    "flow.min_height",
                    "flow.max_height",
                    "flow.column_span",
                    "flow.row_span",
                ] {
                    inputs.push(Input::Slot(master.clone(), Slot::field(field)));
                }
                self.destination(&self.place(parent), None, 1, &mut inputs);
            }
            Command::Reset { id, target } => {
                let (id, target) = split_reset(id, target);
                inputs.push(Input::Slot(id.into(), Slot::Node));
                inputs.push(Input::Slot(id.into(), Slot::field("kind")));
                inputs.push(Input::Overrides(id.into(), target.map(str::to_owned)));
            }
            Command::Detach { id } => {
                inputs.push(Input::Slot(id.clone(), Slot::Node));
                inputs.push(Input::Whole(id.clone()));
                if let Some(master) = self.doc.nodes.get(id).and_then(|node| node.master.as_ref()) {
                    self.copy_inputs(master, &mut inputs);
                }
            }
        }
        inputs
    }

    fn destination(
        &self,
        list: &List,
        index: Option<usize>,
        extra: usize,
        inputs: &mut Vec<Input>,
    ) {
        match list {
            List::Layer(parent) => {
                inputs.push(Input::Slot(parent.clone(), Slot::Node));
                inputs.push(Input::Slot(parent.clone(), Slot::field("kind")));
                inputs.push(Input::Slot(parent.clone(), Slot::field("layout")));
            }
            List::Page(id) => inputs.push(page(id)),
            List::Document(_) => {}
        }
        if let Some(index) = index {
            self.leading(list.clone(), index, extra, inputs);
        }
    }

    fn leading(&self, list: List, index: usize, extra: usize, inputs: &mut Vec<Input>) {
        // Earlier commands in the batch shift the list, so only an untouched list is safe.
        let shifted = self.relisted.contains(&list);
        let count = if shifted {
            usize::MAX
        } else {
            index.saturating_add(extra)
        };
        inputs.push(Input::Leading(list, count));
    }

    fn copy_inputs(&self, id: &str, inputs: &mut Vec<Input>) {
        inputs.push(Input::Slot(id.into(), Slot::Node));
        for id in self.subtree(id) {
            inputs.push(Input::Members(List::Layer(id.clone())));
            inputs.push(Input::Whole(id));
        }
    }

    fn update_inputs(&self, id: &str, patch: &Patch, inputs: &mut Vec<Input>) {
        let mut slot = |id: &str, slot: Slot| inputs.push(Input::Slot(id.into(), slot));
        let (root, target) = split(id);
        slot(root, Slot::Node);
        slot(root, Slot::field("kind"));
        let node = self.doc.nodes.get(root);
        let resized = patch.contains_key("width") || patch.contains_key("height");
        let leaves = leaves(patch.clone());
        let mut fields: Vec<&str> = leaves.keys().map(String::as_str).collect();
        if (resized || patch.contains_key("path")) && self.is_path(id) {
            fields.extend(["path", "view_box"]);
        }
        let Some(target) = target else {
            for field in &fields {
                slot(root, Slot::field(field));
                if let Some(master) = node.and_then(|node| node.master.as_deref()) {
                    self.source_inputs(root, master, field, 0, &mut slot);
                }
            }
            if fields.iter().any(|field| is_position(field)) {
                slot(root, Slot::Parent);
                slot(root, Slot::field("flow.absolute"));
                if let Some(Some(parent)) = self.parents.get(root) {
                    slot(parent, Slot::field("layout"));
                }
            }
            for (size, mode) in [("width", "width_mode"), ("height", "height_mode")] {
                if patch.contains_key(size) {
                    slot(root, Slot::field(mode));
                }
            }
            return;
        };
        for segment in target.split('/') {
            slot(segment, Slot::Node);
            slot(segment, Slot::Parent);
        }
        // The nearest instance and every instance the path crosses can each supply the value.
        let mut owner = Some(root);
        let mut rest = target;
        while let Some(instance) = owner.take() {
            for field in &fields {
                let (target, field) = (rest.to_owned(), (*field).to_owned());
                slot(instance, Slot::Override { target, field });
            }
            // Swapping the content around the target makes the same path mean another layer.
            let ends = rest.match_indices('/').map(|(at, _)| at);
            for end in ends.chain([rest.len()]) {
                let held = format!("design.replacements.{}", &rest[..end]);
                slot(instance, Slot::Field(held));
            }
            let mut tail = rest;
            while let Some((segment, after)) = tail.split_once('/') {
                tail = after;
                if self
                    .doc
                    .nodes
                    .get(segment)
                    .is_some_and(|node| node.kind == Kind::Instance)
                {
                    owner = Some(segment);
                    rest = after;
                    break;
                }
            }
        }
        let source = target.rsplit('/').next().unwrap_or(target);
        for field in &fields {
            slot(source, Slot::field(field));
            if let Some(master) = self
                .doc
                .nodes
                .get(source)
                .and_then(|node| node.master.as_deref())
            {
                self.source_inputs(source, master, field, 0, &mut slot);
            }
        }
    }

    /// Where an instance's root takes a property from.
    fn source_inputs(
        &self,
        id: &str,
        master: &str,
        field: &str,
        depth: usize,
        slot: &mut impl FnMut(&str, Slot),
    ) {
        slot(
            id,
            Slot::Override {
                target: master.into(),
                field: field.into(),
            },
        );
        if instances::is_own(field) {
            return;
        }
        slot(master, Slot::Node);
        slot(master, Slot::field(field));
        // A component can itself be an instance. Halfway through a batch these can form a cycle.
        let next = self
            .doc
            .nodes
            .get(master)
            .and_then(|node| node.master.as_deref());
        if let Some(next) = next.filter(|_| depth < MAX_CHAIN) {
            self.source_inputs(master, next, field, depth + 1, slot);
        }
    }

    pub fn run(&mut self, command: &Command) -> Result<(), String> {
        if !matches!(command, Command::EditPath { .. }) {
            self.flush_virtual_paths()?;
        }
        match command {
            Command::CreatePage { id, name } => self.create_page(id, name, None),
            Command::DuplicatePage { id, new_id, name } => self.duplicate_page(id, new_id, name),
            Command::RenamePage { id, name } => {
                let index = self.page_index(id)?;
                self.doc.pages[index].name.clone_from(name);
                Ok(())
            }
            Command::ReorderPage { id, index } => {
                let from = self.page_index(id)?;
                if *index >= self.doc.pages.len() {
                    return Err(format!(
                        "Index {index} is past the end; the last is {}",
                        self.doc.pages.len() - 1
                    ));
                }
                let page = self.doc.pages.remove(from);
                self.doc.pages.insert(*index, page);
                self.moved.pages.insert(id.clone());
                self.relisted.insert(List::Document(PAGES.into()));
                Ok(())
            }
            Command::DeletePage { id } => self.delete_page(id),
            Command::DocumentScope => Ok(()),
            Command::SetDocument { patch } => self.doc.patch_metadata(patch),
            Command::SwapComponent { id, master } => {
                self.node(id)?;
                self.doc.swap_master(id, master)
            }
            Command::UnmakeComponent { id } => {
                if !self.node(id)?.component {
                    return Err(format!("{id} is not a component"));
                }
                self.node_mut(id)?.component = false;
                Ok(())
            }
            Command::Create {
                node,
                parent,
                index,
            } => self.create(node, self.place_new(node, parent), *index),
            Command::Update { id, patch } => self.update(id, patch.clone()),
            Command::Override { id, target, patch } => {
                if self.node(id)?.kind != Kind::Instance {
                    return Err(format!("{id} is not an instance"));
                }
                self.update(&self.virtual_id(id, target), patch.clone())
            }
            Command::Reparent { id, parent, index } => {
                self.reparent(id, self.place(parent), *index)
            }
            Command::Reorder { id, index } => {
                self.node(id)?;
                let list = self.home(id).ok_or("The parent is missing")?;
                self.unlist(id);
                self.list(id, list, Some(*index))
            }
            Command::Delete { id } => self.delete(id),
            Command::Duplicate { id, new_id, offset } => self.duplicate(id, new_id, *offset),
            Command::PutAsset { id, asset } => {
                self.doc.assets.insert(id.clone(), asset.clone());
                Ok(())
            }
            Command::EditPath { id, edit } => self.edit_path(id, edit),
            Command::Boolean {
                ids,
                operation,
                new_id,
            } => self.boolean(ids, *operation, new_id),
            Command::BooleanGroup {
                ids,
                operation,
                new_id,
            } => self.boolean_group(ids, *operation, new_id),
            Command::Flatten { id } => self.flatten(id),
            Command::MakeComponent { id } => {
                self.node_mut(id)?.component = true;
                Ok(())
            }
            Command::Instantiate {
                master,
                id,
                parent,
                x,
                y,
            } => {
                let source = self.node(master)?;
                if !source.component {
                    return Err(format!("{master} is not a component"));
                }
                let node = Node {
                    id: id.clone(),
                    name: source.name.clone(),
                    kind: Kind::Instance,
                    master: Some(master.clone()),
                    x: *x,
                    y: *y,
                    width: source.width,
                    height: source.height,
                    width_mode: source.width_mode,
                    height_mode: source.height_mode,
                    flow: Flow {
                        absolute: false,
                        ..source.flow
                    },
                    ..Node::default()
                };
                self.create(&node, self.place(parent), None)
            }
            Command::Reset { id, target } => {
                let (id, target) = split_reset(id, target);
                self.reset(id, target)
            }
            Command::Detach { id } => self.detach(id),
        }
    }

    /// Settles what must wait for the whole batch.
    pub fn finish(&mut self, before: &Document) -> Result<(), String> {
        self.flush_virtual_paths()?;
        self.join_copies();
        for id in std::mem::take(&mut self.unfitted) {
            if let Some(node) = self.doc.nodes.get_mut(&id) {
                refit(node);
            }
        }
        self.resize_instances(before);
        Ok(())
    }

    /// Points links between screens that were duplicated one by one at the copies.
    ///
    /// A screen copied more than once leaves no way to tell which copy was meant, so links to it
    /// stay. So do links that something else in the batch changed.
    fn join_copies(&mut self) {
        if self.duplicated.len() < 2 {
            return;
        }
        let mut only: BTreeMap<&str, Option<&str>> = BTreeMap::new();
        for (source, copy) in self.duplicated.iter().flatten() {
            only.entry(source)
                .and_modify(|copy| *copy = None)
                .or_insert(Some(copy));
        }
        for (id, (made, links)) in &self.linked {
            // Links within one duplication already lead to its own copies.
            let own: HashSet<&str> = self.duplicated[*made]
                .values()
                .map(String::as_str)
                .collect();
            if let Some(node) = self.doc.nodes.get_mut(id)
                && node.links() == *links
            {
                node.retarget(&|target| {
                    let copy = only.get(target).copied().flatten();
                    copy.filter(|_| !own.contains(target)).map(str::to_owned)
                });
            }
        }
    }

    /// Instances store their own size, so those still at their component's size follow it here.
    fn resize_instances(&mut self, before: &Document) {
        // A component can be an instance of another, so each round can resize the next one.
        for _ in 0..MAX_CHAIN {
            let resized: HashMap<String, (Size, Size)> = before
                .nodes
                .values()
                .filter(|old| old.component)
                .filter_map(|old| Some((old, self.doc.nodes.get(&old.id)?)))
                .filter(|(old, new)| size(old) != size(new))
                .map(|(old, new)| (old.id.clone(), (size(old), size(new))))
                .collect();
            if resized.is_empty() {
                break;
            }
            let mut changed = false;
            for node in self.doc.nodes.values_mut() {
                changed |= follow_size(node, &resized);
            }
            if !changed {
                break;
            }
        }
    }

    fn node(&self, id: &str) -> Result<&Node, String> {
        self.doc
            .nodes
            .get(id)
            .ok_or_else(|| match id.split_once('/') {
                Some((instance, _)) => {
                    format!(
                        "{id} belongs to instance {instance}. Edit its component or detach it first"
                    )
                }
                None => format!("There is no layer {id}"),
            })
    }

    fn node_mut(&mut self, id: &str) -> Result<&mut Node, String> {
        self.node(id)?;
        self.doc
            .nodes
            .get_mut(id)
            .ok_or_else(|| format!("There is no layer {id}"))
    }

    fn subtree(&self, id: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            if let Some(node) = self.doc.nodes.get(id) {
                found.push(id.to_owned());
                stack.extend(node.children.iter().map(String::as_str));
            }
        }
        found
    }

    /// The node and everything above it.
    pub fn ancestors<'a>(&'a self, id: Option<&'a str>) -> Vec<&'a str> {
        std::iter::successors(id, |id| self.parents.get(*id)?.as_deref()).collect()
    }

    fn virtual_id(&self, id: &str, target: &str) -> String {
        let master = self
            .doc
            .nodes
            .get(id)
            .and_then(|node| node.master.as_deref());
        if target.is_empty() || Some(target) == master {
            id.into()
        } else {
            format!("{id}/{target}")
        }
    }

    fn is_path(&self, id: &str) -> bool {
        let source = id.rsplit('/').next().unwrap_or(id);
        let mut node = self.doc.nodes.get(source);
        for _ in 0..MAX_CHAIN {
            match node.and_then(|node| node.master.as_ref()) {
                Some(master) => node = self.doc.nodes.get(master),
                None => break,
            }
        }
        node.is_some_and(Node::draws_path) || self.bends_text(id)
    }

    /// Whether an instance sets a text in it along a path.
    fn bends_text(&self, id: &str) -> bool {
        let (root, Some(target)) = split(id) else {
            return false;
        };
        let patch = self.doc.nodes.get(root);
        let patch = patch.and_then(|node| node.overrides.get(target));
        let shape = patch.and_then(|patch| patch.get("shape"));
        shape.is_some_and(|shape| shape.get("text_path").is_some_and(|style| !style.is_null()))
    }

    /// The node as drawn, with component properties and overrides applied.
    fn effective(&self, id: &str) -> Result<Node, String> {
        if let Some(node) = self
            .doc
            .nodes
            .get(id)
            .filter(|node| node.kind != Kind::Instance)
        {
            return Ok(node.clone());
        }
        let mut expanded = self.doc.expanded()?;
        expanded
            .nodes
            .remove(id)
            .ok_or_else(|| format!("There is no layer {id}"))
    }

    /// The stored node behind an ID, without what instances add to it.
    fn source(&self, id: &str) -> Result<Node, String> {
        let (root, Some(target)) = split(id) else {
            return self.node(id).cloned();
        };
        instances::source(&self.doc, self.node(root)?, target)
            // Content that an instance replaced has no layer of its own.
            .map_or_else(|| self.effective(id), |node| Ok(node.clone()))
    }

    fn unused(&self, id: &str) -> Result<(), String> {
        if id.trim().is_empty() || id.contains('/') {
            return Err("New layers need a non-empty ID without “/”".into());
        }
        if self.doc.nodes.contains_key(id) {
            return Err(format!("The ID {id} is already in use"));
        }
        Ok(())
    }

    fn list(&mut self, id: &str, list: List, index: Option<usize>) -> Result<(), String> {
        match &list {
            List::Layer(parent) if parent == id => {
                return Err(format!("{id} cannot contain itself"));
            }
            List::Layer(parent)
                if !matches!(self.node(parent)?.kind, Kind::Frame | Kind::Group) =>
            {
                return Err(format!(
                    "{parent} is not a frame or group and cannot hold layers"
                ));
            }
            List::Page(page) => {
                self.page_index(page)?;
            }
            _ => {}
        }
        lists::insert(&mut self.doc, &list, index, id).map_err(|length| {
            format!(
                "Index {} is past the end; the last is {length}",
                index.unwrap_or_default()
            )
        })?;
        let parent = match &list {
            List::Layer(parent) => Some(parent.clone()),
            _ => None,
        };
        self.relisted.insert(list);
        self.parents.insert(id.into(), parent);
        self.moved.layers.insert(id.into());
        Ok(())
    }

    fn unlist(&mut self, id: &str) {
        let Some(list) = self.home(id) else {
            return;
        };
        self.parents.remove(id);
        lists::remove(&mut self.doc, &list, id);
        self.relisted.insert(list);
    }

    fn page_index(&self, id: &str) -> Result<usize, String> {
        let mut pages = self.doc.pages.iter();
        pages
            .position(|page| page.id == id)
            .ok_or_else(|| format!("There is no page {id}"))
    }

    fn create_page(&mut self, id: &str, name: &str, index: Option<usize>) -> Result<(), String> {
        if id.trim().is_empty() || id.contains('/') {
            return Err("New pages need a non-empty ID without “/”".into());
        }
        if self.doc.has_page(id) {
            return Err(format!("The page ID {id} is already in use"));
        }
        let page = Page {
            id: id.into(),
            name: name.into(),
        };
        let index = index.unwrap_or(self.doc.pages.len());
        self.doc.pages.insert(index, page);
        self.relisted.insert(List::Document(PAGES.into()));
        self.created.insert(id.into());
        if let Some(scope) = &mut self.scope {
            scope.insert(id.into());
        }
        Ok(())
    }

    fn duplicate_page(&mut self, id: &str, new_id: &str, name: &str) -> Result<(), String> {
        let index = self.page_index(id)?;
        self.create_page(new_id, name, Some(index + 1))?;
        let roots = members(&self.doc, &List::Page(id.into())).unwrap_or_default();
        let sources: Vec<_> = roots.iter().flat_map(|root| self.subtree(root)).collect();
        let mut taken = HashSet::new();
        let copies = sources
            .iter()
            .map(|source| {
                let copy = fresh(&self.doc, &mut taken, new_id, source);
                (source.clone(), copy)
            })
            .collect();
        self.copy(&sources, &copies)?;
        for root in &roots {
            self.list(&copies[root], List::Page(new_id.into()), None)?;
        }
        Ok(())
    }

    fn delete_page(&mut self, id: &str) -> Result<(), String> {
        self.page_index(id)?;
        // A comment follows its layer to another page and should outlive the page it began on.
        let pages: Vec<_> = self
            .doc
            .comments
            .iter()
            .map(|comment| comment.page(&self.doc).to_owned())
            .collect();
        for (comment, page) in self.doc.comments.iter_mut().zip(pages) {
            if comment.page_id == id {
                comment.page_id = page;
            }
        }
        let overrides = Overrides::remember(&self.doc);
        self.doc.remove_page(id)?;
        overrides.restore(&mut self.doc, None);
        let nodes = &self.doc.nodes;
        self.parents.retain(|id, _| nodes.contains_key(id));
        self.unfitted.retain(|id| nodes.contains_key(id));
        self.relisted.insert(List::Document(PAGES.into()));
        self.relisted.insert(List::Page(id.into()));
        Ok(())
    }

    fn create(&mut self, node: &Node, list: List, index: Option<usize>) -> Result<(), String> {
        self.unused(&node.id)?;
        if !node.children.is_empty() {
            return Err("Create a layer without children, then create each child inside it".into());
        }
        let mut node = node.clone();
        node.normalize_colors();
        let id = node.id.clone();
        if node.draws_path() {
            self.unfitted.insert(id.clone());
        }
        self.doc.nodes.insert(id.clone(), node);
        self.list(&id, list, index)
    }

    fn reparent(&mut self, id: &str, list: List, index: Option<usize>) -> Result<(), String> {
        self.node(id)?;
        if let List::Layer(parent) = &list
            && self.ancestors(Some(parent)).contains(&id)
        {
            return Err(format!("{id} cannot move inside itself"));
        }
        let overrides = Overrides::remember(&self.doc);
        self.unlist(id);
        self.list(id, list, index)?;
        overrides.restore(&mut self.doc, None);
        Ok(())
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.node(id)?;
        let overrides = Overrides::remember(&self.doc);
        self.remove(id);
        overrides.restore(&mut self.doc, None);
        Ok(())
    }

    fn remove(&mut self, id: &str) {
        let subtree = self.subtree(id);
        self.unlist(id);
        for id in subtree {
            self.doc.nodes.remove(&id);
            self.parents.remove(&id);
            self.unfitted.remove(&id);
            self.doc.slides.retain(|slide| *slide != id);
        }
    }

    fn fit(&mut self, id: &str) {
        if self.unfitted.remove(id)
            && let Some(node) = self.doc.nodes.get_mut(id)
        {
            refit(node);
        }
    }

    fn update(&mut self, id: &str, mut patch: Patch) -> Result<(), String> {
        let placed = ["x", "y", "width", "height"]
            .iter()
            .any(|field| patch.contains_key(*field));
        if placed
            || ["rotation", "flip_x", "flip_y"]
                .iter()
                .any(|field| patch.contains_key(*field))
        {
            self.fit(id);
        }
        self.release_bindings(id, &mut patch)?;
        let mut node = if self.is_path(id) {
            self.effective(id)?
        } else {
            self.source(id)?
        };
        let framed = node.view_box.is_some() || patch.contains_key("view_box");
        if let Some(path) = instances::scaled_path(&node, &patch)? {
            patch.insert("path".into(), path);
        } else if patch.contains_key("path") && !placed && !framed {
            let mut fitted = node.patched(&patch)?;
            if fitted.draws_path() {
                ink_paths::refit(&mut fitted);
                patch.extend(box_patch(&fitted));
                patch.insert("path".into(), json!(fitted.path));
            }
        }
        node.shift_states(distance(&node, &patch));
        let patched = node.patched(&patch)?;
        let (root, target) = split(id);
        let refilled = patch
            .get("design")
            .is_some_and(|design| design.get("replacements").is_some());
        let overrides = refilled.then(|| self.around(root)).flatten();
        let stored = self.node_mut(root)?;
        if patch.contains_key("script") && (target.is_some() || stored.kind == Kind::Instance) {
            return Err("A script cannot be changed on an instance. Edit its component".into());
        }
        if target.is_none() && stored.kind != Kind::Instance {
            *stored = patched;
        } else {
            self.store(id, &patch)?;
        }
        if let Some(overrides) = overrides {
            overrides.restore(&mut self.doc, None);
        }
        Ok(())
    }

    /// Lets go of the variables and styles whose values a patch replaces.
    fn release_bindings(&self, id: &str, patch: &mut Patch) -> Result<(), String> {
        let design = self.doc.nodes.get(id).map(|node| &node.design);
        let follows = design.is_some_and(|d| !d.bindings.is_empty() || !d.styles.is_empty());
        if follows && patch.keys().any(|key| key != "design") {
            let above = &self.ancestors(Some(id))[1..];
            // Finding the values of one layer takes only that layer.
            if let Some(document) = alone(&self.doc, &[id.to_owned()], above) {
                return document.release_bindings(id, patch);
            }
        }
        self.doc.release_bindings(id, patch)
    }

    /// Stores what a patch says about an instance or a layer in one. States that the patch says
    /// nothing about move along with the layer.
    fn store(&mut self, id: &str, patch: &Patch) -> Result<(), String> {
        let (root, target) = split(id);
        let Some(target) = target else {
            let stored = self.node_mut(root)?;
            let by = distance(stored, patch);
            stored.shift_states(by);
            return instances::set_root(stored, patch.clone());
        };
        let placed = patch.contains_key("x") || patch.contains_key("y");
        let before = placed.then(|| self.moving(id)).flatten();
        let stored = self.node_mut(root)?;
        merge_patch(stored.overrides.entry(target.into()).or_default(), patch);
        let Some((before, after)) = before.and_then(|before| Some((before, self.moving(id)?)))
        else {
            return Ok(());
        };
        let mut moved = before.clone();
        moved.move_to(Point {
            x: after.x,
            y: after.y,
        });
        let said = patch
            .get("design")
            .and_then(|design| design.get("prototype"));
        let mut states = moved.design.prototype;
        states.retain(|name, changes| {
            let old = before.design.prototype.get(name);
            // The states of a component follow each instance of it by themselves.
            let stayed = after.design.prototype.get(name) == old;
            stayed && old != Some(&*changes) && said.is_none_or(|said| said.get(name).is_none())
        });
        if !states.is_empty() {
            let design = json!({ "prototype": states });
            let patch = Patch::from_iter([("design".to_owned(), design)]);
            let stored = self.node_mut(root)?;
            merge_patch(stored.overrides.entry(target.into()).or_default(), &patch);
        }
        Ok(())
    }

    /// A layer in an instance as drawn, if one of its states puts it in another place.
    fn moving(&self, id: &str) -> Option<Node> {
        if !self.doc.nodes.values().any(Node::moves_in_states) {
            return None;
        }
        // Halfway through a batch the instance may not resolve yet.
        let mut staged = self.doc.staged(split(id).0, &Looks::new()).ok()?;
        staged.nodes.remove(id).filter(Node::moves_in_states)
    }

    fn edit_path(&mut self, id: &str, edit: &PathEdit) -> Result<(), String> {
        let real = self
            .doc
            .nodes
            .get(id)
            .is_some_and(|node| node.kind != Kind::Instance);
        if !real && !self.virtual_paths.contains_key(id) {
            let node = self.effective(id)?;
            self.virtual_paths.insert(id.into(), node);
        }
        let node = if real {
            self.doc.nodes.get_mut(id)
        } else {
            self.virtual_paths.get_mut(id)
        }
        .ok_or_else(|| format!("There is no layer {id}"))?;
        if !node.draws_path() {
            return Err(format!("{id} is not a path"));
        }
        ink_paths::edit(&mut node.path, edit)?;
        if real {
            self.unfitted.insert(id.into());
        }
        Ok(())
    }

    fn flush_virtual_paths(&mut self) -> Result<(), String> {
        for (id, mut node) in std::mem::take(&mut self.virtual_paths) {
            ink_paths::refit(&mut node);
            let mut patch = box_patch(&node);
            patch.insert("path".into(), json!(node.path));
            let before = json!(self.effective(&id)?);
            patch.retain(|field, value| before.get(field) != Some(value));
            self.store(&id, &patch)?;
        }
        Ok(())
    }

    fn duplicate(&mut self, id: &str, new_id: &str, offset: Point) -> Result<(), String> {
        self.node(id)?;
        self.unused(new_id)?;
        let sources = self.subtree(id);
        let mut copies = BTreeMap::from([(id.to_owned(), new_id.to_owned())]);
        let mut taken = HashSet::from([new_id.to_owned()]);
        for source in &sources[1..] {
            copies.insert(source.clone(), fresh(&self.doc, &mut taken, new_id, source));
        }
        let list = self.home(id).ok_or("The parent is missing")?;
        let index = members(&self.doc, &list)
            .and_then(|siblings| siblings.iter().position(|sibling| sibling == id))
            .map(|index| index + 1);
        self.copy(&sources, &copies)?;
        let copy = self.node_mut(new_id)?;
        // Two starting points with one name would be hard to tell apart.
        copy.design.prototype.remove("start");
        copy.forget_tests();
        copy.move_to(Point {
            x: copy.x + offset.x,
            y: copy.y + offset.y,
        });
        self.list(new_id, list, index)
    }

    /// Copies layers under new IDs. The caller lists the topmost ones.
    fn copy(
        &mut self,
        sources: &[String],
        copies: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        for source in sources {
            let mut node = self.node(source)?.clone();
            instances::relink(&self.doc, &mut node, copies);
            node.id.clone_from(&copies[source]);
            for child in &mut node.children {
                child.clone_from(&copies[child.as_str()]);
                self.parents.insert(child.clone(), Some(node.id.clone()));
            }
            if self.unfitted.contains(source) {
                self.unfitted.insert(node.id.clone());
            }
            let links = node.links();
            if !links.is_empty() || node.own_tests().is_some() {
                let made = self.duplicated.len();
                self.linked.insert(node.id.clone(), (made, links));
            }
            self.doc.nodes.insert(node.id.clone(), node);
        }
        self.duplicated.push(copies.clone());
        Ok(())
    }

    fn boolean(
        &mut self,
        ids: &[String],
        operation: BooleanOp,
        new_id: &str,
    ) -> Result<(), String> {
        let list = self.operands(ids)?;
        if !ids.iter().any(|id| id == new_id) {
            self.unused(new_id)?;
        }
        let mut shapes = Vec::with_capacity(ids.len());
        for id in ids {
            self.fit(id);
            let node = self.node(id)?;
            if node.component {
                return Err(format!("{id} is a component and cannot be combined"));
            }
            shapes.push(node.clone());
        }
        let mut node = ink_paths::boolean(&shapes, operation)?;
        // It has the states of the first shape.
        node.shift_states(Point {
            x: node.x - shapes[0].x,
            y: node.y - shapes[0].y,
        });
        node.id = new_id.into();
        let siblings = members(&self.doc, &list).ok_or("The parent is missing")?;
        let top = siblings
            .iter()
            .rposition(|id| ids.contains(id))
            .ok_or("The shapes are missing")?;
        let index = top + 1 - ids.len();
        let overrides = Overrides::remember(&self.doc);
        for id in ids {
            self.remove(id);
        }
        self.doc.nodes.insert(new_id.into(), node);
        self.list(new_id, list, Some(index))?;
        overrides.restore(&mut self.doc, None);
        Ok(())
    }

    /// What instances say about the content of a layer that is part of a component. Nothing outside
    /// an ordinary layer can name what is in it.
    fn around(&self, id: &str) -> Option<Overrides> {
        self.ancestors(Some(id))
            .into_iter()
            .any(|id| self.doc.nodes.get(id).is_some_and(|node| node.component))
            .then(|| Overrides::remember(&self.doc))
    }

    fn reset(&mut self, id: &str, target: Option<&str>) -> Result<(), String> {
        let node = self.node(id)?;
        let master = node
            .master
            .clone()
            .ok_or_else(|| format!("{id} is not an instance"))?;
        let holds = !node.design.replacements.is_empty();
        let overrides = holds.then(|| self.around(id)).flatten();
        let source = self.node(&master)?;
        let (width, height) = size(source);
        let node = self.node_mut(id)?;
        match target.filter(|target| *target != master) {
            Some(target) => {
                node.overrides.retain(|key, _| !within(key, target));
                let contents = &mut node.design.replacements;
                contents.retain(|key, _| !within(key, target));
            }
            None => {
                if target.is_some() {
                    node.overrides.remove(&master);
                } else {
                    node.overrides.clear();
                    node.design.replacements.clear();
                }
                (node.width, node.width_mode) = width;
                (node.height, node.height_mode) = height;
            }
        }
        if let Some(overrides) = overrides {
            overrides.restore(&mut self.doc, None);
        }
        Ok(())
    }

    fn detach(&mut self, id: &str) -> Result<(), String> {
        let instance = self.node(id)?.clone();
        if instance.kind != Kind::Instance {
            return Err(format!("{id} is not an instance"));
        }
        let overrides = Overrides::remember(&self.doc);
        let mut taken = HashSet::new();
        let (nodes, copies) = instances::detach(&self.doc, &instance, |source| {
            fresh(&self.doc, &mut taken, id, source)
        })?;
        for mut node in nodes {
            for child in &node.children {
                self.parents.insert(child.clone(), Some(node.id.clone()));
            }
            node.retarget(&|target| copies.get(target).cloned());
            if node.id == id {
                // Tests of the component start on the component.
                node.forget_tests();
                if let Some(own) = instance.own_tests() {
                    node.design.prototype.insert("tests".into(), own.clone());
                }
            }
            self.doc.nodes.insert(node.id.clone(), node);
        }
        for node in self.doc.nodes.values_mut() {
            node.retarget_tests(&|path| instances::detached_path(path, id, &copies));
        }
        overrides.restore(&mut self.doc, Some((id, &copies)));
        Ok(())
    }
}

/// The layers a command changes or puts something in. Components it uses can be on any page.
fn named(command: &Command) -> Vec<&str> {
    match command {
        Command::Create { parent, .. } | Command::Instantiate { parent, .. } => {
            parent.iter().map(String::as_str).collect()
        }
        Command::Reparent { id, parent, .. } => {
            let parent = parent.iter().map(String::as_str);
            std::iter::once(id.as_str()).chain(parent).collect()
        }
        Command::Boolean { ids, .. } | Command::BooleanGroup { ids, .. } => {
            ids.iter().map(String::as_str).collect()
        }
        Command::Update { id, .. }
        | Command::Reorder { id, .. }
        | Command::Delete { id }
        | Command::Duplicate { id, .. }
        | Command::EditPath { id, .. }
        | Command::Flatten { id }
        | Command::MakeComponent { id }
        | Command::UnmakeComponent { id }
        | Command::SwapComponent { id, .. }
        | Command::Override { id, .. }
        | Command::Reset { id, .. }
        | Command::Detach { id } => vec![id],
        Command::CreatePage { .. }
        | Command::DuplicatePage { .. }
        | Command::RenamePage { .. }
        | Command::ReorderPage { .. }
        | Command::DeletePage { .. }
        | Command::SetDocument { .. }
        | Command::DocumentScope
        | Command::PutAsset { .. } => Vec::new(),
    }
}

fn page(id: &str) -> Input {
    Input::Slot(DOCUMENT.into(), Slot::page(id))
}

fn component(master: &str, inputs: &mut Vec<Input>) {
    inputs.push(Input::Slot(master.into(), Slot::Node));
    inputs.push(Input::Slot(master.into(), Slot::field("component")));
}

fn split(id: &str) -> (&str, Option<&str>) {
    id.split_once('/')
        .map_or((id, None), |(root, target)| (root, Some(target)))
}

fn split_reset<'a>(id: &'a str, target: &'a Option<String>) -> (&'a str, Option<&'a str>) {
    let (root, inner) = split(id);
    (root, inner.or(target.as_deref()))
}

pub fn within(key: &str, target: &str) -> bool {
    key.strip_prefix(target)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Resizes an instance, and those it holds, that had the size of a resized component.
fn follow_size(node: &mut Node, resized: &HashMap<String, (Size, Size)>) -> bool {
    let mut changed = false;
    if let Some((old, new)) = node.master.as_ref().and_then(|master| resized.get(master)) {
        let current = size(node);
        if current.0 == old.0 {
            (node.width, node.width_mode) = new.0;
        }
        if current.1 == old.1 {
            (node.height, node.height_mode) = new.1;
        }
        changed = current != size(node);
    }
    for content in node.design.replacements.values_mut() {
        for inner in content.nodes.values_mut() {
            changed |= follow_size(inner, resized);
        }
    }
    changed
}

type Size = ((f32, ink_model::Sizing), (f32, ink_model::Sizing));

fn size(node: &Node) -> Size {
    (
        (node.width, node.width_mode),
        (node.height, node.height_mode),
    )
}

/// How far a patch moves a layer.
fn distance(node: &Node, patch: &Patch) -> Point {
    let by = |key: &str, from: f32| {
        let to = patch.get(key).and_then(Value::as_f64);
        to.map_or(0., |to| to as f32 - from)
    };
    Point {
        x: by("x", node.x),
        y: by("y", node.y),
    }
}

/// Fits the box of a path to its curves, and keeps its states as far from it as they were.
fn refit(node: &mut Node) {
    let (x, y) = (node.x, node.y);
    ink_paths::refit(node);
    node.shift_states(Point {
        x: node.x - x,
        y: node.y - y,
    });
}

fn box_patch(node: &Node) -> Patch {
    [
        ("x", node.x),
        ("y", node.y),
        ("width", node.width),
        ("height", node.height),
    ]
    .into_iter()
    .map(|(field, value)| (field.to_owned(), json!(value)))
    .collect()
}

/// A readable, repeatable ID for a copied layer.
fn fresh(doc: &Document, taken: &mut HashSet<String>, prefix: &str, source: &str) -> String {
    const LIMIT: usize = 200;
    let mut base = format!("{prefix}.{source}");
    while base.len() > LIMIT {
        base.pop();
    }
    let mut id = base.clone();
    let mut count = 2;
    while doc.nodes.contains_key(&id) || !taken.insert(id.clone()) {
        id = format!("{base}.{count}");
        count += 1;
    }
    id
}

/// Compare both trees so reparenting cannot bring in a sibling or take a child out.
pub(super) fn within_frame(before: &Document, after: &Document, root: &str) -> bool {
    fn outside<'a>(doc: &'a Document, root: &str) -> Option<Vec<&'a ink_model::Node>> {
        let mut stack = vec![doc.nodes.get(root)?];
        let mut inside = HashSet::new();
        while let Some(node) = stack.pop() {
            if node.component || !inside.insert(node.id.as_str()) {
                return None;
            }
            stack.extend(node.children.iter().filter_map(|id| doc.nodes.get(id)));
        }
        Some(
            doc.nodes
                .values()
                .filter(|n| !inside.contains(n.id.as_str()))
                .collect(),
        )
    }

    before.roots.iter().any(|id| id == root)
        && before.roots == after.roots
        && before.name == after.name
        && before.pages == after.pages
        && before.slides == after.slides
        && before.design == after.design
        && before.fonts == after.fonts
        && before.assets == after.assets
        && before.comments == after.comments
        && after
            .nodes
            .get(root)
            .is_some_and(|n| n.kind == ink_model::Kind::Frame)
        && outside(before, root).is_some_and(|old| outside(after, root).as_ref() == Some(&old))
}
