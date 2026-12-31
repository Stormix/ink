//! Window placement in logical points. Shared with the Tear model.

pub const LEFT: [f32; 2] = [264., 480.];
pub const BROWSER: f32 = 380.;
pub const INSPECTOR: f32 = 220.;
pub const TOOL: f32 = 34.;
pub const BAR: f32 = 32.;
pub const WET_BAR: f32 = 34.;
pub const WET_RAIL: f32 = 38.;
pub const WET_TOOL_HEIGHT: f32 = 31.;
pub const SHORT_ACTIONS: f32 = 121.;
pub const CAPTION: f32 = 40.;
pub const GAP: f32 = 10.;
pub const LINE: f32 = 46.;
const EDGE: f32 = 12.;
const DOCK: f32 = 16.;
const TOP: f32 = 20.;
const ZOOM: f32 = 108.;
const ASK: f32 = 440.;
const CARD_TOP: f32 = 124.;
const MIN_TIMELINE: f32 = 150.;
// At minimum width both panels still leave room for the foot controls and tabs.
const CANVAS: f32 = 760. - LEFT[0] - INSPECTOR;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn end(self) -> f32 {
        self.x + self.w
    }
}

#[derive(Clone, Copy)]
pub struct Right {
    pub least: f32,
    pub saved: f32,
}

#[derive(Clone, Copy)]
pub struct Window {
    pub size: [f32; 2],
    pub left: Option<f32>,
    pub right: Option<Right>,
    pub expanded: bool,
    pub timeline: bool,
    pub wet: bool,
    pub pins: usize,
    pub tabs: f32,
    pub page: f32,
    /// Space taken by the native window controls on each side.
    pub controls: [f32; 2],
    pub message: f32,
    /// Requested conversation height, or None for just the composer.
    pub conversation: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub bounds: Rect,
    pub count: usize,
}

pub fn rail_break(index: usize) -> bool {
    matches!(index, 2 | 7)
}

