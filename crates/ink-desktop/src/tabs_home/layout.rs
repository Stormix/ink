//! The two side panels become overlays when they would crowd the library.

pub const CHATS: f32 = 264.;
pub const START: f32 = 272.;
pub const EDGE: f32 = 24.;
pub const TOP: f32 = 112.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wing {
    Chats,
    Start,
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub docked: bool,
    pub chats: bool,
    pub left: f32,
    pub width: f32,
    pub columns: usize,
    pub gap: f32,
    pub card: f32,
    pub latest: Option<f32>,
}

impl Layout {
    pub fn new(width: f32, height: f32, show_chats: bool) -> Self {
        let docked = width >= 1280.;
        let chats = docked && show_chats;
        let left = EDGE + if chats { CHATS } else { 0. };
        let width = width - left - EDGE - if docked { START } else { 0. };
        let columns = if width < 802. { 2 } else { 3 };
        let gap = if docked { 17. } else { 14. };
        let card = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
        let latest = if height < 560. {
            None
        } else if docked && height >= 720. {
            Some(320.)
        } else {
            Some(268.)
        };
        Self {
            docked,
            chats,
            left,
            width,
            columns,
            gap,
            card,
            latest,
        }
    }

    pub fn tab_bounds(&self, desired: f32, leading: f32, trailing: f32, late: bool) -> (f32, f32) {
        let (start, end) = if self.docked {
            // Leave room for both corner buttons when the library extends behind them.
            (self.left.max(leading + 84.), self.left + self.width)
        } else {
            // Window menu and Chats on the left, New sheet before the native caption.
            (leading + 146., self.left + self.width - trailing - 102.)
        };
        let end = end - if late { 150. } else { 0. };
        let width = desired.min(end - start);
        let x = (self.left + (self.width - width) / 2.)
            .round()
            .clamp(start, (end - width).max(start));
        (x, width)
    }
}

pub fn preview_width(width: f32) -> f32 {
    536_f32.min(width - 316.)
}

pub fn matches_query(query: &str, name: &str, location: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let name = name.to_lowercase();
    let location = location.to_lowercase();
    query
        .split_whitespace()
        .all(|word| name.contains(word) || location.contains(word))
}
