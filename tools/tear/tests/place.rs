#[path = "../../../crates/ink-desktop/src/chat/place.rs"]
#[allow(dead_code)]
mod place;

use place::{BROWSER, INSPECTOR, Rect, Right, Window};
use tear_pbt::prelude::*;

fn window(size: [f32; 2], left: Option<f32>, right: Option<(f32, f32)>) -> Window {
    Window {
        size,
        left,
        right: right.map(|(least, saved)| Right { least, saved }),
        expanded: false,
        timeline: false,
        wet: false,
        pins: 12,
        tabs: 332.,
        page: 85.88,
        controls: [0., 138.],
        message: 112.,
        conversation: None,
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

// Ink window layouts.ink, window-layouts r2. Both modes have the same viewport rectangles.
#[test]
fn windows_editor_and_timeline() {
    let mut win = window([1440., 900.], Some(264.), Some((INSPECTOR, 272.)));
    for timeline in [false, true] {
        win.timeline = timeline;
        let p = win.place();
        assert_eq!([p.left_width, p.column()], [264., 900.]);
        assert_eq!(p.right_panel, Some(rect(1168., 0., 272., 900.)));
        assert_eq!(p.caption, rect(1302., 0., 138., 40.));
        assert_eq!(p.corner, rect(8., 8., 68., 32.));
        assert_eq!(p.tabs, rect(550., 20., 332., 32.));
        assert_eq!(p.actions, rect(948., 20., 204., 32.));
        assert_eq!(p.ask, Some(rect(0., 788., 264., 112.)));
        let f = p.foot.unwrap();
        assert_eq!(f.page, rect(280., 856., 85.88, 32.));
        assert_eq!(f.zoom, rect(1044., 856., 108., 32.));
        assert_eq!(f.tools.count, 12);
        if timeline {
            assert_eq!(p.timeline, Some(rect(280., 580., 872., 264.)));
            assert_eq!(f.tools.bounds, rect(280., 122., 34., 442.));
            assert_eq!(p.insets, [314., 52., 288., 320.]);
        } else {
            assert_eq!(p.timeline, None);
            assert_eq!(f.tools.bounds, rect(280., 229., 34., 442.));
            assert_eq!(p.insets, [314., 52., 288., 44.]);
        }
    }
}

#[test]
fn wet_floating_bars() {
    let mut win = window([1440., 900.], Some(264.), Some((INSPECTOR, 272.)));
    win.wet = true;
    win.pins = 8;
    let p = win.place();
    let f = p.foot.unwrap();
    assert_eq!(f.tools.bounds, rect(280., 295.5, 38., 309.));
    assert_eq!(f.tools.count, 8);
    assert_eq!(f.zoom, rect(1036., 852., 116., 34.));
    assert_eq!(f.page, rect(280., 852., 85.88, 34.));
    assert_eq!(p.tabs, rect(550., 20., 332., 34.));
    assert_eq!(p.actions, rect(948., 20., 204., 34.));
    win.size = [1100., 680.];
    win.timeline = true;
    let p = win.place();
    let f = p.foot.unwrap();
    let strip = p.timeline.unwrap();
    assert_eq!(strip, rect(264., 386., 564., 240.));
    assert_eq!(p.actions, rect(691., 20., 121., 34.));
    assert!(p.actions.x >= p.tabs.end() + 16.);
    assert!(f.tools.bounds.y + f.tools.bounds.h <= strip.y - 16.);
    assert_eq!(f.tools.count, 7);
}

#[test]
fn wet_timeline_leaves_room_for_the_canvas() {
    let mut win = window([1440., 900.], Some(264.), Some((INSPECTOR, 272.)));
    win.wet = true;
    win.timeline = true;
    for (height, expected) in [(900., 278.), (800., 278.), (799., 240.), (480., 206.)] {
        win.size[1] = height;
        let p = win.place();
        let strip = p.timeline.unwrap();
        assert_eq!(strip.h, expected);
        assert_eq!(strip.y + p.insets[3], height);
        let tools = p.foot.unwrap().tools.bounds;
        assert!(tools.y + tools.h < strip.y);
    }
}

#[test]
fn compact_overflow_and_short_timeline() {
    let mut win = window([760., 480.], None, None);
    for timeline in [false, true] {
        win.timeline = timeline;
        let p = win.place();
        assert_eq!(p.right_panel, None);
        assert_eq!(p.left_width, 0.);
        assert_eq!(p.caption, rect(622., 0., 138., 40.));
        assert_eq!(p.corner, rect(12., 20., 68., 32.));
        assert_eq!(p.tabs, rect(148., 20., 332., 32.));
        assert_eq!(p.actions, rect(576., 20., 34., 32.));
        assert_eq!(p.overflow(), rect(382., 58., 228., 212.));
        assert_eq!(p.ask, Some(rect(160., 380., 440., 88.)));
        let f = p.foot.unwrap();
        assert_eq!(f.page, rect(12., 436., 85.88, 32.));
        assert_eq!(f.zoom, rect(640., 436., 108., 32.));
        if timeline {
            assert_eq!(p.timeline, Some(rect(12., 218., 736., 150.)));
            assert_eq!(f.tools.bounds, rect(12., 68., 34., 136.));
            assert_eq!(f.tools.count, 3);
            assert_eq!(p.insets, [46., 52., 12., 262.]);
        } else {
            assert_eq!(p.timeline, None);
            assert_eq!(f.tools.bounds, rect(12., 70., 34., 340.));
            assert_eq!(f.tools.count, 9);
            assert_eq!(p.insets, [46., 52., 12., 100.]);
        }
    }
    assert_eq!(
        place::show_controls([900., 600.], 252.),
        rect(324., 556., 252., 32.)
    );
}

#[test]
fn docked_expanded_and_small_browser() {
    let mut win = window([1440., 900.], Some(320.), Some((BROWSER, 480.)));
    let p = win.place();
    assert_eq!(p.right_panel, Some(rect(960., 0., 480., 900.)));
    assert_eq!(p.tabs, rect(336., 20., 332., 32.));
    assert_eq!(p.actions, rect(740., 20., 204., 32.));
    assert_eq!(p.ask, Some(rect(0., 788., 320., 112.)));
    let f = p.foot.unwrap();
    assert_eq!(f.tools.bounds, rect(336., 229., 34., 442.));
    assert_eq!(f.page, rect(336., 856., 85.88, 32.));
    assert_eq!(f.zoom, rect(836., 856., 108., 32.));
    win.expanded = true;
    win.timeline = true;
    let p = win.place();
    assert_eq!(p.right_panel, Some(rect(320., 64., 1120., 836.)));
    assert_eq!(p.actions, rect(1082., 20., 204., 32.));
    assert_eq!(p.tabs, rect(614., 20., 332., 32.));
    assert_eq!(p.ask, Some(rect(0., 788., 320., 112.)));
    assert_eq!((p.foot, p.timeline), (None, None));
    win.expanded = false;
    win.timeline = false;
    win.size = [760., 480.];
    let p = win.place();
    assert_eq!(p.left_width, 0.);
    assert_eq!(p.right_panel, Some(rect(380., 0., 380., 480.)));
    assert_eq!(p.tabs, rect(92., 20., 218., 32.));
    assert_eq!(p.actions, rect(330., 20., 34., 32.));
    assert_eq!(p.ask, Some(rect(58., 340., 306., 88.)));
    let f = p.foot.unwrap();
    assert_eq!(f.tools.bounds, rect(12., 70., 34., 340.));
    assert_eq!(f.page, rect(12., 436., 85.88, 32.));
    assert_eq!(f.zoom, rect(256., 436., 108., 32.));
    win.size = [1440., 900.];
    assert_eq!(
        (win.place().left_width, win.place().right_width),
        (320., 480.)
    );
}

#[test]
fn saved_widths_and_both_open_at_minimum() {
    let mut demo = window([1280., 820.], Some(264.), Some((INSPECTOR, 272.)));
    demo.tabs = 171.;
    assert_eq!(demo.place().tabs, rect(551., 20., 171., 32.));
    for (size, right, widths, tools) in [
        (
            [1280., 820.],
            (INSPECTOR, 304.),
            [320., 304.],
            rect(336., 189., 34., 442.),
        ),
        (
            [1280., 820.],
            (BROWSER, 480.),
            [320., 480.],
            rect(336., 189., 34., 442.),
        ),
        (
            [1024., 720.],
            (BROWSER, 480.),
            [320., 428.],
            rect(336., 139., 34., 442.),
        ),
        (
            [760., 480.],
            (INSPECTOR, 304.),
            [264., 220.],
            rect(280., 70., 34., 340.),
        ),
    ] {
        let p = window(size, Some(320.), Some(right)).place();
        assert_eq!([p.left_width, p.right_width], widths);
        assert_eq!(p.foot.unwrap().tools.bounds, tools);
    }
}

fn separate(a: Rect, b: Rect) -> bool {
    a.end() <= b.x || b.end() <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
}

#[tear_pbt::test]
fn nothing_overlaps(w: u16, h: u16, left: Option<u16>, kind: u8, saved: u16, pins: u8) {
    let size = [760. + f32::from(w % 1841), 480. + f32::from(h % 1200)];
    let right = match kind % 4 {
        0 => None,
        1 => Some((BROWSER, f32::from(saved % 1500))),
        2 => Some((INSPECTOR, f32::from(saved % 500))),
        _ => Some((354., 354.)),
    };
    let mut win = window(size, left.map(|n| f32::from(n % 600)), right);
    win.pins = usize::from(pins);
    win.tabs = 160. + f32::from(saved % 1200);
    win.page = 86. + f32::from(kind % 100);
    win.message += f32::from(pins % 3) * 40.;
    for expanded in [false, true] {
        if expanded && kind % 4 != 1 {
            continue;
        }
        win.expanded = expanded;
        for controls in [[0., 138.], [76., 0.], [0., 0.]] {
            win.controls = controls;
            for (timeline, conversation) in
                [(false, None), (true, None), (true, Some(f32::from(saved)))]
            {
                win.timeline = timeline;
                win.conversation = conversation;
                let p = win.place();
                let [w, h] = size;
                let mut bars = vec![p.corner, p.tabs, p.actions, p.caption];
                prop_assert!(p.corner.x >= controls[0]);
                prop_assert!(p.tabs.w >= 130.);
                if p.left_width > 0. {
                    prop_assert!(
                        p.left_width >= 264. && p.left_width <= p.left_most && p.left_most <= 480.
                    );
                    prop_assert!(p.corner.end() <= p.left_width);
                    prop_assert_eq!(p.ask.unwrap().w, p.left_width);
                } else {
                    prop_assert!(win.left.is_none() || w < 264. + 276. + win.right.unwrap().least);
                }
                if let Some(r) = win.right {
                    let panel = p.right_panel.unwrap();
                    prop_assert!(panel.x >= p.left_width && panel.w >= r.least);
                    prop_assert_eq!(panel.end(), w);
                    prop_assert_eq!(panel.y + panel.h, h);
                    prop_assert!(expanded || p.right_width <= p.right_most);
                    if expanded {
                        prop_assert_eq!(panel.x, p.left_width);
                    }
                }
                if let Some(f) = p.foot {
                    bars.extend([f.tools.bounds, f.page, f.zoom]);
                    prop_assert!(f.tools.count <= win.pins);
                    prop_assert_eq!(f.tools.bounds.h, 34. * (f.tools.count + 1) as f32);
                    prop_assert_eq!(f.tools.bounds.w, 34.);
                    prop_assert_eq!(f.zoom.w, 108.);
                    prop_assert!(f.page.w >= 85.);
                    let [l, t, r, b] = p.insets;
                    prop_assert!(w - l - r >= 210. && h - t - b > 0.);
                    let canvas = rect(l, t, w - l - r, h - t - b);
                    for bar in [
                        Some(f.page),
                        Some(f.zoom),
                        Some(f.tools.bounds),
                        p.timeline,
                        p.ask,
                    ]
                    .into_iter()
                    .flatten()
                    {
                        prop_assert!(separate(canvas, bar));
                    }
                } else {
                    prop_assert!(expanded && p.timeline.is_none());
                }
                bars.extend(p.ask);
                bars.extend(p.timeline);
                for (i, &a) in bars.iter().enumerate() {
                    prop_assert!(
                        a.x >= 0.
                            && a.y >= 0.
                            && a.w >= 0.
                            && a.h > 0.
                            && a.end() <= w
                            && a.y + a.h <= h
                    );
                    for &b in &bars[..i] {
                        prop_assert!(separate(a, b));
                    }
                    if a != p.corner && Some(a) != p.ask {
                        prop_assert!(a.x >= p.left_width);
                    }
                    if let Some(panel) = p.right_panel {
                        prop_assert!(a == p.caption || separate(a, panel));
                    }
                }
            }
        }
    }
}

#[tear_pbt::test]
fn every_number_is_one(w: u16, h: u16, bad: u8) {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.][usize::from(bad % 4)];
    for size in [[0.; 2], [f32::from(w), f32::from(h)]] {
        let mut win = window(size, Some(bad), Some((BROWSER, bad)));
        win.conversation = Some(bad);
        let p = win.place();
        let tools = p.foot.unwrap().tools.bounds;
        let ask = p.ask.unwrap();
        prop_assert!(
            p.insets
                .into_iter()
                .chain([
                    p.left_width,
                    p.left_most,
                    p.right_width,
                    p.right_most,
                    tools.x,
                    tools.y,
                    tools.h,
                    ask.x,
                    ask.w,
                    ask.y,
                    ask.h
                ])
                .all(f32::is_finite)
        );
        prop_assert!(p.card_heights(ask.w).into_iter().all(f32::is_finite));
    }
}
