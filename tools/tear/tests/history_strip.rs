#[path = "../../../crates/ink-desktop/src/extensions/history/strip/marks.rs"]
mod marks;

use std::sync::Arc;

use ink_owner::activity::{Action, Event};
use marks::{Mark, Plot, SPAN, TRACK, WIDTH, fits};
use tear_pbt::prelude::*;

fn edit(author: &str, slot: Option<usize>, revision: u64, time_ms: u64) -> Mark {
    Mark::Edit(Arc::new(Event {
        time_ms,
        revision,
        lineage: 1,
        author: author.into(),
        slot,
        palette: ink_owner::ACTIVITY_PALETTE,
        action: Action::Edit,
        added: 0,
        changed: 1,
        removed: 0,
        pages_changed: false,
        renamed: false,
        comments_changed: false,
    }))
}

#[test]
fn keyboard_order_preserves_equal_times_and_names_do_not_replace_the_designer() {
    let end = 2 * SPAN;
    let first = edit("You", Some(0), 1, end);
    let second = edit("You", Some(0), 2, end);
    let saved = Mark::Checkpoint {
        id: "proof".into(),
        created: end,
        name: "Before print".into(),
        revision: 2,
    };
    let plot = Plot::new(
        end,
        [first.clone(), second.clone(), saved.clone()].into_iter(),
    );
    assert_eq!(plot.lanes.len(), 2);
    assert_eq!(plot.end, end);
    assert_eq!(plot.spots.len(), 3);
    assert!(plot.spots[0].mark.same(&first));
    assert!(plot.spots[1].mark.same(&second));
    assert!(plot.spots[2].mark.same(&saved));
    assert!(
        matches!(&plot.spots[2].mark, Mark::Checkpoint { name, revision: 2, .. } if name == "Before print")
    );
    assert_eq!(plot.dots, [1, 2]);
    assert_eq!(plot.nearest(128., 14.), Some(1));
    assert_eq!(plot.nearest(128., 25.), Some(2));
}

#[tear_pbt::test]
fn only_recorded_times_in_the_last_half_hour_are_plotted(age: u32, slot: u8) {
    let end = 3 * SPAN;
    let age = u64::from(age) % (2 * SPAN);
    let at = end - age;
    let slot = usize::from(slot) % ink_owner::SESSION_SLOTS;
    let event = edit("Claude 1", Some(slot), 4, at);
    let plot = Plot::new(
        end,
        [
            edit("You", None, 1, 0),
            edit("You", None, 2, end - SPAN - 1),
            edit("Claude 1", Some(0), 3, end - SPAN),
            event.clone(),
            edit("Claude 2", Some(slot), 5, end),
            edit("Codex", Some(1), 6, end + 1),
        ]
        .into_iter(),
    );
    prop_assert_eq!(plot.lanes.len(), 3);
    prop_assert_eq!(plot.lanes[1].name.as_str(), "Claude 1");
    prop_assert_eq!(plot.lanes[2].name.as_str(), "Claude 2");
    prop_assert_eq!(plot.reconnect, age <= SPAN && slot != 0);
    prop_assert_eq!(plot.spots.len(), if age <= SPAN { 3 } else { 2 });
    prop_assert_eq!(plot.spots[0].x, 0.);
    prop_assert_eq!(plot.spots.last().unwrap().x, TRACK);
    if age <= SPAN {
        let spot = &plot.spots[1];
        prop_assert!(spot.mark.same(&event));
        prop_assert_eq!(spot.y, plot.spots[0].y);
        prop_assert!(spot.y != plot.spots[2].y);
        prop_assert_eq!(
            plot.nearest(spot.x + 11.5, 6. + spot.y + plot.height / 2.),
            Some(1)
        );
    }
}

#[tear_pbt::test]
fn history_scrubbing_reaches_each_step_and_stops_at_both_ends(n: u16, at: u16) {
    let count = usize::from(n) + 1;
    let index = usize::from(at) % count;
    let x = marks::ruler_x(index, count);
    prop_assert!((0.0..=marks::RULER).contains(&x));
    prop_assert_eq!(marks::ruler_step(x, count), index);
    prop_assert_eq!(marks::ruler_step(-100., count), 0);
    prop_assert_eq!(marks::ruler_step(marks::RULER + 100., count), count - 1);
    prop_assert_eq!(marks::ruler_x(0, 1), marks::RULER);
}

#[tear_pbt::test]
fn the_strip_reserves_space_for_ask_and_zoom(page: u8, window: u16, ask: u16) {
    let page_end = 12. + f32::from(page);
    let zoom_start = 640. + f32::from(window);
    let ask_x = f32::from(ask);
    if fits(page_end, zoom_start, Some((ask_x, ask_x + 440.))) {
        let start = page_end + 8.;
        let end = start + WIDTH;
        prop_assert!(end + 8. <= zoom_start);
        prop_assert!(end + 8. <= ask_x || start >= ask_x + 448.);
    }
    prop_assert!(fits(365.88, 1044., Some((0., 264.))));
    prop_assert!(!fits(97.88, 640., Some((160., 600.))));
    prop_assert!(!fits(97.88, 364., Some((58., 454.))));
    prop_assert!(!fits(365.88, 480., None));
}
