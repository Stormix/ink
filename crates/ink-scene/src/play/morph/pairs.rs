//! Finds which layers of two views belong together.

use super::{super::view::PLAYER, Pair, PairedBy};
use crate::{Item, play::View};
use ink_model::{Document, Fill, Kind, Node};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The layers of one view, by their place in its scene.
pub(super) struct Side<'a> {
    pub items: &'a [Item],
    /// The layer of the other view that each one belongs to.
    pub mates: Vec<Option<usize>>,
    /// Layers around, in or under a mask, which only make sense together and fade as one.
    masked: Vec<bool>,
}

impl<'a> Side<'a> {
    pub fn new(view: &'a View) -> Self {
        let items = view.scene().items.as_slice();
        let mut masked = vec![false; items.len()];
        for (index, item) in items.iter().enumerate() {
            masked[index] = item.parent_index.is_some_and(|parent| masked[parent])
                || crate::masks::any(items, &item.children);
        }
        Self {
            items,
            mates: vec![None; items.len()],
            masked,
        }
    }

    fn has_player(&self) -> bool {
        self.items
            .first()
            .is_some_and(|item| item.node.id == PLAYER)
    }

    /// Whether it is a layer of the design, and not something the player adds.
    pub fn is_layer(&self, index: usize) -> bool {
        let item = &self.items[index];
        let is_top = item.parent_index.is_none_or(|parent| parent == 0);
        !(self.has_player() && is_top && item.node.id.starts_with(PLAYER))
    }

    /// The screen and everything on top of it, from the bottom up.
    pub fn tops(&self) -> Vec<usize> {
        if self.has_player() {
            self.inside(0)
        } else {
            (0..self.items.len().min(1)).collect()
        }
    }

    /// Visible layers directly in one, from the back.
    pub fn inside(&self, index: usize) -> Vec<usize> {
        let children = self.items[index].children.iter().copied();
        children
            .filter(|child| self.items[*child].visible)
            .collect()
    }

    /// A layer and those around it, from the inside out.
    pub fn around(&self, index: usize) -> impl Iterator<Item = usize> + use<'a> {
        let items = self.items;
        std::iter::successors(Some(index), |index| items[*index].parent_index)
    }

    pub fn is_in(&self, inner: usize, outer: usize) -> bool {
        self.around(inner).any(|layer| layer == outer)
    }

    /// Everything in a layer, at any depth.
    pub fn within(&self, index: usize) -> impl Iterator<Item = usize> + use<'a> {
        let inside = self.items[index + 1..].iter();
        let inside = inside.take_while(move |item| item.parent_index.is_some_and(|p| p >= index));
        index + 1..index + 1 + inside.count()
    }

    fn visible(&self) -> impl Iterator<Item = usize> + '_ {
        let all = 0..self.items.len();
        all.filter(|index| {
            let item = &self.items[*index];
            item.visible && !item.absorbed && self.is_layer(*index)
        })
    }

    fn is_unpaired(&self, index: usize) -> bool {
        self.masked[index] || self.items[index].node.design.is_unpaired()
    }

    /// Layers that have no mate and are in none that has none.
    pub fn alone(&self) -> Vec<String> {
        let mut covered = vec![false; self.items.len()];
        let mut alone = vec![];
        for index in self.visible() {
            let parent = self.items[index].parent_index;
            let is_covered = parent.is_some_and(|parent| covered[parent]);
            covered[index] = is_covered || self.mates[index].is_none();
            if covered[index] && !is_covered {
                alone.push(self.items[index].node.id.clone());
            }
        }
        alone
    }
}

