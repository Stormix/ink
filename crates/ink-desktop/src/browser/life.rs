//! When a page on the canvas runs and when it is only a picture of itself.
//!
//! A page is live while someone uses it, or while it can be read on screen and the computer has
//! room for it. After that it rests in steps: a still picture, then paused scripts, then unloaded.
//! Each step frees more and takes longer to come back from.

/// How long a page that can be read stays live once nothing uses it.
pub const IDLE: f64 = 5.;
/// The same for a page that is off screen or too small to read.
pub const AWAY: f64 = 1.5;
/// How long a still page keeps running before its scripts are paused.
pub const PAUSE: f64 = 10.;
/// How long a paused page keeps its memory.
pub const UNLOAD: f64 = 5. * 60.;
/// A page this narrow on screen can't be read, so a picture of it does as well.
pub const READABLE: f32 = 160.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Runs and is shown as it changes.
    Live,
    /// Runs behind a picture of itself.
    Still,
    /// Its scripts are paused. It keeps its memory.
    Frozen,
    /// Closed. Only its picture, its address and its place are kept.
    #[default]
    Unloaded,
}

/// What decides a page's phase. The rest of a frame is of no concern here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Page {
    pub phase: Phase,
    /// When it got that phase, in seconds.
    pub since: f64,
    /// When it was last selected or used.
    pub used: f64,
    /// When it last deserved to be live.
    pub wanted: f64,
    /// Selected, used or worked on. It runs whatever else is true.
    pub active: bool,
    /// On screen and large enough to read.
    pub seen: bool,
    /// Holds something that was typed and would be lost with the page.
    pub unsaved: bool,
    /// Between two phases, or busy with a picture.
    pub busy: bool,
}

/// How many pages the computer has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Pages that run and are shown at once.
    pub live: usize,
    /// Pages that rest with their memory.
    pub resting: usize,
    /// So little memory is left that resting pages give theirs back now.
    pub tight: bool,
}

impl Room {
    /// From the memory that is free, in megabytes. A live page takes about 150 of them and a
    /// resting one about 100, and Ink is not the only program that wants what is left.
    pub fn of(free: Option<u64>) -> Self {
        let Some(free) = free else {
            return Self {
                live: 3,
                resting: 5,
                tight: false,
            };
        };
        Self {
            live: (free / 1024).clamp(1, 6) as usize,
            resting: (free / 384).clamp(2, 16) as usize,
            tight: free < 768,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Stay,
    /// Run again, and reload first if it was unloaded.
    Wake,
    /// Take a picture and show that.
    Rest,
    Freeze,
    Unload,
}

/// Which pages deserve to be live: the active ones, then the ones someone can read, most recently
/// used first, for as long as there is room.
fn wanted(pages: &[Page], room: Room) -> Vec<bool> {
    let mut wanted: Vec<bool> = pages.iter().map(|page| page.active).collect();
    let mut left = room
        .live
        .saturating_sub(wanted.iter().filter(|on| **on).count());
    let mut seen: Vec<usize> = (0..pages.len())
        .filter(|&index| pages[index].seen && !pages[index].active)
        .collect();
    seen.sort_by(|&a, &b| pages[b].used.total_cmp(&pages[a].used).then(a.cmp(&b)));
    for index in seen {
        // Reading an unloaded page would load it from the network, which only its user decides.
        if left == 0 {
            break;
        }
        if pages[index].phase != Phase::Unloaded {
            wanted[index] = true;
            left -= 1;
        }
    }
    wanted
}

/// What each page should do now. Call it again a few times a second, because time alone moves
/// pages on.
pub fn plan(pages: &mut [Page], room: Room, now: f64) -> Vec<Step> {
    let wanted = wanted(pages, room);
    for (page, wanted) in pages.iter_mut().zip(&wanted) {
        if *wanted {
            page.wanted = now;
        }
        if page.active {
            page.used = now;
        }
    }
    // The pages that rest longest give their memory back first when there are too many.
    let mut resting: Vec<usize> = (0..pages.len())
        .filter(|&index| !wanted[index] && pages[index].phase != Phase::Unloaded)
        .collect();
    resting.sort_by(|&a, &b| pages[b].used.total_cmp(&pages[a].used).then(a.cmp(&b)));
    let crowded: Vec<usize> = resting.iter().skip(room.resting).copied().collect();

    (0..pages.len())
        .map(|index| {
            let page = &pages[index];
            if page.busy {
                return Step::Stay;
            }
            if wanted[index] {
                return match page.phase {
                    Phase::Live => Step::Stay,
                    _ => Step::Wake,
                };
            }
            let hurry = room.tight || crowded.contains(&index);
            match page.phase {
                Phase::Live => {
                    let patience = if page.seen { IDLE } else { AWAY };
                    match hurry || now - page.wanted >= patience {
                        true => Step::Rest,
                        false => Step::Stay,
                    }
                }
                Phase::Still => match hurry || now - page.since >= PAUSE {
                    true => Step::Freeze,
                    false => Step::Stay,
                },
                // What someone typed is worth more than the memory it takes.
                Phase::Frozen if page.unsaved => Step::Stay,
                Phase::Frozen => match hurry || now - page.since >= UNLOAD {
                    true => Step::Unload,
                    false => Step::Stay,
                },
                Phase::Unloaded => Step::Stay,
            }
        })
        .collect()
}
