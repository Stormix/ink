//! Icons only the settings windows and panel headers use, on the same grid as `icons.rs`.

use rune::Icon;

macro_rules! glyphs {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-settings-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

glyphs! {
    SEARCH "M10.5 4A6.5 6.5 0 1 1 10.5 17A6.5 6.5 0 1 1 10.5 4ZM15.5 15.5L20 20"
    UP "M6 15L12 9L18 15"
    DOWN "M6 9L12 15L18 9"
    COMPACT "M4 5H20M4 10H20M8 19L12 15L16 19"
    EXPAND "M4 5H20M4 10H20M8 15L12 19L16 15"
    POLYGON "M12 3L20.5 9.5L17.3 19.5H6.7L3.5 9.5Z"
    NOTE "M4 4H20V14L14 20H4ZM20 14H14V20"
    ICONS "M8 4L12 11H4ZM16.5 4A3.5 3.5 0 1 1 16.5 11A3.5 3.5 0 1 1 16.5 4ZM4.5 14H11V20.5H4.5ZM16.5 13.5L20.5 17.3L16.5 21L12.5 17.3Z"
}
