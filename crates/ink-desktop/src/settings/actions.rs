//! Every command, once. The palette, the shortcut reference and key presses all read this list.
//!
//! Another module joins by adding its own `ACTIONS` to `SOURCES`.

use std::sync::Arc;

use ink_model::{Kind, Point};
use rune::{Chord, ChordMod, Key, KeyEvent, Tx};
use rune_kit::MenuItem;

use super::{
    Panel, Section, change, open, prefs,
    prefs::{Keymap, Overrides, Prefs, Theme},
    t,
};
use crate::{
    canvas::{self, set_tool},
    canvas_tools as tools, chrome,
    edit::{self, Edge, Order},
    files,
    inspector::spacing::{self, Axis},
    keys,
    state::{Ink, LeftTab, Tool, is_virtual},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    File,
    Tabs,
    Pages,
    Edit,
    Selection,
    Arrange,
    Tools,
    Text,
    Components,
    Canvas,
    Slides,
    Prototype,
    Agents,
    Settings,
}

impl Group {
    pub const ALL: [Self; 14] = [
        Self::File,
        Self::Tabs,
        Self::Pages,
        Self::Edit,
        Self::Selection,
        Self::Arrange,
        Self::Tools,
        Self::Text,
        Self::Components,
        Self::Canvas,
        Self::Slides,
        Self::Prototype,
        Self::Agents,
        Self::Settings,
    ];

    pub fn title(self) -> &'static str {
        t(match self {
            Self::File => "File",
            Self::Tabs => "Tabs",
            Self::Pages => "Pages",
            Self::Edit => "Edit",
            Self::Selection => "Selection",
            Self::Arrange => "Arrange",
            Self::Tools => "Tools",
            Self::Text => "Text",
            Self::Components => "Components",
            Self::Canvas => "Canvas",
            Self::Slides => "Slides",
            Self::Prototype => "Prototype",
            Self::Agents => "Agents",
            Self::Settings => "Settings",
        })
    }
}

#[derive(Clone, Copy)]
pub struct Action {
    pub id: &'static str,
    pub title: &'static str,
    pub group: Group,
    /// Shortcuts separated by spaces, such as `Ctrl+Shift+Z Ctrl+Y`. A leading `~` marks keys
    /// that depend on what is being done and are handled where that happens.
    pub keys: &'static str,
    /// Other words people search for.
    pub words: &'static str,
    /// Why it can’t be used now.
    pub ready: fn(&Ink) -> Result<(), &'static str>,
    pub run: fn(&mut Ink, &mut Tx),
}

