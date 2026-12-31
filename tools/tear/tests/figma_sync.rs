//! Layers sent by the Ink plugin in Figma.

use ink_model::{Direction, Document, Kind, Node, Sizing};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn layer(id: &str, kind: &str, at: [f64; 2], size: [f64; 2], more: Value) -> Value {
    let mut layer = json!({
        "id": id, "name": id, "type": kind,
        "absoluteTransform": [[1, 0, at[0]], [0, 1, at[1]]],
        "width": size[0], "height": size[1],
    });
    let fields = layer.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    layer
}

fn sync(layers: Value) -> Result<(Document, Vec<String>), String> {
    let sent = json!({"version": 1, "file": "Site", "page": "Home", "layers": layers});
    ink_pen::figma::live::import(sent.to_string().as_bytes())
}

fn node<'a>(document: &'a Document, id: &str) -> &'a Node {
    &document.nodes[id]
}

/// Figma reports where layers are on the page. Ink needs them within their parent, and a group
/// has to start at its content.
#[tear_pbt::test]
fn layers_stay_where_figma_had_them(
    frame: (i16, i16),
    inside: (i8, i8),
    sizes: [(u8, u8); 2],
    apart: (u8, u8),
) {
    let (x, y) = (f64::from(frame.0), f64::from(frame.1));
    let first = [x + f64::from(inside.0), y + f64::from(inside.1)];
    let second = [first[0] + f64::from(apart.0), first[1] + f64::from(apart.1)];
    let size = |(w, h): (u8, u8)| [f64::from(w) + 1., f64::from(h) + 1.];
    let [a, b] = sizes.map(size);
    let whole = [
        (first[0] + a[0]).max(second[0] + b[0]) - first[0],
        (first[1] + a[1]).max(second[1] + b[1]) - first[1],
    ];
    let group = layer(
        "2:1",
        "GROUP",
        first,
        whole,
        json!({"children": [
            layer("2:2", "RECTANGLE", first, a, json!({})),
            layer("2:3", "ELLIPSE", second, b, json!({})),
        ]}),
    );
    let layers = json!([layer(
        "1:1",
        "FRAME",
        [x, y],
        [400., 400.],
        json!({"children": [group]})
    )]);
    let (document, notes) = sync(layers.clone()).unwrap();

    prop_assert!(notes.is_empty());
    let mut at = [0., 0.];
    for id in ["fig-1-1", "fig-2-1", "fig-2-3"] {
        at[0] += node(&document, id).x;
        at[1] += node(&document, id).y;
    }
    prop_assert_eq!(at.map(f64::from), second);
    prop_assert_eq!(node(&document, "fig-2-1").kind, Kind::Group);
    prop_assert_eq!(sync(layers).unwrap().0.nodes, document.nodes);
}

#[test]
fn wrapping_rows_and_limits_are_kept() {
    let child = layer(
        "1:2",
        "RECTANGLE",
        [10., 10.],
        [50., 20.],
        json!({
            "layoutSizingHorizontal": "FILL", "layoutSizingVertical": "FIXED", "minWidth": 40, "maxWidth": 90,
        }),
    );
    let row = layer(
        "1:1",
        "FRAME",
        [0., 0.],
        [200., 40.],
        json!({
            "layoutMode": "HORIZONTAL", "layoutWrap": "WRAP", "itemSpacing": 8, "counterAxisSpacing": 4,
            "padding": [10, 11, 12, 13], "layoutSizingHorizontal": "FIXED", "layoutSizingVertical": "HUG",
            "children": [child],
        }),
    );
    let (document, _) = sync(json!([row])).unwrap();
    let (row, child) = (node(&document, "fig-1-1"), node(&document, "fig-1-2"));
    assert_eq!(row.layout.direction, Direction::Row);
    assert!(row.layout.wrap);
    assert_eq!((row.layout.gap, row.layout.line_gap), (8., Some(4.)));
    assert_eq!(row.layout.padding, [10., 11., 12., 13.]);
    assert_eq!(
        (row.width_mode, row.height_mode),
        (Sizing::Fixed, Sizing::Fit)
    );
    assert_eq!(
        (child.width_mode, child.height_mode),
        (Sizing::Fill, Sizing::Fixed)
    );
    assert_eq!(
        (child.flow.min_width, child.flow.max_width),
        (Some(40.), Some(90.))
    );
}

