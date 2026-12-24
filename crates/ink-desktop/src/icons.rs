//! Ink's own icons, drawn on a 24 unit grid with one stroke weight.

use rune::Icon;

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

icons! {
    PANEL_LEFT "M3 4H21V20H3ZM10 4V20"
    PANEL_RIGHT "M3 4H21V20H3ZM14 4V20"
    SELECT "M5 3L19 11L12.5 13L9.5 19.5Z"
    HAND "M8 12V6.5a1.5 1.5 0 0 1 3 0V11M11 10V4.5a1.5 1.5 0 0 1 3 0V11M14 10V6a1.5 1.5 0 0 1 3 0V13M17 9.5a1.5 1.5 0 0 1 3 0V15a6 6 0 0 1-6 6h-1.5a6 6 0 0 1-4.7-2.3L4.4 14.2a1.6 1.6 0 0 1 2.4-2.1L8 13.4"
    FRAME "M3 7H21M3 17H21M7 3V21M17 3V21"
    RECT "M4 5H20V19H4Z"
    ELLIPSE "M12 4A8 8 0 1 1 12 20A8 8 0 1 1 12 4Z"
    PEN "M4 20L6 13L15 4L20 9L11 18ZM4 20L10.5 13.5"
    TEXT "M5 8V4H19V8M12 4V20M8 20H16"
    IMAGE "M3 4H21V20H3ZM3 17L9 11L13 15L16 12L21 17M15.5 8H15.6"
    GROUP "M4 4H20V20H4ZM9 4V20M15 4V20"
    PATH "M4 18C4 8 20 16 20 6M2.5 18H5.5M18.5 6H21.5"
    COMPONENT "M12 3L16 7L12 11L8 7ZM12 13L16 17L12 21L8 17ZM7 8L11 12L7 16L3 12ZM17 8L21 12L17 16L13 12Z"
    INSTANCE "M12 3L21 12L12 21L3 12Z"
    EYE "M2 12C5 6.5 8.5 5 12 5S19 6.5 22 12C19 17.5 15.5 19 12 19S5 17.5 2 12ZM12 9A3 3 0 1 1 12 15A3 3 0 1 1 12 9Z"
    EYE_OFF "M3 10C6 14 9 15.5 12 15.5S18 14 21 10M5 13L3.5 15.5M19 13L20.5 15.5M10 15.5L9.5 18.5M14 15.5L14.5 18.5"
    LOCK "M5 11H19V20H5ZM8 11V8A4 4 0 0 1 16 8V11"
    UNLOCK "M5 11H19V20H5ZM8 11V8A4 4 0 0 1 15.5 6"
    UNDO "M9 5L3 11L9 17M3 11H15Q21 11 21 17V19"
    REDO "M15 5L21 11L15 17M21 11H9Q3 11 3 17V19"
    AGENT "M3 5L10 12L3 19M13 18H21"
    CHEVRON_DOWN "M6 9L12 15L18 9"
    CHEVRON_RIGHT "M9 6L15 12L9 18"
    PLUS "M12 5V19M5 12H19"
    MINUS "M5 12H19"
    CLOSE "M6 6L18 18M18 6L6 18"
    ALIGN_LEFT "M4 3V21M8 7H20V11H8ZM8 14H15V18H8Z"
    ALIGN_CENTER_X "M12 3V21M5 7H19V11H5ZM8 14H16V18H8Z"
    ALIGN_RIGHT "M20 3V21M4 7H16V11H4ZM9 14H16V18H9Z"
    ALIGN_TOP "M3 4H21M7 8V20H11V8ZM14 8V15H18V8Z"
    ALIGN_CENTER_Y "M3 12H21M7 5V19H11V5ZM14 8V16H18V8Z"
    ALIGN_BOTTOM "M3 20H21M7 4V16H11V4ZM14 9V16H18V9Z"
    UNION "M4 4H15V9H20V20H9V15H4Z"
    SUBTRACT "M4 4H15V9H9V15H4ZM12 20H20V12"
    INTERSECT "M9 9H15V15H9ZM4 15V4H15M20 9V20H9"
    EXCLUDE "M4 4H15V9H20V20H9V15H4ZM9 9H15V15H9Z"
    LAYOUT_NONE "M4 4H11V10H4ZM13 13H20V20H13Z"
    LAYOUT_ROW "M4 5H9V19H4ZM15 5H20V19H15Z"
    LAYOUT_COLUMN "M5 4H19V9H5ZM5 15H19V20H5Z"
    CORNER "M4 19L12 5L20 19"
    SMOOTH "M3 18C7 4 17 4 21 18M7 6H17"
    OPEN_PATH "M8 5A8 8 0 1 0 16 5"
    CLOSED_PATH "M12 4A8 8 0 1 1 12 20A8 8 0 1 1 12 4Z"
    TRASH "M4 7H20M9 7V4H15V7M6 7L7 20H17L18 7"
    SAMPLE "M4 4H20V20H4ZM10 8.5V15.5L16 12Z"
    IMPORT "M12 3V15M7 10L12 15L17 10M4 20H20"
}

