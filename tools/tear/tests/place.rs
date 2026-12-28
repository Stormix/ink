#[path = "../../../crates/ink-desktop/src/chat/place.rs"]
#[allow(dead_code)]
mod place;

use place::{BROWSER, GUTTER, INSPECTOR, LEFT, Place, Right, Window};
use tear_pbt::prelude::*;

const ZOOM_BAR: f32 = 114.;

/// A window Ink allows, up to a very large one.
fn size(w: u16, h: u16) -> [f32; 2] {
    [760. + f32::from(w % 1841), 480. + f32::from(h % 1200)]
}

fn right(kind: u8, saved: u16) -> Option<Right> {
    let saved = f32::from(saved % 1500);
    let least = match kind % 3 {
        0 => return None,
        1 => BROWSER,
        _ => INSPECTOR,
    };
    Some(Right { least, saved })
}

fn numbers(place: &Place) -> [f32; 7] {
    [
        place.left_width,
        place.left_most,
        place.left,
        place.right_width,
        place.right_most,
        place.right,
        place.bottom,
    ]
}

/// The panels, the toolbar and the chat card never cover each other or get too small.
#[tear_pbt::test]
fn nothing_overlaps(w: u16, h: u16, left: Option<u16>, kind: u8, saved: u16, pins: u8) {
    let size = size(w, h);
    let open = left.is_some();
    let window = Window {
        size,
        left: left.map(|width| f32::from(width % 600)),
        right: right(kind, saved),
        expanded: false,
    };
    let place = window.place();
    if open {
        prop_assert!(place.left_width >= LEFT[0] && place.left_width <= LEFT[1]);
        prop_assert!(place.left_width <= place.left_most);
    }
    if let Some(right) = window.right {
        prop_assert!(place.right_width >= right.least);
        let from = size[0] - GUTTER - place.right_width;
        prop_assert!(from >= GUTTER + place.left_width + GUTTER);
    }
    let dock = place.dock(usize::from(pins % 21));
    prop_assert!(dock.count <= usize::from(pins % 21));
    prop_assert!(dock.x + dock.width + dock.gap + ZOOM_BAR <= place.right + 1.);
    prop_assert!(dock.x >= GUTTER - 1.);
    let under = place.bottom <= size[1] - place::ABOVE_TOOLS;
    if open && !under {
        prop_assert!(dock.x >= place.left - 1.);
        prop_assert!(place.right - place.left >= 425.);
    }
    if !open {
        let [x, width] = place.card(&dock);
        prop_assert!(width >= 326. && x >= place.left && x + width <= place.right + 1.);
        let [least, most] = place.card_heights(width);
        prop_assert!(least >= 240. && least <= most && most <= place.card_most());
    }
}

/// Whatever opens or is dragged on the right, the message box stays where it was.
#[tear_pbt::test]
fn the_right_side_never_moves_the_message_box(w: u16, h: u16, left: u16, kind: u8, saved: u16) {
    let mut window = Window {
        size: size(w, h),
        left: Some(f32::from(left % 600)),
        right: None,
        expanded: false,
    };
    let before = window.place();
    window.right = right(kind, saved);
    let after = window.place();
    prop_assert_eq!(before.left_width, after.left_width);
    prop_assert_eq!(before.left_most, after.left_most);
    prop_assert_eq!(before.bottom, after.bottom);
}

/// An expanded browser starts after the left panel and ends at the window's edge.
#[tear_pbt::test]
fn an_expanded_browser_leaves_the_left_panel(w: u16, h: u16, left: Option<u16>, saved: u16) {
    let size = size(w, h);
    let place = Window {
        size,
        left: left.map(|width| f32::from(width % 600)),
        right: right(1, saved),
        expanded: true,
    }
    .place();
    prop_assert_eq!(size[0] - GUTTER - place.right_width, place.left);
    prop_assert_eq!(place.bottom, size[1] - GUTTER);
}

/// A window that isn't measured yet or a damaged preference still gives a layout.
#[tear_pbt::test]
fn every_number_is_one(w: u16, h: u16, bad: u8) {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.][usize::from(bad % 4)];
    for size in [[0.; 2], [f32::from(w), f32::from(h)]] {
        let place = Window {
            size,
            left: Some(bad),
            right: Some(Right {
                least: BROWSER,
                saved: bad,
            }),
            expanded: false,
        }
        .place();
        let dock = place.dock(12);
        let [x, width] = place.card(&dock);
        let more = [dock.x, dock.width, dock.step, dock.gap, x, width];
        prop_assert!(numbers(&place).into_iter().chain(more).all(f32::is_finite));
        prop_assert!(place.card_heights(width).into_iter().all(f32::is_finite));
    }
}

/// The sizes drawn in `design/Chat sidebar.ink`.
#[test]
fn the_drawn_frames_match() {
    let at = |w, h, left: bool, right: Option<(f32, f32)>| {
        let place = Window {
            size: [w, h],
            left: left.then_some(320.),
            right: right.map(|(least, saved)| Right { least, saved }),
            expanded: false,
        }
        .place();
        let dock = place.dock(12);
        let card = place.card(&dock);
        (place, dock, card)
    };
    let browser = Some((BROWSER, 480.));
    // Each is the column's width and height, the right side's, then the toolbar's x, width and
    // tools and the zoom bar's x.
    let frames = [
        (
            1440.,
            900.,
            browser,
            [320., 806., 480., 359., 435., 11., 810.],
        ),
        (
            1280.,
            820.,
            Some((INSPECTOR, 304.)),
            [320., 726., 304., 364., 446., 11., 826.],
        ),
        (
            1280.,
            820.,
            browser,
            [320., 726., 463., 356., 295., 7., 667.],
        ),
        (
            1024.,
            720.,
            browser,
            [320., 558., 392., 20., 446., 11., 482.],
        ),
        (760., 480., browser, [280., 318., 380., 20., 194., 4., 230.]),
    ];
    for (w, h, right, wanted) in frames {
        let (place, dock, _) = at(w, h, true, right);
        let zoom = (dock.x + dock.width + dock.gap).round();
        let found = [
            place.left_width,
            place.column(),
            place.right_width,
            dock.x,
            dock.width,
            dock.count as f32,
            zoom,
        ];
        assert_eq!(found, wanted, "{w}x{h}");
    }
    assert_eq!(at(1440., 900., false, browser).2, [206., 530.]);
    assert_eq!(at(760., 480., false, browser).2, [18., 326.]);
}
