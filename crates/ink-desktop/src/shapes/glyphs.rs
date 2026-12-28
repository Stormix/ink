//! Icons only these controls use, on the same grid as `icons.rs`.

use rune::Icon;

macro_rules! glyphs {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-shapes-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

glyphs! {
    CORNERS "M4 9V7A3 3 0 0 1 7 4H9M15 4H20V9M20 15V17A3 3 0 0 1 17 20H15M9 20H4V15"
    WHOLE "M12 4A8 8 0 1 1 12 20A8 8 0 1 1 12 4Z"
    SLICE "M12 12V4A8 8 0 1 0 20 12Z"
    RING "M12 4A8 8 0 1 1 12 20A8 8 0 1 1 12 4ZM12 9A3 3 0 1 1 12 15A3 3 0 1 1 12 9Z"
    ARC "M4 15A8 8 0 0 1 20 15"
    NON_ZERO "M4 4H20V20H4Z"
    EVEN_ODD "M4 4H20V20H4ZM9 9H15V15H9Z"
    CUT "M6 4L17 17M18 4L7 17M5 20A2 2 0 1 1 5 16A2 2 0 1 1 5 20ZM19 20A2 2 0 1 1 19 16A2 2 0 1 1 19 20Z"
    JOIN "M3 12H8M16 12H21M10 9.5V14.5M14 9.5V14.5M10 12H14"
    COPY "M8 8H20V20H8ZM16 8V4H4V16H8"
    STRAIGHT "M5 19L19 5M3 19H7M17 5H21"
    TEXT_STRAIGHT "M4 18H20M8.5 6H15.5M12 6V14"
    TEXT_CURVE "M4 19A8.5 8.5 0 0 1 20 19M9 4H15M12 4V9.5"
    TEXT_CIRCLE "M12 10A5.5 5.5 0 1 1 12 21A5.5 5.5 0 1 1 12 10ZM9 3H15M12 3V7"
}
