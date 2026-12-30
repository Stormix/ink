#[path = "../../../crates/ink-desktop/src/chat/ask.rs"]
mod ask;
#[path = "../../../crates/ink-desktop/src/chat/place.rs"]
#[allow(dead_code)]
mod place;

use ask::{FollowUp, Typing};
use tear_pbt::prelude::*;

// Ask r1. The files example has a Queue action, not a queued message.
#[test]
fn docked_rows_keep_their_measured_height() {
    assert_eq!(place::full_height(false, false), 112.);
    assert_eq!(place::full_height(true, false), 142.);
    assert_eq!(place::full_height(false, true), 148.);
    assert_eq!(place::full_height(true, true), 178.);
}

#[tear_pbt::test]
fn only_one_follow_up(
    sending: bool,
    occupied: bool,
    stopping: bool,
    text: bool,
    file: bool,
    steer: bool,
) {
    let writable = !occupied && !stopping;
    let choices = ask::follow_up(sending, writable, text || file, steer && !file);
    if occupied || stopping || !sending || (!text && !file) {
        prop_assert_eq!(choices, None);
    } else if file || !steer {
        prop_assert_eq!(choices, Some(FollowUp::Queue));
    } else {
        prop_assert_eq!(choices, Some(FollowUp::SteerOrQueue));
    }
}

#[tear_pbt::test]
fn the_last_edit_sets_one_drying_deadline(edits: Vec<(u8, u8)>) {
    let mut typing = Typing::default();
    let mut now = 0.;
    prop_assert_eq!(typing.poll(now), None);
    for (thread, delay) in edits {
        let id = u64::from(thread);
        now += f64::from(delay) / 100.;
        typing = Typing::Changed(id);
        prop_assert!(typing.active(id));
        prop_assert!(!typing.active(id + 1));
        prop_assert_eq!(typing.poll(now), Some(now + 1.1));
        prop_assert_eq!(typing.poll(now + 0.01), Some(now + 1.1));
        now += 0.01;
    }
    prop_assert_eq!(typing.poll(now + 1.1), None);
    prop_assert_eq!(typing.poll(now + 2.), None);
}

#[tear_pbt::test]
fn reduced_motion_keeps_both_lights_in_place(extra: u8, working: bool) {
    let width = 264. + f32::from(extra);
    prop_assert_eq!(ask::travel(true, working, width), (0., 0.));
    prop_assert_eq!(
        ask::travel(false, working, width),
        if working { (width, 0.) } else { (0., -200.) }
    );
}
