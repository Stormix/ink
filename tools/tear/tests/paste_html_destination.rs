#[path = "../../../crates/ink-desktop/src/paste_html/destination.rs"]
mod destination;

use destination::{Destination, fragment};
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn preview_requires_the_original_destination(tab: u64, revision: u64, home: bool, changes: u8) {
    let before = Destination {
        home,
        tab,
        revision,
        document: "board".into(),
        page: "selected-page".into(),
    };
    let mut now = before.clone();
    if changes & 1 != 0 {
        now.tab = tab.wrapping_add(1);
    }
    if changes & 2 != 0 {
        now.document = "replacement".into();
    }
    if changes & 4 != 0 {
        now.page = "another-page".into();
    }
    if changes & 8 != 0 {
        now.home = !home;
    }
    if changes & 16 != 0 {
        now.revision = revision.wrapping_add(1);
    }
    prop_assert_eq!(before.same_place(&now), changes & 15 == 0);
    prop_assert_eq!(
        before.current(&now),
        changes & 15 == 0 && (home || changes & 16 == 0)
    );
    let expected = if home {
        (ink_model::DEFAULT_PAGE, 0)
    } else {
        ("selected-page", revision)
    };
    prop_assert_eq!(before.address(), expected);
}

#[tear_pbt::test]
fn clipboard_distinguishes_markup_from_a_web_selection(n: u16) {
    let selected = format!("<span>{n}</span>");
    let highlight = format!("<pre>&lt;span&gt;{n}&lt;/span&gt;</pre>");
    let words = n.to_string();
    prop_assert_eq!(fragment(&selected, Some(&highlight)), selected.as_str());
    prop_assert_eq!(fragment(&words, Some(&selected)), selected.as_str());
    prop_assert_eq!(fragment(&words, None), words.as_str());
}