struct Finder<'a, 'b> {
    from: &'b mut Side<'a>,
    to: &'b mut Side<'a>,
    pairs: Vec<Pair>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Content<'a> {
    Text(&'a str),
    Image(&'a str),
    Shape(bool, u32, u32, &'a str),
}

fn content(node: &Node) -> Option<Content<'_>> {
    if node.design.pair().is_some() || !node.children.is_empty() {
        return None;
    }
    if node.kind == Kind::Text {
        return (!node.text.trim().is_empty()).then_some(Content::Text(&node.text));
    }
    match &node.fill {
        Some(Fill::Image { asset, .. }) => Some(Content::Image(asset)),
        Some(Fill::Solid { color }) if matches!(node.kind, Kind::Rectangle | Kind::Ellipse) => {
            let name = node
                .name
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .trim_end();
            if !matches!(name, "" | "Rectangle" | "Ellipse" | "Box" | "Circle") {
                return None;
            }
            Some(Content::Shape(
                node.kind == Kind::Ellipse,
                node.width.to_bits(),
                node.height.to_bits(),
                color,
            ))
        }
        _ => None,
    }
}

impl Finder<'_, '_> {
    fn join(&mut self, from: usize, to: usize, by: PairedBy) -> bool {
        if self.from.mates[from].is_some() || self.to.mates[to].is_some() {
            return false;
        }
        if self.from.is_unpaired(from) || self.to.is_unpaired(to) {
            return false;
        }
        self.from.mates[from] = Some(to);
        self.to.mates[to] = Some(from);
        if self.from.is_layer(from) && self.to.is_layer(to) {
            self.pairs.push(Pair {
                from: self.from.items[from].node.id.clone(),
                to: self.to.items[to].node.id.clone(),
                by,
            });
        }
        true
    }

    /// Pairs layers with the same word, and first those that are the same layer.
    fn words(&mut self, same: &[(usize, usize)]) {
        let words = |side: &Side| -> BTreeMap<String, Vec<usize>> {
            let mut words: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for index in side.visible() {
                if let Some(word) = side.items[index].node.design.pair() {
                    words.entry(word).or_default().push(index);
                }
            }
            words
        };
        let mut others = words(self.to);
        for (word, mut from) in words(self.from) {
            let Some(mut to) = others.remove(&word) else {
                continue;
            };
            for (first, last) in same {
                if from.contains(first) && to.contains(last) {
                    self.join(*first, *last, PairedBy::Choice);
                }
            }
            from.retain(|index| self.from.mates[*index].is_none());
            to.retain(|index| self.to.mates[*index].is_none());
            for (from, to) in from.into_iter().zip(to) {
                self.join(from, to, PairedBy::Choice);
            }
        }
    }

    /// Pairs the instances that are the only ones of something in both views.
    fn only(&mut self, from: BTreeMap<String, Vec<usize>>, to: BTreeMap<String, Vec<usize>>) {
        for (key, from) in from {
            if let ([from], Some([to])) = (from.as_slice(), to.get(&key).map(Vec::as_slice)) {
                self.join(*from, *to, PairedBy::Component);
            }
        }
    }

    /// Pairs layers by name from the top, those in a pair only with each other.
    fn names(&mut self) {
        let mut queue = VecDeque::from([(self.from.tops(), self.to.tops())]);
        let mates = self.from.mates.iter().enumerate();
        let pairs = mates.filter_map(|(from, to)| Some((from, (*to)?)));
        queue.extend(pairs.map(|(from, to)| (self.from.inside(from), self.to.inside(to))));
        while let Some((mut from, to)) = queue.pop_front() {
            from.retain(|index| {
                self.from.mates[*index].is_none() && !self.from.is_unpaired(*index)
            });
            for last in to {
                if self.to.mates[last].is_some() || self.to.is_unpaired(last) {
                    continue;
                }
                let node = &self.to.items[last].node;
                let twin = from.iter().position(|first| {
                    let first = &self.from.items[*first].node;
                    first.name == node.name && first.kind == node.kind
                });
                let Some(twin) = twin else {
                    continue;
                };
                let first = from.remove(twin);
                self.join(first, last, PairedBy::Name);
                queue.push_back((self.from.inside(first), self.to.inside(last)));
            }
        }
    }

    fn content(&mut self) {
        let items = self.from.items;
        let mut sources = BTreeMap::<_, Vec<usize>>::new();
        for index in self.from.visible() {
            if self.from.mates[index].is_none()
                && !self.from.is_unpaired(index)
                && let Some(key) = content(&items[index].node)
            {
                sources.entry(key).or_default().push(index);
            }
        }
        let targets = self.to.visible().collect::<Vec<_>>();
        for index in targets.into_iter().rev() {
            if self.to.mates[index].is_none()
                && !self.to.is_unpaired(index)
                && let Some(key) = content(&self.to.items[index].node)
                && let Some(from) = sources.get_mut(&key).and_then(Vec::pop)
            {
                self.join(from, index, PairedBy::Content);
            }
        }
    }
}

/// Fills in the mates of both sides.
pub(super) fn find<'a>(
    document: &Document,
    [first, last]: [&'a View; 2],
    [from, to]: [&mut Side<'a>; 2],
) -> Vec<Pair> {
    let mut finder = Finder {
        from,
        to,
        pairs: vec![],
    };
    let screens = [&first.shot().screen, &last.shot().screen];
    let is_same_screen = screens[0] == screens[1];
    let roots = [
        first.scene().index.get(screens[0]),
        last.scene().index.get(screens[1]),
    ];
    if let [Some(from), Some(to)] = roots {
        let by = if is_same_screen {
            PairedBy::Same
        } else {
            PairedBy::Name
        };
        finder.join(*from, *to, by);
    }
    let shades = |side: &Side| -> Vec<usize> {
        let tops = side.tops().into_iter();
        tops.filter(|index| !side.is_layer(*index)).collect()
    };
    for (from, to) in shades(finder.from).into_iter().zip(shades(finder.to)) {
        finder.join(from, to, PairedBy::Same);
    }

    let sheets = |view: &'a View| view.frames().skip(1).collect::<BTreeSet<_>>();
    let sheets = [sheets(first), sheets(last)];
    let is_shared = |id: &str| {
        let surface = first.surface(id);
        surface == last.surface(id) && sheets.iter().all(|sheets| sheets.contains(surface))
    };
    let same: Vec<(usize, usize)> = finder
        .from
        .visible()
        .filter_map(|from| {
            let id = finder.from.items[from].node.id.as_str();
            let to = *last.scene().index.get(id)?;
            let shows = finder.to.items[to].visible && finder.to.is_layer(to);
            (shows && (is_same_screen || is_shared(id))).then_some((from, to))
        })
        .collect();
    finder.words(&same);
    for (from, to) in same {
        finder.join(from, to, PairedBy::Same);
    }

    let instances = |view: &View, side: &Side| -> BTreeMap<String, Vec<usize>> {
        let mut found: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for index in side.visible().filter(|index| !side.is_unpaired(*index)) {
            let look = view.look(document, &side.items[index].node.id);
            if let Some(component) = look.as_ref().and_then(|look| look.shown()) {
                found.entry(component.clone()).or_default().push(index);
            }
        }
        found
    };
    let instances = [instances(first, finder.from), instances(last, finder.to)];
    let sets = instances.each_ref().map(|instances| {
        let mut found: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (component, layers) in instances {
            let mut bases = document.built_on(component);
            if let Some((set, _)) = bases.find_map(|id| document.family_of(id)) {
                found.entry(set.to_owned()).or_default().extend(layers);
            }
        }
        found
    });
    for [from, to] in [instances, sets] {
        finder.only(from, to);
    }
    finder.names();
    if !is_same_screen {
        finder.content();
    }
    finder.pairs
}