impl Action {
    pub(super) fn preset_keys(&self, preset: Keymap) -> &'static str {
        use Keymap::*;
        match (preset, self.id) {
            (Figma, "tool-frame") => "F A",
            (Figma, "place-image") => "Ctrl+Shift+K",
            (Figma, "use-as-mask") => "Ctrl+Alt+M",
            (Figma, "zoom-actual") => "Shift+0 Ctrl+0",
            (Figma, "rulers") => "Shift+R",
            (Figma, "turn-right") => "Ctrl+Alt+Shift+R",
            (Figma, "palette") => "Ctrl+K Ctrl+P Ctrl+Shift+P",

            (Illustrator, "tool-frame") => "Shift+O",
            (Illustrator, "tool-rectangle") => "M",
            (Illustrator, "tool-ellipse") => "L",
            (Illustrator, "tool-line") => "",
            (Illustrator, "tool-scale") => "S",
            (Illustrator, "place-image") => "Ctrl+Shift+P",
            (Illustrator, "palette") => "Ctrl+P Ctrl+K",
            (Photoshop, "tool-rectangle") => "U",
            (Photoshop, "duplicate") => "Ctrl+J Ctrl+D",
            (Illustrator | Photoshop, "fit-all") => "Ctrl+0 Shift+1",
            // Command + number and Command + Shift + bracket switch tabs on macOS.
            (Illustrator | Photoshop, "zoom-actual") if MAC => "Ctrl+Alt+0 0",
            (Illustrator | Photoshop, "zoom-actual") => "Ctrl+1",
            (Illustrator | Photoshop, "front") if !MAC => "Ctrl+Shift+] ]",
            (Illustrator | Photoshop, "back") if !MAC => "Ctrl+Shift+[ [",
            (Illustrator | Photoshop, "tab-next") if !MAC => "Ctrl+Tab",
            (Illustrator | Photoshop, "tab-previous") if !MAC => "Ctrl+Shift+Tab",
            (Illustrator | Photoshop, "rulers") => "Ctrl+R",

            (Pencil, "tool-frame") => "A F",
            (Pencil, "palette") => "Ctrl+P Ctrl+Shift+P",
            (Pencil, "show-chat") => "Ctrl+K Alt+4",
            (Pencil, "detach") => "Ctrl+Alt+X Ctrl+Alt+B",
            (Pencil, "pixel-grid") => "Ctrl+' Shift+'",
            (Pencil, "snap-pixels") => "Ctrl+Shift+'",
            _ => self.keys,
        }
    }

    pub(super) fn editable(&self) -> bool {
        !self.keys.contains('~')
    }

    pub(super) fn custom<'a>(&self, p: &'a Prefs) -> Option<&'a str> {
        let keys = p.overrides.get(p.keymap.name())?.get(self.id)?;
        self.editable().then_some(keys)
    }

    pub(super) fn bindings<'a>(&self, p: &'a Prefs) -> &'a str {
        self.custom(p).unwrap_or_else(|| self.preset_keys(p.keymap))
    }

    pub fn binding(id: &str) -> String {
        Self::find(id).and_then(Self::shortcut).unwrap_or_default()
    }

    /// The shortcut to show, without the mark for contextual keys.
    pub fn shortcut(&self) -> Option<String> {
        let p = prefs();
        let first = self.bindings(&p).split_whitespace().next()?;
        Some(first.trim_start_matches('~').to_owned())
    }

    pub fn find(id: &str) -> Option<&'static Self> {
        all().find(|action| action.id == id)
    }

    /// The keys to show in a tooltip.
    pub fn caps(&self) -> Vec<String> {
        self.shortcut()
            .map(|keys| caps(&keys).into_iter().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// Runs the command, or says why it can’t run.
    pub fn perform(&'static self, s: &mut Ink, tx: &mut Tx) {
        perform(s, self, tx);
    }

    /// The command in a menu, under another name when the menu can be more exact.
    pub fn menu_item(&'static self, title: &str) -> MenuItem {
        let item = MenuItem::new(t(title)).on_select_tx(move |s: &mut Ink, tx| {
            s.open = None;
            perform(s, self, tx);
        });
        Self::hint(item, self.id)
    }

    pub fn hint(item: MenuItem, id: &str) -> MenuItem {
        match Self::find(id).and_then(Self::shortcut) {
            Some(keys) => item.shortcut(shortcut_label(keys)),
            None => item,
        }
    }
}

/// Checks for `Action::ready`.
pub mod ready {
    use super::*;

    pub type Ready = Result<(), &'static str>;

    pub fn always(_: &Ink) -> Ready {
        Ok(())
    }

    pub fn updates(_: &Ink) -> Ready {
        crate::updates::ready()
    }

    pub fn document(s: &Ink) -> Ready {
        if s.at_home {
            return Err("Open a design first");
        }
        Ok(())
    }

    pub fn selection(s: &Ink) -> Ready {
        document(s)?;
        if s.selection.is_empty() {
            return Err("Select a layer first");
        }
        Ok(())
    }

    pub fn single(s: &Ink) -> Ready {
        selection(s)?;
        if s.selection.len() > 1 {
            return Err("Select just one layer");
        }
        Ok(())
    }

    pub fn browser_frame(s: &Ink) -> Ready {
        single(s)?;
        if crate::browser::frame(s).is_some() {
            Ok(())
        } else {
            Err("Select a frame first")
        }
    }

    pub fn several(s: &Ink) -> Ready {
        selection(s)?;
        if s.selection.len() < 2 {
            return Err("Select two or more layers");
        }
        Ok(())
    }

    pub fn mask(s: &Ink) -> Ready {
        selection(s)?;
        if !crate::appearance::can_mask(s) {
            return Err("Select one layer in a frame or group with other layers to mask");
        }
        Ok(())
    }

    pub fn combine(s: &Ink) -> Ready {
        several(s)?;
        structural(s)?;
        let shown = s.shown();
        let mut nodes = s.selection.iter().filter_map(|id| shown.node(id));
        if nodes.any(|node| node.check_operand().is_err())
            || s.selection.iter().any(|id| shown.is_instance(id))
        {
            return Err("Only shapes, paths, empty frames and boolean groups can be combined");
        }
        Ok(())
    }

    /// Layers in an instance can be restyled but not moved around.
    pub fn structural(s: &Ink) -> Ready {
        selection(s)?;
        if s.selection.iter().any(|id| is_virtual(id)) {
            return Err("Layers inside an instance can’t be rearranged");
        }
        Ok(())
    }

    fn has(s: &Ink, kind: Kind) -> bool {
        let shown = s.shown();
        s.selection
            .iter()
            .any(|id| shown.node(id).is_some_and(|node| node.kind == kind))
    }

    pub fn group(s: &Ink) -> Ready {
        structural(s)?;
        if !has(s, Kind::Group) {
            return Err("Select a group first");
        }
        Ok(())
    }

    pub fn add_layout(s: &Ink) -> Ready {
        structural(s)?;
        if tools::has_auto_layout(s) {
            return Err("The selection already has auto layout");
        }
        Ok(())
    }

    pub fn remove_layout(s: &Ink) -> Ready {
        structural(s)?;
        if !tools::has_auto_layout(s) {
            return Err("Select a frame or group with auto layout");
        }
        Ok(())
    }

    pub fn parent(s: &Ink) -> Ready {
        selection(s)?;
        let shown = s.shown();
        if !s.selection.iter().any(|id| shown.parent(id).is_some()) {
            return Err("That layer isn’t inside another one");
        }
        Ok(())
    }

    pub fn children(s: &Ink) -> Ready {
        selection(s)?;
        let shown = s.shown();
        let holds = |id: &String| shown.node(id).is_some_and(|node| !node.children.is_empty());
        if !s.selection.iter().any(holds) {
            return Err("There is nothing inside that layer");
        }
        Ok(())
    }

    /// One layer lines up with its parent, several with each other.
    pub fn align(s: &Ink) -> Ready {
        selection(s)?;
        let shown = s.shown();
        if s.single().is_some_and(|id| shown.parent(id).is_none()) {
            return Err("Select two or more layers, or one inside a frame");
        }
        if s.selection.iter().all(|id| edit::is_flowed(shown, id)) {
            return Err("Its row or column decides where this layer goes.");
        }
        Ok(())
    }

    pub fn distribute(s: &Ink) -> Ready {
        selection(s)?;
        spacing::ready(s)
    }

    /// Layers whose own content can be edited on the canvas.
    pub fn content(s: &Ink) -> Ready {
        single(s)?;
        let node = s.single().and_then(|id| s.shown().node(id));
        if !node.is_some_and(keys::has_content) && !crate::appearance::can_turn_model(s) {
            return Err("Select a text layer, a path, a note or a 3D model first");
        }
        Ok(())
    }

    pub fn component(s: &Ink) -> Ready {
        structural(s)?;
        let shown = s.shown();
        if s.selection.iter().any(|id| shown.is_instance(id)) {
            return Err("That is already an instance of a component");
        }
        if s.selection.iter().any(|id| shown.is_locked(id)) {
            return Err("Unlock the selected layers and their parents first");
        }
        let made = |id: &String| shown.node(id).is_some_and(|node| node.component);
        if s.selection.iter().all(made) {
            return Err("That is already a component");
        }
        Ok(())
    }

    pub fn instance(s: &Ink) -> Ready {
        selection(s)?;
        let shown = s.shown();
        let inside = |id: &String| is_virtual(id) || shown.is_instance(id);
        if !s.selection.iter().any(inside) {
            return Err("Select an instance of a component first");
        }
        Ok(())
    }

    pub fn unmake(s: &Ink) -> Ready {
        selection(s)?;
        if !crate::design::can_unmake(s) {
            return Err("Select a component first");
        }
        Ok(())
    }

    pub fn back(s: &Ink) -> Ready {
        document(s)?;
        if !crate::design::can_go_back(s) {
            return Err("Go to a component from one of its instances first");
        }
        Ok(())
    }

    pub fn outline(s: &Ink) -> Ready {
        structural(s)?;
        let shown = s.shown();
        let has_boolean = s
            .single()
            .and_then(|id| shown.node(id))
            .is_some_and(ink_model::Node::is_boolean);
        if !has(s, Kind::Rectangle) && !has(s, Kind::Ellipse) && !has_boolean {
            return Err("Select a rectangle, an ellipse or a boolean group first");
        }
        Ok(())
    }

    pub fn slides(s: &Ink) -> Ready {
        document(s)?;
        if crate::slides::count(s) == 0 {
            return Err("Add a frame to the slides first");
        }
        Ok(())
    }

    pub fn undo(s: &Ink) -> Ready {
        document(s)?;
        if s.history.iter().all(|entry| entry.undone) {
            return Err("There is nothing to undo");
        }
        Ok(())
    }

    pub fn redo(s: &Ink) -> Ready {
        document(s)?;
        if !s.history.iter().any(|entry| entry.undone) {
            return Err("There is nothing to redo");
        }
        Ok(())
    }
}

/// Shows or hides the selection together, going by its first layer.
pub fn flip_visible(s: &mut Ink) {
    let on = first(s, |node| node.visible);
    chrome::toggle(s, if on { "Hide" } else { "Show" }, "visible", !on);
}

pub fn flip_locked(s: &mut Ink) {
    let on = first(s, |node| node.locked);
    chrome::toggle(s, if on { "Unlock" } else { "Lock" }, "locked", !on);
}

fn first(s: &Ink, read: impl Fn(&ink_model::Node) -> bool) -> bool {
    let id = s.selection.first();
    id.and_then(|id| s.shown().node(id)).is_some_and(read)
}

fn zoom_exactly(s: &mut Ink, zoom: f32) {
    s.zoom_by(zoom / s.view.camera.zoom);
}

pub fn show_tab(s: &mut Ink, tab: LeftTab) {
    s.left_tab = tab;
    if tab != LeftTab::Chat {
        s.last_tab = tab;
    }
    if !s.layers_visible() {
        super::toggle_layers(s);
    }
}

pub const MAC: bool = cfg!(target_os = "macos");

/// `id "Title" Group "keys" [mac "Mac keys"] "search words" ready => run`
macro_rules! actions {
    (@id $id:literal) => { $id };
    (@id ($operation:ident)) => { ink_agent::operations::Operation::$operation.id() };
    (@keys $keys:literal) => { $keys };
    (@keys $keys:literal $mac:literal) => { if MAC { $mac } else { $keys } };
    ($($id:tt $title:literal $group:ident $keys:literal $(mac $mac:literal)? $words:literal $ready:ident
        => $run:expr;)*) => {
        &[$(Action {
            id: actions!(@id $id),
            title: $title,
            group: Group::$group,
            keys: actions!(@keys $keys $($mac)?),
            words: $words,
            ready: ready::$ready,
            run: $run,
        }),*]
    };
}

const LAYOUT: &[Action] = if MAC {
    actions! {
        "auto-layout" "Add auto layout" Arrange "Shift+A" "row column flex stack" add_layout
            => |s, _| tools::toggle_auto_layout(s);
        "remove-layout" "Remove auto layout" Arrange "Alt+Shift+A" "row column flex stack" remove_layout
            => |s, _| tools::toggle_auto_layout(s);
    }
} else {
    actions! {
        "auto-layout" "Turn auto layout on or off" Arrange "Shift+A" "row column flex stack" structural
            => |s, _| tools::toggle_auto_layout(s);
        "remove-layout" "Remove auto layout" Arrange "Alt+Shift+A" "row column flex stack" remove_layout
            => |s, _| tools::toggle_auto_layout(s);
    }
};

const ACTIONS: &[Action] = actions! {
    "open" "Open…" File "Ctrl+O" "file import load" always => files::open;
    "save" "Save" File "Ctrl+S" "file write" document => |s, tx| files::save(s, tx, |_, _| {});
    "save-as" "Save as…" File "Ctrl+Shift+S" "file copy" document
        => |s, tx| files::save_as(s, tx, |_, _| {});
    "place-image" "Place image…" File "" "picture photo png jpeg insert" document
        => files::choose_image;
    "export-pen" "Export for Pen…" File "" "json schema" document => files::export_pen;

    "add-fonts" "Add fonts to this document…" File "" "font ttf otf attach typeface" document
        => crate::typography::choose_files;

    "undo" "Undo" Edit "Ctrl+Z" "back revert" undo => |s, _| s.undo(None);
    "redo" "Redo" Edit "Ctrl+Shift+Z Ctrl+Y" "again" redo => |s, _| s.redo(None);
    "history" "History" Edit "" "edits undo redo changes" document => crate::extensions::open_history;
    "copy" "Copy" Edit "Ctrl+C" "clipboard" selection => |s, tx| { edit::copy(s, tx); };
    "cut" "Cut" Edit "Ctrl+X" "clipboard" structural => edit::cut;
    "paste" "Paste" Edit "Ctrl+V" "clipboard" document => |_, tx| keys::paste(tx);
    (PasteHtml) "Paste HTML" Edit "" "clipboard import markup css tailwind" always
        => crate::paste_html::open;
    "paste-replace" "Paste to replace" Edit "Ctrl+Shift+R" "clipboard swap" structural
        => |_, tx| tools::paste_to_replace(tx);
    "duplicate" "Duplicate" Edit "Ctrl+D" "copy repeat" structural
        => |s, _| edit::duplicate(s, Point { x: 16., y: 16. });
    "delete" "Delete" Edit "~Del ~Backspace" "remove erase" selection => |s, _| edit::delete(s);

    "edit-content" "Edit text, a path or a 3D model" Edit "~Enter" "write anchors points note turn rotate camera" content
        => |s, tx| {
            if let Some(id) = s.single().map(str::to_owned) {
                canvas::edit_content(s, &id, tx);
            }
        };
    "update-images" "Update linked images" Edit "" "link image reload web refresh" document
        => |s, _| crate::appearance::update_images(s);

    "select-all" "Select all" Selection "Ctrl+A" "everything" document => |s, _| keys::select_all(s);
    "find-layer" "Find a layer" Selection "Ctrl+F Ctrl+Shift+F" "search name text id" document
        => crate::layers::open_find;
    "find-next" "Next search result" Selection "F3" "find" document
        => |s, tx| crate::layers::step_find(s, 1, tx);
    "find-previous" "Previous search result" Selection "Shift+F3" "find" document
        => |s, tx| crate::layers::step_find(s, -1, tx);
    "rename-layer" "Rename layer" Selection "F2" "name title" single => crate::layers::rename;
    "collapse-layers" "Collapse all layers" Selection "Alt+L" "close fold tree groups frames"
        document => |s, _| crate::layers::collapse_all(s);
    "enter-children" "Select children" Selection "~Enter" "inside descend" children
        => |s, _| { tools::enter_children(s); };
    "select-parents" "Select parent" Selection "~Shift+Enter" "outside ascend up" parent
        => |s, _| tools::select_parents(s);
    "next-sibling" "Select next layer" Selection "~Tab" "sibling" selection
        => |s, _| tools::next_sibling(s);
    "previous-sibling" "Select previous layer" Selection "~Shift+Tab" "sibling" selection
        => |s, _| tools::previous_sibling(s);
    "toggle-visible" "Show or hide" Selection "Ctrl+Shift+H" "visibility eye" selection
        => |s, _| flip_visible(s);
    "toggle-locked" "Lock or unlock" Selection "Ctrl+Shift+L" "protect" selection
        => |s, _| flip_locked(s);

    "group" "Group" Arrange "Ctrl+G" "combine" structural => |s, _| edit::group(s);
    "ungroup" "Ungroup" Arrange "Ctrl+Shift+G Ctrl+Backspace" mac "Ctrl+Backspace Ctrl+Shift+G" "split" group
        => |s, _| edit::ungroup(s);
    "wrap-frame" "Wrap in a frame" Arrange "Ctrl+Alt+G" "container auto layout" structural
        => |s, _| tools::wrap_in_frame(s);
    "absolute" "Position freely in its row or column" Arrange "" "absolute auto layout ignore" structural
        => |s, _| tools::toggle_absolute(s);
    "front" "Bring to front" Arrange "]" "order top" structural
        => |s, _| edit::reorder(s, Order::Front);
    "forward" "Bring forward" Arrange "Ctrl+]" "order up" structural
        => |s, _| edit::reorder(s, Order::Forward);
    "backward" "Send backward" Arrange "Ctrl+[" "order down" structural
        => |s, _| edit::reorder(s, Order::Backward);
    "back" "Send to back" Arrange "[" "order bottom" structural
        => |s, _| edit::reorder(s, Order::Back);
    "align-left" "Align left" Arrange "Alt+A" "edge" align => |s, _| edit::align(s, Edge::Left);
    "align-right" "Align right" Arrange "Alt+D" "edge" align
        => |s, _| edit::align(s, Edge::Right);
    "align-top" "Align top" Arrange "Alt+W" "edge" align => |s, _| edit::align(s, Edge::Top);
    "align-bottom" "Align bottom" Arrange "Alt+S" "edge" align
        => |s, _| edit::align(s, Edge::Bottom);
    "align-center-x" "Align horizontal centres" Arrange "Alt+H" "middle center" align
        => |s, _| edit::align(s, Edge::CenterX);
    "align-center-y" "Align vertical centres" Arrange "Alt+V" "middle center" align
        => |s, _| edit::align(s, Edge::CenterY);
    "distribute-horizontal-spacing" "Distribute horizontal spacing" Arrange "" "even gaps across" distribute
        => |s, _| spacing::distribute(s, Axis::Horizontal);
    "distribute-vertical-spacing" "Distribute vertical spacing" Arrange "" "even gaps down" distribute
        => |s, _| spacing::distribute(s, Axis::Vertical);
    "flip-x" "Flip horizontally" Arrange "Shift+H" "mirror" selection
        => |s, _| tools::flip_horizontal(s);
    "flip-y" "Flip vertically" Arrange "Shift+V" "mirror" selection
        => |s, _| tools::flip_vertical(s);
    "turn-right" "Rotate 90° right" Arrange "Shift+R" "quarter turn clockwise" selection
        => |s, _| tools::turn_right(s);
    "turn-left" "Rotate 90° left" Arrange "Alt+Shift+R" "quarter turn counterclockwise" selection
        => |s, _| tools::turn_left(s);
    "union" "Union" Arrange "" "boolean combine shapes add" combine
        => |s, _| edit::combine(s, ink_model::BooleanOp::Union);
    "subtract" "Subtract" Arrange "" "boolean combine shapes" combine
        => |s, _| edit::combine(s, ink_model::BooleanOp::Subtract);
    "intersect" "Intersect" Arrange "" "boolean combine shapes" combine
        => |s, _| edit::combine(s, ink_model::BooleanOp::Intersect);
    "exclude" "Exclude" Arrange "" "boolean combine shapes xor" combine
        => |s, _| edit::combine(s, ink_model::BooleanOp::Xor);
    "use-as-mask" "Use as mask" Arrange "" "clip hide shape transparency brightness luminance alpha" mask
        => |s, _| crate::appearance::use_as_mask(s);
    "outline" "Convert to path" Arrange "" "vector shape curve flatten boolean" outline
        => |s, _| edit::outline(s);

    "tool-select" "Select" Tools "V" "move pointer cursor" document => |s, _| set_tool(s, Tool::Select);
    "tool-hand" "Hand" Tools "H" "pan scroll" document => |s, _| set_tool(s, Tool::Hand);
    "web" "Browser" Tools "" "website internet page capture screenshot localhost panel" document
        => crate::browser::panel::toggle;
    "browser" "Browser on Canvas" Tools "" "localhost website preview" document
        => crate::browser::open;
    "browser-beside" "Open browser beside frame" Selection "" "localhost website preview" browser_frame
        => crate::browser::open;
    "tool-scale" "Scale" Tools "K" "resize proportional pivot" document
        => |s, _| tools::toggle_scale(s);
    "tool-frame" "Frame" Tools "F A" mac "A F" "sheet artboard screen" document => |s, _| set_tool(s, Tool::Frame);
    "tool-rectangle" "Rectangle" Tools "R" "box square shape" document
        => |s, _| set_tool(s, Tool::Rectangle);
    "tool-ellipse" "Ellipse" Tools "O" "circle oval shape" document
        => |s, _| set_tool(s, Tool::Ellipse);
    "tool-line" "Line" Tools "L" "straight stroke shape" document => |s, _| {
        set_tool(s, Tool::Polygon);
        s.ext.canvas_tools.polygon = tools::PolygonTool::Line;
    };
    "tool-button" "New button" Tools "B" "hover pressed states interactive" document
        => crate::prototype::new_button;
    "tool-pen" "Pen" Tools "P" "path vector draw" document => |s, _| set_tool(s, Tool::Pen);
    "tool-pencil" "Pencil" Tools "Shift+P" "draw freehand path vector sketch" document
        => |s, _| set_tool(s, Tool::Pencil);
    "tool-text" "Text" Tools "T" "type write" document => |s, _| set_tool(s, Tool::Text);

    "make-component" "Create component" Components "Ctrl+Alt+K Ctrl+Alt+Shift+K" "master reusable symbol" component
        => |s, _| edit::make_component(s);
    "detach" "Detach instance" Components "Ctrl+Alt+B Ctrl+Alt+X Ctrl+Alt+Shift+X" mac "Ctrl+Alt+X Ctrl+Alt+Shift+X Ctrl+Alt+B" "unlink break" instance
        => |s, _| edit::detach(s);
    "reset-overrides" "Reset overrides" Components "" "instance restore" instance
        => |s, _| edit::reset(s);
    "go-to-component" "Go to component" Components "" "master main source" instance
        => |s, _| edit::select_master(s);

    "zoom-in" "Zoom in" Canvas "Ctrl+= Ctrl+Shift+= Ctrl+Plus" mac "Ctrl+Plus Ctrl+= Ctrl+Shift+= Plus = Shift+=" "magnify closer" document
        => |s, _| s.zoom_by(1.25);
    "zoom-out" "Zoom out" Canvas "Ctrl+- Ctrl+Shift+- -" mac "Ctrl+- Ctrl+Shift+- - Shift+-" "farther" document => |s, _| s.zoom_by(0.8);
    "zoom-actual" "Actual size" Canvas "Ctrl+0 0" "100% zoom" document => |s, _| zoom_exactly(s, 1.);
    "zoom-double" "Zoom to 200%" Canvas "" "double" document => |s, _| zoom_exactly(s, 2.);
    "fit-all" "Fit everything" Canvas "Shift+1 1" "zoom see all" document => |s, _| s.zoom_to(None, 1.);
    "fit-selection" "Fit selection" Canvas "Shift+2 2" "zoom focus" selection => |s, _| {
        let ids = s.selection.clone();
        s.zoom_to(Some(&ids), 4.);
    };
    "pixel-grid" "Show or hide the pixel grid" Canvas "Shift+' Ctrl+'" mac "Ctrl+' Shift+'" "zoom" document
        => |s, _| tools::toggle_pixel_grid(s);
    "rulers" "Show or hide rulers" Canvas "Alt+R" "canvas sheet measurements" document => |s, _| {
        change(|p| p.set_rulers(!p.show_rulers()));
        s.say(t(if prefs().show_rulers() { "Rulers are on" } else { "Rulers are off" }), "");
    };
    "snap-pixels" "Turn pixel snapping on or off" Canvas "Ctrl+Shift+'" "align whole" document
        => |s, _| tools::toggle_pixel_snap(s);
    "snap-layers" "Turn layer snapping on or off" Canvas "" "align guides" document
        => |s, _| tools::toggle_layer_snap(s);
    "show-layers" "Show layers" Canvas "Alt+1" "panel tree sidebar" document
        => |s, _| show_tab(s, LeftTab::Layers);
    "show-components" "Show components" Canvas "Alt+2" "assets panel library sidebar" document
        => |s, _| show_tab(s, LeftTab::Components);
    "show-slides" "Show slides" Canvas "Alt+3" "panel deck presentation sidebar" document
        => |s, _| show_tab(s, LeftTab::Slides);
    "show-chat" "Show chat" Canvas "Alt+4" "message conversation panel sidebar" document
        => crate::chat::open;
    "toggle-panels" "Show or hide both panels" Canvas "Ctrl+\\" "sidebar focus" document
        => |s, tx| {
            crate::layers::leave_search(s, tx);
            super::toggle_panels(s);
        };
    "toggle-layers" "Show or hide the left panel" Canvas "" "sidebar layers" document
        => |s, tx| {
            crate::layers::leave_search(s, tx);
            super::toggle_layers(s);
        };
    "toggle-inspector" "Show or hide the inspector" Canvas "" "sidebar design properties" document
        => |s, _| super::toggle_inspector(s);
    "compact-inspector" "Compact or full inspector" Canvas "Ctrl+Shift+I" "collapse small panel"
        document => |s, _| super::toggle_compact(s);

    "play-page" "Play prototype or present slides" Prototype "Ctrl+Enter" "preview links deck" document
        => |s, tx| {
            let linked = s.committed().scene.items.iter().any(|item| !item.node.links().is_empty());
            let target = if linked { "play-prototype" } else { "present" };
            Action::find(target).unwrap().perform(s, tx);
        };
    "present" "Present slides" Slides "Ctrl+Shift+Enter ~F5" "full screen play deck" slides
        => crate::slides::present;
    "present-here" "Present from the selected slide" Slides "~Shift+F5" "full screen play deck"
        slides => crate::slides::present_here;
    "slides-pdf" "Export all slides to PDF" Slides "" "deck print" slides
        => crate::slides::export_all;

    "slides-pdf-selected" "Export selected slides as PDF" Slides "" "deck print" slides
        => crate::slides::export_selected;

    "about" "About Ink" Settings "" "version brand licence license source website report" always
        => |s, tx| open(s, Panel::Settings(Section::About), tx);
    "news" "What’s new" Settings "" "release notes changelog changes version" always
        => |s, tx| open(s, Panel::Settings(Section::News), tx);
    "agent-setup" "Connect an agent" Agents "" "mcp server setup harness stdio add install remove t3 code claude desktop codex cursor opencode gemini kiro zed json" always
        => |s, tx| open(s, Panel::Connect, tx);
    "agent-chat" "Open chat" Agents "" "message ask ai provider claude codex acp" document
        => crate::chat::open;
    "dictate" "Dictate a chat message" Agents "~Ctrl+Shift+D" "voice microphone speech talk record" document
        => crate::voice::toggle;
    "providers" "Manage chat providers" Agents "" "add edit remove claude codex acp" always
        => |s, tx| open(s, Panel::Settings(Section::Agents), tx);
    "extensions" "Agent permissions" Agents "" "extensions access folders harness mcp skills" always
        => |s, _| crate::extensions::open_extensions(s);
    "scripts" "Scripts" Tools "" "open scripts javascript automation presets generate" document
        => |s, _| crate::extensions::open_scripts(s);
    "open-script" "Open a script file…" Tools "" "javascript automation" document
        => crate::scripts::open_file;

    "back-to-instance" "Back to instance" Components "" "return previous master" back
        => crate::design::back_to_instance;
    "unmake-component" "Turn into ordinary layer" Components "Ctrl+Alt+K Ctrl+Alt+Shift+K" "unmake master detach remove" unmake
        => crate::design::unmake_component;
    "link-library" "Link library…" Components "" "shared file design system" document
        => crate::design::link_library;
    "refresh-libraries" "Refresh libraries" Components "" "update sync shared" document
        => crate::design::refresh_libraries;
    "import-css" "Import CSS variables…" Components "" "tokens stylesheet theme" document
        => crate::design::import_css;
    "export-css" "Export CSS variables…" Components "" "tokens stylesheet theme" document
        => crate::design::export_css;
    "design-system" "Design system" Components ""
        "open variables and libraries tokens themes colours starter kits" document
        => |s, _| crate::extensions::open_design(s);
    "manage-variables" "Manage variables" Components ""
        "design tokens table groups themes aliases colours" document
        => crate::design::manager::open;
    "manage-styles" "Manage text and effect styles" Components ""
        "design typography shadow shared style" document
        => crate::design::manager::open_styles;
    "import-tokens" "Import design tokens…" Components "" "json dtcg variables styles" document
        => crate::design::import_tokens;
    "export-tokens" "Export design tokens…" Components "" "json dtcg variables styles" document
        => crate::design::export_tokens;
    "fonts" "Document fonts" Text "" "open document fonts typeface missing replace attach" document
        => |s, _| crate::extensions::open_fonts(s);
    (FontStudio) "Font Studio" Text "" "compare pair fonts heading body mood similar substitutes" document
        => crate::typography::open_studio;
    "interchange" "Import and interchange" File "" "import from figma pen or svg fig convert" always
        => |s, _| crate::extensions::open_interchange(s);

    "palette" "Search commands" Settings "Ctrl+K Ctrl+P Ctrl+Shift+P" mac "Ctrl+P Ctrl+Shift+P Ctrl+K" "palette actions" always
        => |s, tx| open(s, Panel::Palette, tx);
    "shortcuts" "Keyboard shortcuts" Settings "Ctrl+/ Shift+/" mac "Shift+/ Ctrl+/" "keys help reference keymap bindings preset figma adobe illustrator photoshop pencil" always
        => |s, tx| open(s, Panel::Settings(Section::Shortcuts), tx);
    "settings" "Settings" Settings "Ctrl+," "preferences options" always
        => super::open_settings;
    "settings-appearance" "Appearance settings" Settings "" "preferences theme motion compact inspector wide colour" always
        => |s, tx| open(s, Panel::Settings(Section::Appearance), tx);
    "settings-canvas" "Canvas settings" Settings "" "preferences wheel scroll zoom momentum snap pixel grid nudge" always
        => |s, tx| open(s, Panel::Settings(Section::Canvas), tx);
    "settings-files" "File settings" Settings "" "preferences autosave save fonts download" always
        => |s, tx| open(s, Panel::Settings(Section::Files), tx);
    "settings-updates" "Update settings" Settings "" "preferences version new releases" always
        => |s, tx| open(s, Panel::Settings(Section::Updates), tx);
    "voice-settings" "Voice settings" Settings "" "dictation microphone speech dictionary words cleanup model" always
        => |s, tx| open(s, Panel::Settings(Section::Voice), tx);
    "colour-themes" "Other colors" Settings "" "colour themes color palette T3 import json oled blume classic appearance" always
        => super::themes::show_colors;
    "setup" "Run setup again" Settings "" "first run welcome look agent onboarding" always
        => |s, _| crate::onboarding::begin(s);
    "updates" "Check for updates" Settings "" "version upgrade new release install" updates
        => crate::updates::show;
    "theme-light" "Use the light theme" Settings "" "appearance colour color mode" always
        => |_, _| change(|p| p.theme = Theme::Light);
    "theme-dark" "Use the dark theme" Settings "" "appearance colour color mode night" always
        => |_, _| change(|p| p.theme = Theme::Dark);
    "theme-system" "Match the system theme" Settings "" "appearance colour color mode" always
        => |_, _| change(|p| p.theme = Theme::System);
    "toggle-momentum" "Turn scroll momentum on or off" Settings "" "smooth inertia glide" always
        => |_, _| change(|p| p.momentum = !p.momentum);
    "toggle-zoom-direction" "Reverse the zoom direction" Settings "" "scroll wheel invert" always
        => |_, _| change(|p| p.reverse_zoom = !p.reverse_zoom);
    "toggle-autosave" "Turn autosave on or off" Settings "" "automatic save" always
        => |s, _| super::preferences::set_autosave(s, !prefs().autosave);
    "toggle-font-downloads" "Turn font downloads for imports on or off" Settings ""
        "missing google typeface offline network privacy" always
        => |s, _| crate::typography::toggle_downloads(s);
};

pub const PRIMARY: &str = if MAC { "Cmd" } else { "Ctrl" };

pub fn shortcut_label(keys: impl AsRef<str>) -> String {
    caps(keys.as_ref()).join("+")
}

/// The keys of a shortcut one by one.
pub fn caps(keys: &str) -> Vec<&str> {
    if keys.is_empty() {
        return Vec::new();
    }
    keys.split('+')
        .map(|key| match key {
            "Ctrl" => PRIMARY,
            "Control" => "Ctrl",
            "Alt" if MAC => "Option",
            "Plus" => "+",
            _ => t(key),
        })
        .collect()
}

/// Keys and gestures that aren’t commands, for the shortcut reference.
pub const GESTURES: &[(Group, &str, &str)] = &[
    (Group::Tabs, "Show tab by position", "Ctrl+1–8"),
    (Group::Canvas, "Pan", "Space+Drag"),
    (Group::Canvas, "Next part of the window", "Control+F6 F6"),
    (
        Group::Canvas,
        "Previous part of the window",
        "Control+Shift+F6 Shift+F6",
    ),
    (Group::Canvas, "Zoom at the pointer", "Ctrl+Scroll"),
    (Group::Canvas, "Zoom into a region", "Z+Drag"),
    (Group::Canvas, "Look at everything while held", "Shift+Z"),
    (Group::Selection, "Add to the selection", "Shift+Click"),
    (Group::Selection, "Select inside a group", "Ctrl+Click"),
    (
        Group::Selection,
        if MAC {
            "Clear selection"
        } else {
            "Clear or step out"
        },
        "Escape",
    ),
    (
        Group::Selection,
        "Open or close a layer and all inside it",
        "Alt+Click",
    ),
    (
        Group::Selection,
        "Rename the next layer while renaming one",
        "Tab",
    ),
    (Group::Text, "Align text left", "Ctrl+Alt+L Ctrl+L"),
    (Group::Text, "Align text centre", "Ctrl+Alt+T Ctrl+E"),
    (Group::Text, "Align text right", "Ctrl+Alt+R Ctrl+R"),
    (Group::Text, "Justify text", "Ctrl+Alt+J Ctrl+J"),
    (Group::Text, "Bold", "Ctrl+B"),
    (Group::Text, "Italic", "Ctrl+I"),
    (Group::Text, "Underline", "Ctrl+U"),
    (Group::Text, "Strikethrough", "Ctrl+Shift+X"),
    (Group::Arrange, "Nudge", "Arrows"),
    (Group::Arrange, "Nudge further", "Shift+Arrows"),
    (Group::Arrange, "Duplicate while moving", "Alt+Drag"),
    (Group::Arrange, "Move without snapping", "Ctrl+Drag"),
    (
        Group::Arrange,
        "Keep proportions while resizing",
        "Shift+Drag",
    ),
    (Group::Arrange, "Resize from the centre", "Alt+Drag"),
];

const SOURCES: &[&[Action]] = &[
    crate::tabs::ACTIONS,
    ACTIONS,
    LAYOUT,
    crate::tabs_pages::ACTIONS,
    crate::shapes::ACTIONS,
    crate::compare::ACTIONS,
    crate::compare::handoff::ACTIONS,
    crate::design::selection_colors::ACTIONS,
    crate::requests::ACTIONS,
    crate::exports::ACTIONS,
    crate::interchange::ACTIONS,
    crate::prototype::ACTIONS,
    crate::motion::ACTIONS,
];

pub fn all() -> impl Iterator<Item = &'static Action> {
    SOURCES.iter().copied().flatten()
}

