#[path = "../../../crates/ink-desktop/src/geometry.rs"]
#[allow(dead_code)]
mod geometry;
#[path = "../../../crates/ink-desktop/src/canvas/measure.rs"]
mod measure;
#[path = "../../../crates/ink-desktop/src/canvas/selection.rs"]
mod selection;

use geometry::{Transform, View, point};
use ink_model::Rect;
use selection::{Grip, Handles};
use tear_pbt::prelude::*;

#[test]
fn selected_box_on_the_canvas_sheet() {
    let area = Rect {
        x: 380.,
        y: 205.,
        width: 170.,
        height: 124.,
    };
    let handles = Handles::new(View::new([0., 0.]), Transform::IDENTITY, area);
    assert_eq!(
        handles.brackets(),
        [
            [[387., 200.], [375., 200.], [375., 212.]],
            [[543., 200.], [555., 200.], [555., 212.]],
            [[543., 334.], [555., 334.], [555., 322.]],
            [[387., 334.], [375., 334.], [375., 322.]],
        ]
    );
    assert_eq!(handles.hit([380., 205.]), Some(Grip::Resize([-1., -1.])));
    assert_eq!(handles.hit([394., 219.]), None); // Radius handle
    assert_eq!(handles.hit([465., 267.]), None);
    assert_eq!(handles.hit([392., 202.]), Some(Grip::Resize([0., -1.])));
    assert_eq!(handles.hit([556., 267.]), Some(Grip::Resize([1., 0.])));
    assert_eq!(handles.hit([361., 186.]), None);
}

#[tear_pbt::test]
fn both_arms_and_their_casing_resize_the_drawn_corner(
    width: u8,
    height: u8,
    angle: i16,
    flip_x: bool,
    flip_y: bool,
    zoom: u8,
) {
    let area = Rect {
        width: width.into(),
        height: height.into(),
        ..Rect::default()
    };
    let axes = Transform::mirror(area, [flip_x, flip_y])
        .then(Transform::place(area, f32::from(angle % 360)))
        .shifted(point(-32., 25.));
    let mut view = View::new([760., 480.]);
    view.camera.zoom = [0.02, 0.5, 1., 1.2, 8., 64.][usize::from(zoom % 6)];
    view.snapped = true;
    view.density = 1.25;
    let handles = Handles::new(view, axes, area);
    let directions = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
    for ([a, elbow, b], [x, y]) in handles.brackets().into_iter().zip(directions) {
        let corner = point((x + 1.) * area.width / 2., (y + 1.) * area.height / 2.);
        let screen = view.to_screen(axes.apply(corner));
        let outside = |d: f32| {
            let offset = axes.turn(point(x * d, y * d));
            [screen[0] + offset.x, screen[1] + offset.y]
        };
        let [u, v] = outside(5.);
        prop_assert!((elbow[0] - u).abs() < 0.01 && (elbow[1] - v).abs() < 0.01);
        prop_assert_eq!(handles.hit(outside(7.)), Some(Grip::Bracket([x, y])));
        prop_assert_eq!(handles.hit(outside(11.)), Some(Grip::Rotate));
        for tip in [a, b] {
            let [dx, dy] = [tip[0] - elbow[0], tip[1] - elbow[1]];
            let length = dx.hypot(dy);
            prop_assert!((2.99..=12.01).contains(&length));
            for step in 0..=12 {
                let t = step as f32 / 12.;
                for off in [-2., 0., 2.] {
                    let at = [
                        elbow[0] + t * dx - off * dy / length,
                        elbow[1] + t * dy + off * dx / length,
                    ];
                    prop_assert_eq!(handles.hit(at), Some(Grip::Bracket([x, y])));
                }
            }
        }
    }
}

#[test]
fn small_layers_can_still_move_and_resize_on_each_axis() {
    for side in [0.25, 1., 4., 8., 12., 23., 24., 100.] {
        let area = Rect {
            width: side,
            height: side,
            ..Rect::default()
        };
        let handles = Handles::new(View::new([0., 0.]), Transform::IDENTITY, area);
        let mid = side / 2.;
        assert_eq!(handles.hit([mid, mid]), None);
        assert_eq!(handles.hit([mid, 0.]), Some(Grip::Resize([0., -1.])));
        assert_eq!(handles.hit([mid, side]), Some(Grip::Resize([0., 1.])));
        assert_eq!(handles.hit([0., mid]), Some(Grip::Resize([-1., 0.])));
        assert_eq!(handles.hit([side, mid]), Some(Grip::Resize([1., 0.])));
    }
}

#[test]
fn poster_gap_and_parent_insets_are_in_document_units() {
    let card = Rect {
        x: 450.,
        y: 40.,
        width: 300.,
        height: 460.,
    };
    let poster = Rect {
        x: 265.,
        y: 40.,
        width: 160.,
        height: 240.,
    };
    let gap = vec![(point(425., 160.), point(450., 160.))];
    assert_eq!(measure::distances(card, poster), gap);
    assert_eq!(measure::distances(poster, card), gap);
    let child = Rect {
        x: 470.,
        y: 60.,
        width: 260.,
        height: 420.,
    };
    let insets = measure::distances(child, card);
    assert_eq!(insets.len(), 4);
    assert!(
        insets
            .iter()
            .all(|(a, b)| geometry::distance(*a, *b) == 20.)
    );
    assert!(measure::distances(card, card).is_empty());
}

#[tear_pbt::test]
fn measurements_join_edges_without_negative_lengths(x: i16, y: i16, w: u16, h: u16) {
    let a = Rect {
        x: -250.,
        y: -70.,
        width: 500.,
        height: 140.,
    };
    let b = Rect {
        x: x.into(),
        y: y.into(),
        width: w.into(),
        height: h.into(),
    };
    let edge = |r: Rect, p: ink_model::Point| {
        p.x == r.x || p.x == r.x + r.width || p.y == r.y || p.y == r.y + r.height
    };
    for (from, to) in measure::distances(a, b) {
        prop_assert!((from.x == to.x && from.y < to.y) || (from.y == to.y && from.x < to.x));
        prop_assert!((edge(a, from) && edge(b, to)) || (edge(b, from) && edge(a, to)));
    }
}

#[tear_pbt::test]
fn ruler_major_ticks_stay_on_the_grid(pan: i16, width: u16) {
    let origin = f32::from(pan);
    let end = 760. + f32::from(width % 3840);
    for zoom in [0.02, 0.5, 1., 1.2, 8., 64.] {
        let step = measure::interval(zoom);
        let pitch = step * zoom;
        prop_assert!((64.0..=160.).contains(&pitch));
        let mut count = 0;
        for (pos, value, minor) in measure::ticks(origin, zoom, 0., end) {
            prop_assert!((0. ..=end).contains(&pos));
            prop_assert!((origin + zoom * value - pos).abs() < 0.01);
            if minor == 0 {
                prop_assert_eq!(value.rem_euclid(step), 0.);
                count += 1;
            }
        }
        prop_assert!((count as f32 - end / pitch).abs() <= 1.);
    }
}
