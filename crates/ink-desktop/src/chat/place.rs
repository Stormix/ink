//! Where the left column, the right side, the toolbar and the chat card go. Free of Rune, so Tear
//! can check every window size. All sizes are points, and the toolbar is `theme`'s bar.

/// Between a panel and the window's edge.
pub const GUTTER: f32 = 18.;
/// Between two cards.
pub const GAP: f32 = 10.;
/// Under the title bar.
const TOP: f32 = 76.;
pub const LEFT: [f32; 2] = [280., 480.];
pub const BROWSER: f32 = 380.;
pub const INSPECTOR: f32 = 220.;
/// From here the toolbar fits between the panels at their narrowest. Only the window decides, so
/// nothing jumps when a panel opens or is dragged.
const WIDE: f32 = 1197.;
/// What the toolbar needs between the panels, and what stays of the canvas in a smaller window.
const TOOLS: f32 = 425.;
const CANVAS: f32 = 240.;
pub const ZOOM_BAR: f32 = 114.;
/// The toolbar without its tools, and the least and most each tool takes.
const BAR: f32 = 50.;
const TOOL: [f32; 2] = [35., 40.];
/// Between the toolbar and the zoom bar.
const BAR_GAP: [f32; 2] = [16., 51.];
/// From the window's bottom edge to what is above the toolbar.
pub const ABOVE_TOOLS: f32 = 86.;
/// A message box, a folded chat card or a status that takes one line.
pub const LINE: f32 = 46.;
/// Keeps the canvas in sight above the open chat card.
const CARD_TOP: f32 = 124.;

/// The browser, the inspector or a drawer.
#[derive(Clone, Copy)]
pub struct Right {
    pub least: f32,
    pub saved: f32,
}

#[derive(Clone, Copy)]
pub struct Window {
    pub size: [f32; 2],
    /// The saved width of the left panel while it is open.
    pub left: Option<f32>,
    pub right: Option<Right>,
    /// The browser covers the canvas.
    pub expanded: bool,
}

/// `left` and `right` are the edges of the canvas area, `bottom` that of the left column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left_width: f32,
    pub left_most: f32,
    pub left: f32,
    pub right_width: f32,
    pub right_most: f32,
    pub right: f32,
    pub bottom: f32,
    /// Where the toolbar can start.
    tools: f32,
    height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub x: f32,
    pub width: f32,
    pub count: usize,
    pub step: f32,
    /// To the zoom bar.
    pub gap: f32,
}

/// Unlike `f32::clamp`, this never panics, and a number that isn't one becomes the most.
fn fit(value: f32, least: f32, most: f32) -> f32 {
    value.min(most).max(least)
}

impl Window {
    pub fn place(&self) -> Place {
        let [w, h] = self.size;
        let wide = w >= WIDE;
        let [least, most] = LEFT;
        let left_most = if wide {
            (w - 877.).min(most)
        } else {
            (w - 692.).min(320.)
        }
        .max(least);
        let left_width = self.left.map_or(0., |saved| fit(saved, least, left_most));
        let open = self.left.is_some();
        let left = if open {
            left_width + 2. * GUTTER
        } else {
            GUTTER
        };
        let keep = if open && !wide { CANVAS } else { TOOLS };
        let least = self.right.map_or(INSPECTOR, |right| right.least);
        let right_most = (w - left - 2. * GUTTER - keep).max(least);
        let right_width = match self.right {
            Some(_) if self.expanded => (w - left - GUTTER).max(least),
            Some(right) => fit(right.saved, least, right_most),
            None => 0.,
        };
        let right = match self.right {
            Some(_) => w - right_width - 2. * GUTTER,
            None => w - GUTTER,
        };
        let under = open && !wide && !self.expanded;
        Place {
            left_width,
            left_most,
            left,
            right_width,
            right_most,
            right,
            bottom: h - if under { ABOVE_TOOLS } else { GUTTER },
            tools: if wide { left } else { GUTTER },
            height: h,
        }
    }
}

impl Place {
    /// How much there is for the left panel and the message box under it.
    pub fn column(&self) -> f32 {
        (self.bottom - TOP).max(0.)
    }

    /// The toolbar with as many of its pinned tools as fit. The others are under More.
    pub fn dock(&self, pins: usize) -> Dock {
        let room = self.right - self.tools;
        let free = room - ZOOM_BAR - BAR_GAP[0] - BAR;
        let count = pins.min((free / TOOL[0]).max(0.) as usize);
        let step = fit((free / count.max(1) as f32).floor(), TOOL[0], TOOL[1]);
        let width = BAR + count as f32 * step;
        let rest = room - ZOOM_BAR - width;
        let gap = fit(rest / 2., BAR_GAP[0], BAR_GAP[1]);
        // The tools are in the middle until the zoom bar needs the space.
        let pad = fit(rest - gap, 0., ZOOM_BAR + gap);
        let x = self.tools + (rest - gap - pad) / 2. + pad;
        Dock {
            x: x.round(),
            width,
            count,
            step,
            gap,
        }
    }

    /// The left edge and the width of the chat card.
    pub fn card(&self, dock: &Dock) -> [f32; 2] {
        let width = fit(dock.width, 440., 560.).min(self.right - self.left);
        let x = dock.x + (dock.width - width) / 2.;
        [fit(x, self.left, self.right - width).round(), width]
    }

    /// The least and the most of the open chat card's height.
    pub fn card_heights(&self, width: f32) -> [f32; 2] {
        let least = if is_roomy(width) { 240. } else { 268. };
        let most = (self.height * 0.45).max(least).min(self.card_most());
        [least.min(most), most]
    }

    /// How far a growing message can push the chat card.
    pub fn card_most(&self) -> f32 {
        (self.height - ABOVE_TOOLS - CARD_TOP).max(LINE)
    }
}

/// Whether a message box in the chat card has every control in one row.
pub fn is_roomy(card: f32) -> bool {
    card >= 440.
}

/// Whether the left column only has room for one line of message box.
pub fn is_short(column: f32) -> bool {
    column < 400.
}

/// How many lines a message in the left column shows before it scrolls.
pub fn lines(column: f32) -> usize {
    if column >= 600. {
        5
    } else if is_short(column) {
        2
    } else {
        3
    }
}

/// How high the message box in the left column is while its draft has one line.
pub fn message_height(column: f32, pictures: bool, queued: bool) -> f32 {
    if is_short(column) && !pictures && !queued {
        return LINE;
    }
    full_height(pictures, queued)
}

/// The same with all its rows.
pub fn full_height(pictures: bool, queued: bool) -> f32 {
    114. + if pictures { 52. } else { 0. } + if queued { 28. } else { 0. }
}