#[test]
fn a_grid_with_an_empty_cell_keeps_its_positions() {
    let grid = |cells: [[u16; 4]; 2]| {
        let children: Vec<Value> = cells
            .iter()
            .enumerate()
            .map(|(i, place)| {
                let id = format!("1:{}", i + 2);
                layer(
                    &id,
                    "RECTANGLE",
                    [0., 0.],
                    [10., 10.],
                    json!({"gridPlace": place}),
                )
            })
            .collect();
        let grid = json!({"rowGap": 2, "columnGap": 3, "columns": 2, "evenColumns": true});
        let more = json!({"layoutMode": "GRID", "grid": grid, "children": children});
        let (document, _) =
            sync(json!([layer("1:1", "FRAME", [0., 0.], [90., 90.], more)])).unwrap();
        node(&document, "fig-1-1").layout.direction
    };
    assert_eq!(grid([[0, 0, 1, 1], [0, 1, 1, 1]]), Direction::Grid);
    assert_eq!(grid([[0, 0, 1, 1], [1, 1, 1, 1]]), Direction::Free);
}

#[test]
fn styled_words_and_nested_lists_are_kept() {
    let part = |characters: &str, more: Value| {
        let mut part = json!({
            "characters": characters, "fontFamily": "Inter", "fontStyle": "Regular", "fontWeight": 400,
            "fontSize": 16, "fills": [{"type": "SOLID", "color": {"r": 0, "g": 0, "b": 0}}],
        });
        part.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        part
    };
    let item = |level: u8| json!({"list": "ORDERED", "indentation": level});
    let segments = json!([
        part("One 😀\n", item(1)),
        part("Inner\n", item(2)),
        part("Two\n", item(1)),
        part(
            "red",
            json!({"fills": [{"type": "SOLID", "color": {"r": 1, "g": 0, "b": 0}}]})
        ),
    ]);
    let text = layer(
        "1:1",
        "TEXT",
        [0., 0.],
        [90., 90.],
        json!({"text": {"segments": segments}}),
    );
    let (document, _) = sync(json!([text])).unwrap();
    let text = node(&document, "fig-1-1");
    assert_eq!(text.text, "One 😀\nInner\nTwo\nred");
    let lists: Vec<_> = text
        .typography
        .lists
        .iter()
        .map(|l| (l.start, l.end, l.level))
        .collect();
    assert_eq!(lists, [(0, Some(17), 0), (7, Some(13), 1)]);
    let [span] = &text.typography.spans[..] else {
        panic!("one word has a color of its own");
    };
    assert_eq!(
        (span.start, span.end, span.color.as_deref()),
        (17, 20, Some("#FF0000"))
    );
    assert_eq!((span.font_size, span.font_weight), (None, None));
}

#[test]
fn missing_fonts_and_images_are_named_in_the_import_report() {
    let text = layer(
        "1:1",
        "TEXT",
        [0., 0.],
        [90., 20.],
        json!({"text": {"segments": [{
            "characters": "Hello", "fontFamily": "Ink Missing Family 41739", "fontSize": 16
        }]}}),
    );
    let photo = layer(
        "1:2",
        "RECTANGLE",
        [0., 20.],
        [90., 90.],
        json!({"name": "Portrait", "fills": [{"type": "IMAGE", "imageHash": null}]}),
    );
    let (document, notes) = sync(json!([text, photo])).unwrap();
    assert_eq!(node(&document, "fig-1-1").text, "Hello");
    assert!(
        notes
            .iter()
            .any(|note| note.contains("Ink Missing Family 41739"))
    );
    assert!(notes.iter().any(|note| note.contains("Portrait")));
}

#[test]
fn only_lines_lose_their_fill() {
    let path = |id: &str, rule: &str| {
        let path = json!([{"windingRule": rule, "data": "M 0 0 L 40 0 L 40 30"}]);
        let fill = json!([{"type": "SOLID", "color": {"r": 1, "g": 0, "b": 0}}]);
        let more = json!({"paths": path, "fills": fill});
        layer(id, "VECTOR", [0., 0.], [40., 30.], more)
    };
    let layers = json!([path("1:1", "NONZERO"), path("1:2", "NONE")]);
    let (document, _) = sync(layers).unwrap();
    let [area, line] = ["fig-1-1", "fig-1-2"].map(|id| json!(node(&document, id)).to_string());
    assert!(area.contains("#FF0000"));
    assert!(!line.contains("#FF0000"));
}

#[test]
fn unusable_syncs_are_refused() {
    assert!(ink_pen::figma::live::import(b"nonsense").is_err());
    assert!(
        ink_pen::figma::live::import(br#"{"version": 2}"#)
            .unwrap_err()
            .contains("versions")
    );
    assert!(sync(json!([])).is_err());
    let twin = || layer("1:1", "RECTANGLE", [0., 0.], [9., 9.], json!({}));
    assert!(sync(json!([twin(), twin()])).is_err());
}
