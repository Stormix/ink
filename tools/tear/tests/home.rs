#[path = "../../../crates/ink-desktop/src/tabs_home/layout.rs"]
#[allow(dead_code)]
mod layout;

#[path = "../../../crates/ink-desktop/src/tabs_home/activity/week.rs"]
mod week;

#[path = "home/activity.rs"]
mod activity;

use layout::{Layout, matches_query, preview_width};
use tear_pbt::prelude::*;

#[test]
fn the_library_keeps_its_measured_insets_and_shows_the_list_at_minimum_size() {
    let full = Layout::new(1440., 900.);
    assert!(full.docked);
    assert_eq!(
        (full.left, full.width, full.latest),
        (288., 856., Some(320.))
    );
    assert_eq!((full.columns, full.card, full.gap), (3, 274., 17.));
    assert_eq!(preview_width(full.width), 536.);
    assert_eq!(full.tab_bounds(332., 0., 138., false), (550., 332.));
    let narrow = Layout::new(900., 600.);
    assert!(!narrow.docked);
    assert_eq!(
        (narrow.left, narrow.width, narrow.latest),
        (24., 852., Some(268.))
    );
    assert_eq!((narrow.columns, narrow.card, narrow.gap), (3, 274., 14.));
    let minimum = Layout::new(760., 480.);
    assert!(!minimum.docked);
    assert_eq!(
        (minimum.left, minimum.width, minimum.latest),
        (24., 712., None)
    );
    assert_eq!(minimum.columns, 2);
}

#[tear_pbt::test]
fn long_tab_strips_leave_room_for_late_recovery_and_both_wings(
    w: u16,
    h: u16,
    mac: bool,
    late: bool,
) {
    let width = 760. + f32::from(w % 1900);
    let at = Layout::new(width, 480. + f32::from(h % 1000));
    let (leading, trailing) = if mac { (76., 0.) } else { (0., 138.) };
    let (x, tabs) = at.tab_bounds(4000., leading, trailing, late);
    let end = if at.docked {
        width - 272.
    } else {
        width - trailing - 114.
    };
    let start = if at.docked { 264. } else { leading + 138. };
    prop_assert!(x >= start);
    prop_assert!(tabs >= 136.);
    prop_assert!(x + tabs + if late { 138. } else { 0. } <= end);
    prop_assert!(at.card * at.columns as f32 + at.gap * (at.columns - 1) as f32 <= at.width);
    prop_assert!(at.width - preview_width(at.width) >= 316.);
}

#[test]
fn words_can_match_the_name_and_folder_in_either_order() {
    assert!(matches_query("studio  pen", "Pen box", "Design Studio"));
    assert!(matches_query("pen studio", "Pen box", "Design Studio"));
    assert!(matches_query("drafts", "Pen box", "Drafts"));
    assert!(!matches_query("studio blue", "Pen box", "Design Studio"));
}
