//! What the pointer reaches on a screen.

use super::{
    view::{Ground, seen},
    *,
};
use crate::hit;
use ink_model::{DRAG, Moment, Node, State};

/// Places tried along each side of a layer when looking for one that can be clicked.
const PLACES: u8 = 7;

/// What the pointer reaches.
#[derive(Clone, Copy, Debug)]
enum Target<'a> {
    Layer {
        id: &'a str,
        /// The layer the pointer hits, which can be inside the one that reacts.
        hit: &'a str,
    },
    /// Text with a web address.
    Address(&'a str),
    /// A layer that does nothing, in front of anything else here.
    Blocked(&'a str),
    Nothing,
}

/// Whether a layer has one of these triggers.
pub(super) fn has(item: &Item, triggers: &[&str]) -> bool {
    let design = &item.node.design;
    let mut triggers = triggers.iter();
    // A click also starts typing.
    triggers.any(|name| {
        design.interactions.contains_key(*name)
            || *name == CLICK && design.input().is_some()
            || states_on(&item.node, name).next().is_some()
            || reactions::reacts(&item.node, name)
    })
}

/// The states that a layer has while a trigger lasts.
pub(super) fn states_on(node: &Node, trigger: &str) -> impl Iterator<Item = (String, State)> {
    let moment = match trigger {
        HOVER => Some(Moment::Hover),
        PRESS => Some(Moment::Press),
        _ => None,
    };
    let moment = moment.filter(|_| node.design.prototype.contains_key("states"));
    let states = moment.map(|_| node.design.states()).unwrap_or_default();
    let states = states.into_iter();
    states.filter(move |(_, state)| state.on == moment)
}

/// Whether a click on a screen as it is drawn leads somewhere.
pub fn is_linked(scene: &Scene, screen: &str) -> bool {
    Slide::new(scene, screen).is_ok_and(|slide| {
        let mut items = slide.scene().items.iter();
        items.any(|item| item.visible && (has_address(item) || has(item, &[CLICK])))
    })
}

fn has_address(item: &Item) -> bool {
    item.node.kind == Kind::Text && item.node.typography.link.is_some()
}

impl View {
    /// The layer a click at a point runs.
    pub(super) fn clicked(&self, point: Point) -> Option<String> {
        self.met(point, &[CLICK])
    }

    /// The layer whose trigger the pointer meets first.
    pub fn met(&self, point: Point, triggers: &[&str]) -> Option<String> {
        let Ground::On(frame) = self.ground(point) else {
            return None;
        };
        match self.target(frame, point, triggers, &|_| false) {
            Target::Layer { id, .. } | Target::Address(id) => Some(id.into()),
            Target::Blocked(_) | Target::Nothing => None,
        }
    }

    /// The layers with one of these triggers that the pointer is on, from the outside in.
    pub(super) fn reached(&self, point: Point, triggers: &[&str]) -> Vec<String> {
        let Ground::On(frame) = self.ground(point) else {
            return vec![];
        };
        let Target::Layer { id, .. } = self.target(frame, point, triggers, &|_| false) else {
            return vec![];
        };
        let around = self.scene().get(id).into_iter();
        let around = around.flat_map(|item| self.around(item));
        let mut found: Vec<_> = around
            .filter(|item| has(item, triggers))
            .map(|item| item.node.id.clone())
            .collect();
        found.reverse();
        found
    }

    /// Whether clicking or pressing a point does something.
    pub fn reacts(&self, point: Point) -> bool {
        self.clicked(point).is_some()
            || !self.reached(point, &[PRESS]).is_empty()
            || self.drags(point)
    }

    /// Whether a point is on a layer that can be dragged.
    pub fn drags(&self, point: Point) -> bool {
        self.met(point, &[DRAG]).is_some()
    }

    /// Whether something on the screen or on top of it is under a point.
    pub(super) fn is_on(&self, frame: &str, point: Point) -> bool {
        let mut under = self.under(frame, point);
        under.any(|item| {
            self.stops(item, point)
                || !item.node.design.interactions.is_empty()
                || has(item, &[HOVER, PRESS, DRAG])
                || reactions::reacts(&item.node, CLICK)
                || has_address(item)
                || item.node.design.scroll().is_some()
        })
    }

    /// The foremost layer that shows and has a trigger, wherever the pointer is. What is on top
    /// keeps it from the rest, unless it lets clicks through as well.
    pub(super) fn front(&self, trigger: &str) -> Option<String> {
        let open = self.live();
        let mut items = self.scene().items.iter().rev();
        let found = items.find(|item| {
            item.visible
                && has(item, &[trigger])
                && open.iter().any(|frame| self.holds(frame, &item.node.id))
        });
        found.map(|item| item.node.id.clone())
    }

    /// The screen and the frames on top that nothing keeps from being used, from the top down.
    pub(super) fn live(&self) -> Vec<&str> {
        let mut open = vec![];
        for sheet in self.shot.sheets.iter().rev() {
            let frame = sheet.overlay.to.as_str();
            if sheet.held || !self.has(frame) {
                continue;
            }
            open.push(frame);
            if sheet.overlay.is_dismissed_outside() || sheet.overlay.dim {
                return open;
            }
        }
        open.push(&self.shot.screen);
        open
    }

    /// Whether the screen does something on a key.
    pub fn uses_key(&self, key: &str) -> bool {
        self.front(&format!("{KEY}{key}")).is_some()
    }

    /// Whether anything on the screen reacts to someone or to time.
    pub fn is_alive(&self) -> bool {
        let mut items = self.scene().items.iter().filter(|item| item.visible);
        items.any(|item| {
            let design = &item.node.design;
            has_address(item) || !design.interactions.is_empty() || design.is_live()
        })
    }

    /// Goes from front to back. The first layer that has one of the triggers wins, whether it has
    /// it itself or a layer around it does. Text and layers that paint nothing let the pointer
    /// through. A layer that `wanted` picks stops it even without a trigger.
    fn target<'a>(
        &'a self,
        frame: &str,
        point: Point,
        triggers: &[&str],
        wanted: &dyn Fn(&'a Item) -> bool,
    ) -> Target<'a> {
        let slide = &self.slide;
        if !(0. ..slide.width).contains(&point.x) || !(0. ..slide.height).contains(&point.y) {
            return Target::Nothing;
        }
        // What a layer that lets the click through would do, unless something in it does more.
        let mut waiting: Option<Target<'a>> = None;
        for item in self.under(frame, point) {
            let own = has(item, triggers);
            if !own && triggers.contains(&CLICK) && has_address(item) {
                return Target::Address(&item.node.id);
            }
            let reacts = self.around(item).find(|layer| has(layer, triggers));
            let reacts = reacts.map(|layer| Target::Layer {
                id: &layer.node.id,
                hit: &item.node.id,
            });
            let stops = own || wanted(item) || self.stops(item, point);
            if let Some(Target::Layer { id: outer, .. }) = waiting {
                if let Some(inner @ Target::Layer { id, .. }) = reacts
                    && id != outer
                    && self.holds(outer, id)
                {
                    return inner;
                }
                if stops {
                    break;
                }
            } else if let Some(target) = reacts {
                if stops {
                    return target;
                }
                waiting = Some(target);
            } else if stops {
                return Target::Blocked(&item.node.id);
            }
        }
        waiting.unwrap_or(Target::Nothing)
    }

    /// Whether a layer that does nothing hides what is behind it at a point.
    pub(super) fn stops(&self, item: &Item, point: Point) -> bool {
        item.node.kind != Kind::Text
            && item.node.paints()
            && hit::covers(item, point)
            && self.around(item).all(|layer| layer.node.opacity > 0.)
    }

    /// A layer and every layer it is in.
    pub(super) fn around<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = &'a Item> {
        std::iter::successors(Some(item), |item| {
            item.parent_index.map(|parent| &self.scene().items[parent])
        })
    }

    pub(super) fn holds(&self, outer: &str, inner: &str) -> bool {
        let inner = self.scene().get(inner);
        inner.is_some_and(|inner| self.around(inner).any(|layer| layer.node.id == outer))
    }

    /// Where layers on top that react to a click or a press can be clicked.
    pub fn hotspots(&self) -> impl Iterator<Item = Rect> {
        let frame = self.frames().next_back().unwrap_or_default();
        let reacts = move |item: &&Item| {
            item.visible
                && (has_address(item) || has(item, &[CLICK, PRESS, DRAG]))
                && self.holds(frame, &item.node.id)
        };
        let items = self.scene().items.iter().filter(reacts);
        items.filter_map(|item| seen(self, item))
    }

    /// A place where the pointer reaches a layer or something inside it, or what is in the way. A
    /// layer that has one of the triggers itself is only reached where that one runs.
    pub fn place_on(&self, id: &str, triggers: &[&str]) -> Result<Point, Problem> {
        let scene = self.scene();
        let item = scene.get(id).ok_or(Problem::Elsewhere)?;
        if !item.visible {
            return Err(Problem::Hidden);
        }
        let linked = has(item, triggers);
        let frame = self.surface(id);
        let scrolls = self.around(item).skip(1).find(|around| {
            let mut ports = self.ports.iter();
            ports.any(|port| port.id == around.node.id && port.range != [0.; 2])
        });
        let mut problem = scrolls.map_or(Problem::OutOfView, |around| Problem::NeedsScroll {
            frame: around.node.id.clone(),
        });
        // The middle first, then outwards, so an ordinary button is clicked where people do.
        let half = f32::from(PLACES / 2);
        let mut places: Vec<[f32; 2]> = (0..PLACES)
            .flat_map(|x| (0..PLACES).map(move |y| [x, y]))
            .map(|place| place.map(|at| f32::from(at) - half))
            .collect();
        places.sort_by(|a, b| {
            let far = |place: &[f32; 2]| place[0].hypot(place[1]);
            far(a).total_cmp(&far(b))
        });
        for [x, y] in places {
            // Keep off the very edge, where rounding decides.
            let along = |at: f32| 0.5 + at / half * 0.48;
            let point = item.to_world(Point {
                x: item.local.width * along(x),
                y: item.local.height * along(y),
            });
            if !matches!(self.ground(point), Ground::On(on) if on == frame) {
                if let Some(top) = self.frames().next_back().filter(|top| *top != frame)
                    && scene.reaches(item, point)
                {
                    problem = Problem::Covered {
                        by: top.into(),
                        name: self
                            .node(top)
                            .map(|node| node.name.clone())
                            .unwrap_or_default(),
                    };
                }
                continue;
            }
            let inside = |hit: &Item| !linked && self.holds(id, &hit.node.id);
            let (runs, hit) = match self.target(frame, point, triggers, &inside) {
                Target::Layer { id, hit } => (id, hit),
                Target::Address(id) => (id, id),
                Target::Blocked(hit) => (hit, hit),
                Target::Nothing => continue,
            };
            let reached = if linked {
                runs == id
            } else {
                // A label in a button is clicked when the button is.
                self.holds(id, hit) || (self.holds(runs, id) && self.shows_at(frame, id, point))
            };
            if reached {
                return Ok(point);
            }
            if !matches!(problem, Problem::Covered { .. }) && scene.reaches(item, point) {
                let name = scene.get(hit).map(|item| item.node.name.clone());
                problem = Problem::Covered {
                    by: hit.into(),
                    name: name.unwrap_or_default(),
                };
            }
        }
        Err(problem)
    }

    /// Whether nothing solid outside a layer is in front of it at a point.
    pub(super) fn shows_at(&self, frame: &str, id: &str, point: Point) -> bool {
        let held = |item: &Item| self.holds(id, &item.node.id);
        let mut under = self.under(frame, point);
        under
            .find(|item| held(item) || self.stops(item, point))
            .is_some_and(held)
    }

    /// Every layer of the screen or of a frame on top at a point, from front to back.
    pub(super) fn under(&self, frame: &str, point: Point) -> impl Iterator<Item = &Item> {
        let scene = self.scene();
        scene.items.iter().rev().filter(move |item| {
            item.visible
                && hit::contains(item, point, 0.)
                && scene.reaches(item, point)
                && self.holds(frame, &item.node.id)
        })
    }
}
