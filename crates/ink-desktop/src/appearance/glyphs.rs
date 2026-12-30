//! Paint and effect icons, on the same grid as `crate::icons`.

use rune::Icon;

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("ink-paint-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

icons! {
    VARIABLE "M12 3L20 7.5V16.5L12 21L4 16.5V7.5Z"
    PICK "M4 20L5 16L13.5 7.5L16.5 10.5L8 19ZM12 6L18 12M15 9L18.2 5.8A2.1 2.1 0 0 0 15.2 2.8L12 6"
    HANDLES "M6 18L18 6M6 15.5A2.5 2.5 0 1 1 6 20.5A2.5 2.5 0 1 1 6 15.5M18 3.5A2.5 2.5 0 1 1 18 8.5A2.5 2.5 0 1 1 18 3.5"
    CROP "M7 2V17H22M2 7H17V22"
    SWAP "M4 8H19M15 4L19 8L15 12M20 16H5M9 12L5 16L9 20"
    TURN "M19 12A7 7 0 1 1 16.5 6.6M17 2.5V7H12.5"
    FORWARD "M12 20V5M6 11L12 5L18 11"
    BACKWARD "M12 4V19M6 13L12 19L18 13"
    COPY "M8 8H20V20H8ZM16 8V4H4V16H8"
    AIM "M12 5A7 7 0 1 1 12 19A7 7 0 1 1 12 5M12 2V7M12 17V22M2 12H7M17 12H22"
    SIDES "M4 4H20M20 8V16M4 20H20M4 8V16"
}