fn wet_rail_height(pins: usize) -> f32 {
    let breaks = (0..=pins).filter(|&i| rail_break(i)).count();
    6. + WET_TOOL_HEIGHT * (pins + 1) as f32 + pins as f32 + 8. * breaks as f32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foot {
    pub page: Rect,
    pub zoom: Rect,
    pub tools: Dock,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left_width: f32,
    pub left_most: f32,
    pub right_width: f32,
    pub right_most: f32,
    pub right_panel: Option<Rect>,
    /// Inside the gaps between floating bars and panels.
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub corner: Rect,
    pub caption: Rect,
    pub tabs: Rect,
    pub actions: Rect,
    pub foot: Option<Foot>,
    pub ask: Option<Rect>,
    pub timeline: Option<Rect>,
    pub insets: [f32; 4],
}

impl Window {
    pub fn fits_layers(width: f32, right: Option<Right>, expanded: bool) -> bool {
        expanded || right.is_none_or(|r| width.max(760.) >= LEFT[0] + CANVAS + r.least)
    }

    pub fn place(&self) -> Place {
        let bar = if self.wet { WET_BAR } else { BAR };
        let w = self.size[0].max(760.);
        let h = self.size[1].max(480.);
        let [leading, trailing] = self.controls;
        let caption = Rect::new(w - trailing, 0., trailing, CAPTION);
        let open = self.left.is_some() && Self::fits_layers(w, self.right, self.expanded);
        let least = self.right.map_or(0., |r| r.least);
        let keep = if self.expanded {
            BROWSER
        } else {
            CANVAS + least.max(trailing)
        };
        let left_most = (w - keep).clamp(LEFT[0], LEFT[1]);
        let left_width = if open {
            self.left.unwrap().min(left_most).max(LEFT[0])
        } else {
            0.
        };
        let right_most = (w - left_width - if open { CANVAS } else { BROWSER }).max(least);
        let right_width = self.right.map_or(0., |r| {
            if self.expanded {
                w - left_width
            } else {
                r.saved.min(right_most).max(r.least)
            }
        });
        let right_panel = self.right.map(|_| {
            let y = if self.expanded { TOP + bar + EDGE } else { 0. };
            Rect::new(w - right_width, y, right_width, h - y)
        });
        let left = if open { left_width + DOCK } else { EDGE };
        let right = if right_panel.is_some() && !self.expanded {
            w - right_width - DOCK
        } else {
            w - EDGE
        };
        let corner = if open {
            Rect::new(8. + leading, 8., 2. * TOOL, BAR)
        } else {
            Rect::new(EDGE + leading, TOP, 2. * TOOL, BAR)
        };
        let start = if open { left } else { corner.end() + EDGE };
        let end = right.min(caption.x - if self.expanded { DOCK } else { EDGE });
        let actions_width = if self.wet && w < 1300. {
            SHORT_ACTIONS
        } else if self.right.is_none() && !self.wet {
            7. * TOOL
        } else {
            6. * TOOL
        };
        let full = end - start >= 332. + 20. + actions_width && (open || w >= 960.);
        let width = if full { actions_width } else { TOOL };
        let actions = Rect::new(end - width, TOP, width, bar);
        let available = actions.x - 20. - start;
        let width = self.tabs.min(available).max(0.);
        let center = if self.expanded {
            (left_width + end - 46.) / 2.
        } else if open {
            (left + right) / 2.
        } else {
            (left + end + EDGE / 2.) / 2.
        };
        let centered = (center - width / 2.).round();
        let x = if self.wet {
            centered.min(actions.x - 16. - width).max(start)
        } else if centered + width > actions.x - 20. {
            start
        } else {
            centered.max(start)
        };
        let tabs = Rect::new(x, TOP, width, bar);
        let mut place = Place {
            left_width,
            left_most,
            right_width,
            right_most,
            right_panel,
            left,
            right,
            bottom: h,
            corner,
            caption,
            tabs,
            actions,
            foot: None,
            timeline: None,
            ask: open.then(|| {
                let height = self.message.min(h - CARD_TOP);
                Rect::new(0., h - height, left_width, height)
            }),
            insets: [left, TOP + bar, w - right, EDGE],
        };
        if !self.expanded {
            place.canvas(self, w, h);
        }
        place
    }
}

impl Place {
    fn canvas(&mut self, window: &Window, w: f32, h: f32) {
        let bar = self.actions.h;
        let tools_top = TOP + bar + DOCK;
        let (foot_gap, zoom_width, rail) = if window.wet {
            (14., 116., WET_RAIL)
        } else {
            (EDGE, ZOOM, TOOL)
        };
        let foot_y = h - foot_gap - bar;
        let zoom = Rect::new(self.right - zoom_width, foot_y, zoom_width, bar);
        let page = Rect::new(
            self.left,
            foot_y,
            window.page.min(zoom.x - self.left - EDGE),
            bar,
        );
        let mut bottom = foot_y;
        if self.left_width == 0. {
            let start = self.left + rail + EDGE;
            let width = ASK.min(self.right - start);
            let x = ((self.left + self.right - width) / 2.).floor().max(start);
            let beside = x >= page.end() + EDGE && x + width <= zoom.x - EDGE;
            let end = if beside { h - EDGE } else { foot_y - 8. };
            let folded = 88. + (window.message - 112.).max(0.);
            let height = window.conversation.map_or(folded, |saved| {
                let [least, most] = card_heights(h, end, width);
                saved.min(most).max(least).floor()
            });
            bottom = end - height;
            self.ask = Some(Rect::new(x, bottom, width, height));
        }
        // A temporary conversation can use the timeline's space in a short window.
        let timeline_gap = if window.wet { 6. } else { EDGE };
        if window.timeline && bottom >= tools_top + rail + 2. * EDGE + MIN_TIMELINE {
            let target = match (window.wet, h < 800.) {
                (true, true) => 240.,
                (true, false) => 278.,
                (false, _) => 264.,
            };
            let min_canvas = if window.wet { 220. } else { 218. };
            let height = (bottom - timeline_gap - min_canvas).clamp(MIN_TIMELINE, target);
            bottom -= timeline_gap + height;
            let (start, end) = if window.wet {
                (self.left_width, w - self.right_width)
            } else {
                (self.left, self.right)
            };
            self.timeline = Some(Rect::new(start, bottom, end - start, height));
        }
        let limit = self.timeline.map_or(foot_y - DOCK, |t| {
            (t.y - if t.h == MIN_TIMELINE { 14. } else { DOCK }).max(tools_top + rail)
        });
        let room = limit - tools_top;
        let (count, height, center) = if window.wet {
            let mut count = window.pins.min((room / WET_TOOL_HEIGHT) as usize);
            while count > 0 && wet_rail_height(count) > room {
                count -= 1;
            }
            let height = wet_rail_height(count);
            (
                count,
                height,
                (self.timeline.map_or(h, |t| t.y) - height) / 2.,
            )
        } else {
            let slots = (room / TOOL).floor() as usize;
            let count = window.pins.min(slots.saturating_sub(1));
            let height = (count + 1) as f32 * TOOL;
            (count, height, ((h - height) / 2.).floor())
        };
        let y = center.min(limit - height).max(tools_top);
        let tools = Dock {
            bounds: Rect::new(self.left, y, rail, height),
            count,
        };
        self.foot = Some(Foot { page, zoom, tools });
        self.insets = [tools.bounds.end(), TOP + bar, w - self.right, h - bottom];
    }

    pub fn column(&self) -> f32 {
        self.bottom
    }

    pub fn card_heights(&self, width: f32) -> [f32; 2] {
        let end = self.ask.map_or(self.bottom - EDGE, |r| r.y + r.h);
        card_heights(self.bottom, end, width)
    }

    pub fn overflow(&self) -> Rect {
        Rect::new(
            self.actions.end() - 228.,
            self.actions.y + self.actions.h + 6.,
            228.,
            212.,
        )
    }
}

fn card_heights(height: f32, end: f32, width: f32) -> [f32; 2] {
    let least = if is_roomy(width) { 240. } else { 268. };
    let most = (height * 0.45).max(least).min(end - CARD_TOP);
    [least.min(most), most]
}

pub fn show_controls([w, h]: [f32; 2], width: f32) -> Rect {
    Rect::new(((w - width) / 2.).floor(), h - EDGE - BAR, width, BAR)
}

pub fn show_room(size: [f32; 2]) -> Rect {
    Rect::new(30., 30., size[0] - 60., show_controls(size, 252.).y - 61.)
}

pub fn is_roomy(card: f32) -> bool {
    card >= ASK
}

pub fn is_short(column: f32) -> bool {
    column < 400.
}

pub fn lines(column: f32) -> usize {
    if column >= 600. {
        5
    } else if is_short(column) {
        2
    } else {
        3
    }
}

pub fn full_height(pictures: bool, queued: bool) -> f32 {
    112. + if pictures { 30. } else { 0. } + if queued { 36. } else { 0. }
}
