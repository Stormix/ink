#[path = "../../../crates/ink-desktop/src/browser/life.rs"]
#[allow(dead_code)]
mod life;

use life::{Page, Phase, Room, Step};
use tear_pbt::prelude::*;

/// What happens to one page in one step of a session: whether someone uses it, can read it, has
/// typed into it, and how long until the next look.
type Turn = (u8, u8, u8, u8, u8);

fn room(live: u8, resting: u8, tight: bool) -> Room {
    Room {
        live: usize::from(live % 7),
        resting: usize::from(resting % 9),
        tight,
    }
}

/// Does what the plan says, the way the editor does once the page has answered.
fn follow(pages: &mut [Page], steps: &[Step], now: f64) {
    for (page, step) in pages.iter_mut().zip(steps) {
        let next = match step {
            Step::Stay => continue,
            Step::Wake => Phase::Live,
            Step::Rest => Phase::Still,
            Step::Freeze => Phase::Frozen,
            Step::Unload => Phase::Unloaded,
        };
        page.phase = next;
        page.since = now;
    }
}

/// Runs a session and checks every plan on the way.
fn session(count: u8, turns: &[Turn], room: Room, check: impl Fn(&[Page], &[Step], f64)) {
    let mut pages = vec![Page::default(); usize::from(count % 9) + 1];
    let mut now = 0.;
    for &(which, active, seen, typed, wait) in turns {
        let at = usize::from(which) % pages.len();
        pages[at].active = active % 3 == 0;
        pages[at].seen = seen % 2 == 0;
        // Typing needs a page that runs, and stays until the page is gone.
        if typed % 5 == 0 && pages[at].phase == Phase::Live {
            pages[at].unsaved = true;
        }
        // The editor plans a few times a second, and time passes between two plans.
        now += 0.25 + f64::from(wait) * 2.;
        let steps = life::plan(&mut pages, room, now);
        check(&pages, &steps, now);
        follow(&mut pages, &steps, now);
        for page in &mut pages {
            if page.phase == Phase::Unloaded {
                page.unsaved = false;
            }
        }
    }
}

/// A page someone uses runs, whatever the memory is like.
#[tear_pbt::test]
fn a_page_in_use_runs(count: u8, turns: Vec<Turn>, live: u8, resting: u8, tight: bool) {
    session(
        count,
        &turns,
        room(live, resting, tight),
        |pages, steps, _| {
            for (page, step) in pages.iter().zip(steps) {
                if page.active {
                    let runs = page.phase == Phase::Live && *step == Step::Stay;
                    prop_assert!(runs || *step == Step::Wake, "{page:?} got {step:?}");
                }
            }
        },
    );
}

/// What someone typed is never thrown away to save memory.
#[tear_pbt::test]
fn typing_is_never_unloaded(count: u8, turns: Vec<Turn>, live: u8, resting: u8, tight: bool) {
    session(
        count,
        &turns,
        room(live, resting, tight),
        |pages, steps, _| {
            for (page, step) in pages.iter().zip(steps) {
                prop_assert!(!(page.unsaved && *step == Step::Unload), "{page:?}");
            }
        },
    );
}

/// No more pages run than there is room for, except those someone uses. A page that just lost
/// its turn keeps running for a few seconds, which is not counted here.
#[tear_pbt::test]
fn live_pages_fit_the_room(count: u8, turns: Vec<Turn>, live: u8, resting: u8) {
    let room = room(live, resting, false);
    session(count, &turns, room, |pages, steps, now| {
        let active = pages.iter().filter(|page| page.active).count();
        let runs = |page: &Page, step: Step| match step {
            Step::Wake => true,
            Step::Stay => page.phase == Phase::Live && page.wanted == now,
            _ => false,
        };
        let others = pages.iter().zip(steps);
        let running = others.filter(|(page, step)| !page.active && runs(page, **step));
        prop_assert!(running.count() <= room.live.saturating_sub(active));
    });
}

/// Only its user loads a page again. Coming into view is not enough, because loading reaches out
/// to the network.
#[tear_pbt::test]
fn only_use_loads_a_page(count: u8, turns: Vec<Turn>, live: u8, resting: u8, tight: bool) {
    session(
        count,
        &turns,
        room(live, resting, tight),
        |pages, steps, _| {
            for (page, step) in pages.iter().zip(steps) {
                let loads = page.phase == Phase::Unloaded && *step == Step::Wake;
                prop_assert!(!loads || page.active, "{page:?}");
            }
        },
    );
}

/// A page that nobody uses or sees, and that holds nothing typed, gives its memory back within
/// the times the editor promises.
#[tear_pbt::test]
fn an_idle_page_is_unloaded(count: u8, live: u8, resting: u8) {
    let room = room(live, resting, false);
    let mut pages = vec![
        Page {
            phase: Phase::Live,
            ..Page::default()
        };
        usize::from(count % 9) + 1
    ];
    let mut now = 0.;
    let end = life::AWAY + life::PAUSE + life::UNLOAD + 3.;
    while now <= end {
        let steps = life::plan(&mut pages, room, now);
        follow(&mut pages, &steps, now);
        now += 0.25;
    }
    prop_assert!(pages.iter().all(|page| page.phase == Phase::Unloaded));
}

/// Each step frees more than the one before, and none is skipped on the way down.
#[tear_pbt::test]
fn pages_rest_one_step_at_a_time(count: u8, turns: Vec<Turn>, live: u8, resting: u8, tight: bool) {
    session(
        count,
        &turns,
        room(live, resting, tight),
        |pages, steps, _| {
            for (page, step) in pages.iter().zip(steps) {
                let fits = match step {
                    Step::Stay | Step::Wake => true,
                    Step::Rest => page.phase == Phase::Live,
                    Step::Freeze => page.phase == Phase::Still,
                    Step::Unload => page.phase == Phase::Frozen,
                };
                prop_assert!(fits, "{page:?} got {step:?}");
            }
        },
    );
}

/// More free memory never leaves room for fewer pages.
#[tear_pbt::test]
fn more_memory_is_more_room(a: u32, b: u32) {
    let (less, more) = (u64::from(a.min(b)), u64::from(a.max(b)));
    let (small, large) = (Room::of(Some(less)), Room::of(Some(more)));
    prop_assert!(small.live <= large.live && small.resting <= large.resting);
    prop_assert!(small.live >= 1 && small.resting >= 2);
    prop_assert!(!large.tight || small.tight);
}