// Ink’s mark is a cursor tipped with a small copy of itself. Its two parts share one square, so
// that each has a colour of its own. `brand::mark` puts them together.

/// The cursor, above 28 px.
pub static MARK_BODY: Icon = Icon {
    name: "ink-mark-body",
    view: 100.0,
    body: r#"<path fill="currentColor" d="M29.50 30.62A1.67 1.67 0 0 1 30.62 29.50L52.82 22.81A1.67 1.67 0 0 1 53.96 22.87L97.00 41.23A3.35 3.35 0 0 1 96.66 47.51L60.51 58.41A3.14 3.14 0 0 0 58.41 60.51L47.51 96.66A3.35 3.35 0 0 1 41.23 97.00L22.87 53.96A1.67 1.67 0 0 1 22.81 52.82Z"/>"#,
};

/// The tip, above 28 px.
pub static MARK_TIP: Icon = Icon {
    name: "ink-mark-tip",
    view: 100.0,
    body: r#"<path fill="currentColor" d="M3.00 7.40A3.35 3.35 0 0 1 7.40 3.00L44.94 19.02A1.46 1.46 0 0 1 44.78 21.77L27.74 26.90A1.26 1.26 0 0 0 26.90 27.74L21.77 44.78A1.46 1.46 0 0 1 19.02 44.94Z"/>"#,
};

/// The cursor, up to 28 px.
pub static MARK_BODY_SMALL: Icon = Icon {
    name: "ink-mark-body-small",
    view: 100.0,
    body: r#"<path fill="currentColor" d="M34.97 36.09A1.67 1.67 0 0 1 36.09 34.97L62.61 26.98A1.67 1.67 0 0 1 63.75 27.04L97.00 41.23A3.35 3.35 0 0 1 96.66 47.51L60.51 58.41A3.14 3.14 0 0 0 58.41 60.51L47.51 96.66A3.35 3.35 0 0 1 41.23 97.00L27.04 63.75A1.67 1.67 0 0 1 26.98 62.61Z"/>"#,
};

/// The tip, up to 28 px.
pub static MARK_TIP_SMALL: Icon = Icon {
    name: "ink-mark-tip-small",
    view: 100.0,
    body: r#"<path fill="currentColor" d="M3.00 7.40A3.35 3.35 0 0 1 7.40 3.00L51.54 21.84A1.46 1.46 0 0 1 51.39 24.59L31.44 30.60A1.26 1.26 0 0 0 30.60 31.44L24.59 51.39A1.46 1.46 0 0 1 21.84 51.54Z"/>"#,
};

/// The whole mark in one colour, up to 28 px.
pub static MARK_SMALL: Icon = Icon {
    name: "ink-mark-small",
    view: 100.0,
    body: r#"<path fill="currentColor" d="M3.00 7.40A3.35 3.35 0 0 1 7.40 3.00L51.54 21.84A1.46 1.46 0 0 1 51.39 24.59L31.44 30.60A1.26 1.26 0 0 0 30.60 31.44L24.59 51.39A1.46 1.46 0 0 1 21.84 51.54Z"/><path fill="currentColor" d="M34.97 36.09A1.67 1.67 0 0 1 36.09 34.97L62.61 26.98A1.67 1.67 0 0 1 63.75 27.04L97.00 41.23A3.35 3.35 0 0 1 96.66 47.51L60.51 58.41A3.14 3.14 0 0 0 58.41 60.51L47.51 96.66A3.35 3.35 0 0 1 41.23 97.00L27.04 63.75A1.67 1.67 0 0 1 26.98 62.61Z"/>"#,
};

/// Goes behind the small mark, to outline it.
pub static MARK_EDGE_SMALL: Icon = Icon {
    name: "ink-mark-edge-small",
    view: 100.0,
    body: r#"<path fill="currentColor" stroke="currentColor" stroke-width="8" stroke-linejoin="round" d="M3.00 7.40A3.35 3.35 0 0 1 7.40 3.00L51.54 21.84A1.46 1.46 0 0 1 51.39 24.59L31.44 30.60A1.26 1.26 0 0 0 30.60 31.44L24.59 51.39A1.46 1.46 0 0 1 21.84 51.54Z"/><path fill="currentColor" stroke="currentColor" stroke-width="8" stroke-linejoin="round" d="M34.97 36.09A1.67 1.67 0 0 1 36.09 34.97L62.61 26.98A1.67 1.67 0 0 1 63.75 27.04L97.00 41.23A3.35 3.35 0 0 1 96.66 47.51L60.51 58.41A3.14 3.14 0 0 0 58.41 60.51L47.51 96.66A3.35 3.35 0 0 1 41.23 97.00L27.04 63.75A1.67 1.67 0 0 1 26.98 62.61Z"/>"#,
};
