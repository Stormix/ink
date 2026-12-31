//! Ink's distances and control sizes, in points. `export` publishes them to Ink UI as `ink/space`
//! and `ink/size`.
//!
//! Text in a panel or dialog starts `EDGE` from its edge. A row's highlight starts `ROW` from the
//! edge and pads its content by `ROW`, so its text is on the same line as the headings.
//!
//! Ink controls and their panels have square corners.

/// Between choices in one control, and between a title and its detail.
pub const HAIR: f32 = 2.;
/// Between small icon buttons.
pub const TIGHT: f32 = 4.;
/// Between an icon and its own label.
pub const LABEL: f32 = 6.;
/// Between controls, and around a row's content.
pub const ROW: f32 = 8.;
/// Between two columns of fields, and inside a field.
pub const FIELD: f32 = 12.;
/// From a panel's or dialog's edge to its content.
pub const EDGE: f32 = 16.;
/// Between groups that have no line between them.
pub const GROUP: f32 = 24.;

/// An icon button in a panel, and a button inside a line of text.
pub const MINI: f32 = 22.;
pub const SMALL: f32 = 24.;

pub fn mini_size(wet: bool) -> f32 {
    if wet { SMALL } else { MINI }
}

/// Buttons in dialogs, cards and toolbars.
pub const REGULAR: f32 = 28.;
/// Controls in the title bar.
pub const BAR: f32 = 32.;
/// Fields and buttons in panels.
pub const LARGE: f32 = 34.;
/// The main actions on Home and in setup.
pub const EXTRA_LARGE: f32 = 38.;

pub(super) fn action_sizes(wet: bool) -> (f32, f32) {
    if wet {
        (36., 40.)
    } else {
        (LARGE, EXTRA_LARGE)
    }
}

/// A question, or one or two fields.
pub const DIALOG_SMALL: f32 = 420.;
/// A form or a list.
pub const DIALOG_MEDIUM: f32 = 520.;
/// Settings, which has sections beside its rows.
pub const DIALOG_LARGE: f32 = 880.;
