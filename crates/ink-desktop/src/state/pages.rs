//! Page list state shared by navigation and the editor.

use rune::TextEdit;

/// A page dragged in the list.
pub struct Dragged(pub String);

pub struct Naming {
    pub page: String,
    /// The name and revision when typing began, so a rename by someone else conflicts.
    pub name: String,
    pub base: u64,
    pub edit: TextEdit,
}

#[derive(Default)]
pub struct Pages {
    pub naming: Option<Naming>,
    pub followed: Option<(u64, String)>,
    /// Where a dragged page would land: beside this page, and whether after it.
    pub drop: Option<(String, bool)>,
}
