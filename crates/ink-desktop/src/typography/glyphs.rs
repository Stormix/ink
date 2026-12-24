//! Type icons, on the same grid as `crate::icons`.

use rune::Icon;

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-type-", stringify!($name)),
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
    LEFT "M4 6H20M4 10H14M4 14H18M4 18H11"
    CENTER "M4 6H20M7 10H17M5 14H19M8.5 18H15.5"
    RIGHT "M4 6H20M10 10H20M6 14H20M13 18H20"
    JUSTIFY "M4 6H20M4 10H20M4 14H20M4 18H20"
    TOP "M4 4H20M12 20V8M8 12L12 8L16 12"
    MIDDLE "M4 12H20M12 3V8M9.5 5.5L12 8L14.5 5.5M12 21V16M9.5 18.5L12 16L14.5 18.5"
    BOTTOM "M4 20H20M12 4V16M8 12L12 16L16 12"
    ITALIC "M10 5H18M6 19H14M14 5L10 19"
    UNDERLINE "M7 4V11A5 5 0 0 0 17 11V4M5 20H19"
    STRIKE "M4 12H20M16.5 7.5C15.5 5.5 14 4.5 12 4.5C9.5 4.5 7.5 5.8 7.5 8M7.5 16C8.3 18.3 9.8 19.5 12 19.5C14.7 19.5 16.5 18.2 16.5 15.8"
    OPEN "M14 4H20V10M20 4L11 13M10 6H5V19H18V14"
}