pub(super) fn parse(keys: &str) -> Option<Chord> {
    // Ctrl names the platform command key. Control is always physical Control.
    Chord::parse(&keys.replace("Ctrl+", "mod+")).ok()
}

pub(super) struct Bindings {
    preset: Keymap,
    overrides: Arc<Overrides>,
    chords: Vec<(Chord, &'static Action)>,
}

fn refresh_bindings(s: &mut Ink) {
    let p = prefs();
    let cache = &mut s.ext.settings.bindings;
    if cache
        .as_ref()
        .is_none_or(|b| b.preset != p.keymap || !Arc::ptr_eq(&b.overrides, &p.overrides))
    {
        let mut chords: Vec<_> = all()
            .flat_map(|action| {
                let keys = action.bindings(&p).split_whitespace();
                keys.filter(|keys| !keys.starts_with('~'))
                    .filter_map(move |keys| Some((parse(keys)?, action)))
            })
            .collect();
        // Rune also matches an unshifted punctuation chord when Shift types that character.
        // Saved shortcuts take precedence over newly added defaults.
        chords.sort_by_key(|(chord, action)| {
            (
                action.custom(&p).is_none(),
                !chord.has(ChordMod::Shift),
                action.group != Group::Selection,
            )
        });
        *cache = Some(Bindings {
            preset: p.keymap,
            overrides: p.overrides.clone(),
            chords,
        });
    }
}

/// Runs the command a key press stands for. False leaves the key to whoever asks next.
pub fn press(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    // `?` sits on different keys around the world, so it is matched by what it types.
    let help = matches!(&e.key, Key::Text(text) if text == "?") && !tx.text_focused();
    refresh_bindings(s);
    let mut matching = s
        .ext
        .settings
        .bindings
        .as_ref()
        .unwrap()
        .chords
        .iter()
        .copied()
        .filter(|(chord, _)| chord.matches_tx(e, tx))
        .peekable();
    let first = matching.peek().copied();
    let found = matching
        .find(|(_, action)| (action.ready)(s).is_ok())
        .or(first)
        .map(|(chord, action)| (Some(chord), action))
        .or_else(|| {
            help.then(|| all().find(|a| a.id == "shortcuts"))?
                .map(|a| (None, a))
        });
    let Some((chord, action)) = found else {
        return e.mods.cmd && !super::is_open(s) && crate::tabs::select_number(s, e, tx);
    };
    let typed = |chord: &Chord| {
        !chord.has(ChordMod::Primary)
            && !chord.has(ChordMod::Ctrl)
            && !matches!(chord.key(), rune::ChordKey::Function(_))
    };
    if tx.text_focused()
        && (chord.as_ref().is_none_or(typed)
            || matches!(
                e.edit_command_on(tx.key_platform()),
                Some('a' | 'c' | 'v' | 'x' | 'y' | 'z')
            ))
    {
        return false;
    }
    if let Some(open) = s.ext.settings.open {
        // The same keys close the window they opened. Others wait until it is closed.
        let own = match open {
            // Settings keeps its own keys working, so one of them changes the section.
            Panel::Settings(section) => {
                let closes = action.id == "settings" || action.id == section.command();
                let moves = Section::all().any(|to| to.command() == action.id);
                if closes {
                    super::close(s);
                } else if moves {
                    perform(s, action, tx);
                }
                return closes || moves;
            }
            Panel::Variations => "explore-variations",
            Panel::Compare => "compare-sizes",
            Panel::Ready => "ready-to-build",
            Panel::CompareBuild => "compare-with-build",
            Panel::CompareScreenshot => "compare-with-screenshot",
            Panel::Connect => "agent-setup",
            Panel::Palette => "palette",
            Panel::Update => "updates",
        };
        if action.id == own {
            super::close(s);
        }
        return action.id == own;
    }
    // Keys that type or edit text belong to a focused field.
    let global = matches!(
        action.group,
        Group::File | Group::Tabs | Group::Pages | Group::Canvas | Group::Settings
    ) || action.id.starts_with("find-")
        || (action.id == "ask-agent" && tx.focus_within(crate::chat::COMPOSER));
    if tx.text_focused() && !global {
        return false;
    }
    perform(s, action, tx);
    true
}

/// Runs a command, or says why it can’t run.
pub fn perform(s: &mut Ink, action: &Action, tx: &mut Tx) {
    match (action.ready)(s) {
        Ok(()) => {
            s.settle_nudge();
            // A menu left open would describe the layers as they were.
            s.open = None;
            (action.run)(s, tx);
        }
        Err(reason) => s.say(t(action.title), t(reason)),
    }
}
