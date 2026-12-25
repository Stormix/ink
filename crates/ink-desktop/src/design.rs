//! Variables, themes, libraries and components in the editor.

mod components;
mod inspect;
mod library;
mod variables;

use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
};

use ink_model::{Command, Document};
use rune::{
    El, FileDialogOptions, Icon, Key, Pixels, ScrollSpec, TextEdit, Tx, col, icon, row, text,
    text_input,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Menu, MenuItem, Placement};

use crate::{
    settings::{t, tf},
    state::Ink,
    tabs,
    theme::{ink, kit, menu_kit},
};

pub use components::panel as components_panel;
pub use inspect::sections;
pub use library::{link_library, refresh_libraries};

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        static $name: Icon = Icon {
            name: concat!("ink-design-", stringify!($name)),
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
    MORE "M5 11A1 1 0 1 1 5 13A1 1 0 1 1 5 11ZM12 11A1 1 0 1 1 12 13A1 1 0 1 1 12 11ZM19 11A1 1 0 1 1 19 13A1 1 0 1 1 19 11Z"
    REFRESH "M19 12A7 7 0 1 1 16.5 6.6M17 3V7H13"
    RETURN "M9 6L4 11L9 16M4 11H14A6 6 0 0 1 20 17V19"
    SOURCE "M10 5H5V19H19V14M14 4H20V10M20 4L11 13"
    BOUND "M10 14L14 10M8.5 11L6 13.5A3.2 3.2 0 0 0 10.5 18L13 15.5M11 8.5L13.5 6A3.2 3.2 0 0 1 18 10.5L15.5 13"
    NUMBER "M9 4L7 20M17 4L15 20M4 9H20M4 15H20"
    LETTERS "M5 8V5H19V8M12 5V19M9 19H15"
    TOGGLE "M8 7H16A5 5 0 0 1 16 17H8A5 5 0 0 1 8 7ZM16 10A2 2 0 1 1 16 14A2 2 0 1 1 16 10Z"
}

/// The one thing being typed in these panels.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Variable(String),
    /// A value of a variable, by position.
    Value(String, usize),
    Axis(String),
    AxisValue(String, String),
    NewAxisValue(String),
    Slot(String),
    Family(String),
    /// A property of a family, by position.
    Property(String, usize),
    /// The value a component has for a family's property.
    Choice(String, String),
}

struct Editing {
    what: What,
    edit: TextEdit,
    before: String,
    base: u64,
}

struct Visit {
    tab: u64,
    instance: String,
}

/// What the last look at a linked library found.
enum Found {
    Same,
    /// What a refresh would do, and the layers whose changes it cannot keep.
    Changed(String, Vec<String>),
    Failed(String),
}

#[derive(Default)]
pub struct State {
    tab: u64,
    editing: Option<Editing>,
    /// Takes keys that arrive for a field that is already gone.
    spare: TextEdit,
    menu: Option<String>,
    /// The variable whose values are shown.
    expanded: Option<String>,
    filter: TextEdit,
    search: TextEdit,
    /// A property waiting for its variable to be chosen.
    binding: Option<String>,
    /// A layer to put into a slot or in place of another.
    held: Option<String>,
    visits: Vec<Visit>,
    libraries: BTreeMap<String, Found>,
    /// The tab whose libraries were looked at, and the copies it had then.
    checked: Option<(u64, library::Copies)>,
    /// The revision the copies were last compared at.
    compared: u64,
    watch: library::Watch,
    /// The folder each saved design was last seen in.
    folders: HashMap<u64, std::path::PathBuf>,
    busy: bool,
    previews: HashMap<(&'static str, bool), Pixels>,
    drawn: bool,
    dark: bool,
    watched: Cell<bool>,
}

/// Follows the tab, and draws previews once someone looks. True when something changed.
pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    let changed = s.ext.design.tab != s.tab_id;
    if changed {
        switched(s);
    }
    library::follow_folder(s);
    if s.ext.design.watched.replace(false) {
        library::draw_previews(s, tx.scale());
        if s.ext.design.checked.is_none() {
            library::check(s);
        }
    }
    library::keep_checking(s);
    changed
}

/// Forgets what belonged to the tab that was on screen.
pub fn switched(s: &mut Ink) {
    let state = &mut s.ext.design;
    state.editing = None;
    state.menu = None;
    state.binding = None;
    if state.tab == s.tab_id {
        return;
    }
    state.tab = s.tab_id;
    state.expanded = None;
    state.held = None;
    state.libraries.clear();
    state.checked = None;
    state.busy = false;
}

/// Variables, themes, linked libraries and starters.
pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    s.ext.design.watched.set(true);
    let mut out = col().w_full();
    for block in variables::blocks(s, layer) {
        out = out.child(block);
    }
    for block in library::blocks(s, layer) {
        out = out.child(block);
    }
    scrolls("design", s, 0., out)
}

fn scrolls(key: &'static str, s: &Ink, taken: f32, content: El) -> El {
    kit().scroll_bar(
        col()
            .key(key)
            .w_full()
            .max_h((s.panel_height() - taken).max(80.))
            .scroll(ScrollSpec::default())
            .child(content),
    )
}

// Navigation

/// Goes to the component behind the selected instance, and remembers the way back.
pub fn go_to_component(s: &mut Ink) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let master = s
        .full()
        .nested(&id)
        .ok()
        .and_then(|node| node.master)
        .or_else(|| {
            let root = id.split('/').next()?;
            s.full().nodes.get(root)?.master.clone()
        });
    let Some(master) = master else { return };
    let tab = s.tab_id;
    if s.reveal_layer(&master) {
        remember(s, tab, id);
    }
}

fn remember(s: &mut Ink, tab: u64, instance: String) {
    let visits = &mut s.ext.design.visits;
    visits.push(Visit { tab, instance });
    if visits.len() > 50 {
        visits.remove(0);
    }
}

pub fn can_go_back(s: &Ink) -> bool {
    !s.ext.design.visits.is_empty()
}

/// Returns to the instance the last component was reached from.
pub fn back_to_instance(s: &mut Ink, _: &mut Tx) {
    while let Some(visit) = s.ext.design.visits.pop() {
        if visit.tab != s.tab_id && !tabs::activate(s, visit.tab) {
            continue;
        }
        if s.reveal_layer(&visit.instance) {
            return;
        }
    }
    s.say(t("The instance is no longer there"), "");
}

// Edits

/// Applies built commands as one step, or says why there are none.
fn run(
    s: &mut Ink,
    label: &str,
    build: impl FnOnce(&Document) -> Result<Vec<Command>, String>,
) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    match build(s.full()) {
        Ok(commands) => s.apply(label, commands),
        Err(error) => {
            s.fail(tf("{0} didn’t work", &[t(label)]), error);
            false
        }
    }
}

fn start(s: &mut Ink, what: What, text: String, tx: &mut Tx) {
    finish(s);
    let mut edit = TextEdit::new("");
    edit.replace_text(text.clone());
    let base = s.revision();
    s.ext.design.menu = None;
    s.ext.design.editing = Some(Editing {
        what,
        edit,
        before: text,
        base,
    });
    tx.focus(EDIT, false);
    tx.select_all_text(EDIT);
}

/// Commits what is being typed.
fn finish(s: &mut Ink) {
    let Some(Editing {
        what,
        edit,
        before,
        base,
    }) = s.ext.design.editing.take()
    else {
        return;
    };
    let typed = edit.text.trim().to_owned();
    if typed.is_empty() || typed == before {
        return;
    }
    let commands = match &what {
        What::Slot(_) | What::Family(_) | What::Property(..) | What::Choice(..) => {
            inspect::typed(s, &what, &typed)
        }
        _ => variables::typed(s, &what, &typed),
    };
    match commands {
        Ok(commands) => {
            let kept = s.apply_from(base, "Edit design system", commands);
            if kept && let What::Variable(from) = &what {
                let expanded = &mut s.ext.design.expanded;
                if expanded.as_ref() == Some(from) {
                    *expanded = Some(typed);
                }
            }
        }
        Err(error) => s.fail(t("That value couldn’t be used"), error),
    }
}

// Controls

const EDIT: &str = "design/edit";

fn note(message: impl Into<String>) -> El {
    let k = &*kit();
    text(message.into())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}

fn button(key: &str, label: &str, press: impl Fn(&mut Ink, &mut Tx) + 'static) -> El {
    Button::new(label)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(press)
        .build(&kit())
        .key(key.to_owned())
}

/// Text that turns into a field when pressed.
fn editable(s: &Ink, what: What, shown: &str, label: &str) -> El {
    let k = &*kit();
    let base = row()
        .h(28.)
        .min_w(0.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field);
    if let Some(editing) = s.ext.design.editing.as_ref().filter(|e| e.what == what) {
        let input = text_input(&editing.edit, k.ty.small)
            .key(EDIT)
            .single_line()
            .grow(1.)
            .min_w(0.)
            .px(7.)
            .color(k.c.text_base)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .label(label)
            .on_edit(|s: &mut Ink| {
                let state = &mut s.ext.design;
                match &mut state.editing {
                    Some(editing) => &mut editing.edit,
                    None => &mut state.spare,
                }
            })
            .on_submit(|s: &mut Ink, tx| {
                finish(s);
                tx.blur();
            })
            .on_focus_change(|s: &mut Ink, focused, _| {
                if !focused {
                    finish(s);
                }
            })
            .on_input_key(|s: &mut Ink, e, tx| {
                let cancel = e.key == Key::Escape;
                if cancel {
                    s.ext.design.editing = None;
                    tx.blur();
                }
                cancel
            });
        return base
            .focus_within_ring(1., 0., k.c.border_focus)
            .child(input);
    }
    let value = shown.to_owned();
    k.interactive(base.key(format!("{what:?}")).px(7.).role("button"))
        .keyboard_focus_only()
        .label(label)
        .help(label)
        .on_press(move |s: &mut Ink, tx: &mut Tx| start(s, what.clone(), value.clone(), tx))
        .child(
            text(shown)
                .font(k.ty.small)
                .color(k.c.text_base)
                .truncate()
                .grow(1.),
        )
}

/// Opens a menu from any element.
fn menu(
    s: &Ink,
    layer: &mut Vec<El>,
    key: String,
    label: &str,
    trigger: El,
    fill: impl FnOnce(Menu) -> Menu,
) -> El {
    let open = s.ext.design.menu.as_ref() == Some(&key);
    let toggled = key.clone();
    let mut menu = Menu::new(key)
        .label(label)
        .open(open)
        .placement(Placement::BottomEnd)
        .min_width(168.)
        .trigger(trigger)
        .on_toggle(move |s: &mut Ink| {
            s.open = None;
            let menu = &mut s.ext.design.menu;
            *menu = (menu.as_ref() != Some(&toggled)).then(|| toggled.clone());
        })
        .on_close(|s: &mut Ink| s.ext.design.menu = None);
    if open {
        menu = fill(menu);
    }
    menu.build(&menu_kit(), layer)
}

fn item(label: impl Into<String>, press: impl Fn(&mut Ink, &mut Tx) + 'static) -> MenuItem {
    MenuItem::new(label).on_select_tx(move |s: &mut Ink, tx| {
        s.ext.design.menu = None;
        press(s, tx);
    })
}

/// A menu's trigger that looks like a small icon button.
fn small(glyph: &'static Icon, label: &str) -> El {
    let k = &*kit();
    k.interactive(
        row()
            .size(22., 22.)
            .shrink_by(0.)
            .center()
            .radius(k.radius.sm)
            .role("button")
            .label(label)
            .help(label),
    )
    .keyboard_focus_only()
    .child(icon(glyph, 14.).color(k.c.icon_muted))
}

/// A menu's trigger that looks like a field with a value.
fn value(label: &str, shown: &str) -> El {
    let k = &*kit();
    k.interactive(
        row()
            .w_full()
            .h(28.)
            .px(7.)
            .gap(6.)
            .items_center()
            .radius(k.radius.sm)
            .fill(ink().field),
    )
    .hover(k.c.hover)
    .children((!label.is_empty()).then(|| {
        text(label.to_owned())
            .font(k.ty.small)
            .color(k.c.text_muted)
    }))
    .child(
        text(shown.to_owned())
            .font(k.ty.small)
            .color(k.c.text_base)
            .truncate()
            .grow(1.),
    )
    .child(icon(&crate::icons::CHEVRON_DOWN, 11.).color(k.c.icon_muted))
}

fn search_field(
    edit: &TextEdit,
    key: &'static str,
    label: &str,
    lens: impl Fn(&mut Ink) -> &mut TextEdit + 'static,
) -> El {
    let k = &*kit();
    row()
        .h(28.)
        .w_full()
        .px(8.)
        .gap(6.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .focus_within_ring(1., 0., k.c.border_focus)
        .child(icon(&crate::settings::SEARCH, 13.).color(k.c.icon_muted))
        .child(
            text_input(edit, k.ty.ui)
                .key(key)
                .single_line()
                .grow(1.)
                .min_w(0.)
                .color(k.c.text_base)
                .placeholder(label, k.c.text_faint)
                .caret(k.c.text_base, ink().selection.alpha(0.4))
                .no_focus_ring()
                .label(label)
                .on_edit(lens),
        )
}

// CSS

fn css_dialog(title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: t(title).into(),
        filters: vec![("CSS".into(), vec!["css".into()])],
        ..FileDialogOptions::default()
    }
}

pub fn import_css(s: &mut Ink, tx: &mut Tx) {
    let tab = s.tab_id;
    tx.open_file(
        css_dialog("Import CSS variables"),
        move |s: &mut Ink, answer, _| {
            let path = match answer {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(error) => return s.fail(t("The file dialog couldn’t open"), error.to_string()),
            };
            s.link.run(
                move || {
                    let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
                    if size > 8 * 1024 * 1024 {
                        return Err("The stylesheet is larger than 8 MiB".into());
                    }
                    std::fs::read_to_string(&path).map_err(|e| e.to_string())
                },
                move |s, css: Result<String, String>, _| {
                    tabs::with(s, tab, |s| match css {
                        Ok(css) => take_css(s, &css),
                        Err(error) => s.fail(t("The stylesheet couldn’t be read"), error),
                    });
                },
            );
        },
    );
}

fn take_css(s: &mut Ink, css: &str) {
    match ink_model::design::css::import(&s.full().design, css) {
        Ok(import) if import.variables.is_empty() => s.fail(
            t("The stylesheet has no variables Ink can use"),
            crate::files::summary(&import.notes),
        ),
        Ok(import) => {
            let count = import.variables.len();
            let commands = ink_model::design::css::import_commands(&import);
            if s.finish_drafts() && s.apply("Import CSS variables", commands) {
                s.say(
                    crate::settings::tn(count, "{0} variable imported", "{0} variables imported"),
                    crate::files::summary(&import.notes),
                );
            }
        }
        Err(error) => s.fail(t("The stylesheet couldn’t be used"), error),
    }
}

pub fn export_css(s: &mut Ink, tx: &mut Tx) {
    if s.full().design.variables.is_empty() {
        return s.fail(t("There are no variables to export"), "");
    }
    let css = ink_model::design::css::export(s.full());
    let options = FileDialogOptions {
        file_name: Some("variables.css".into()),
        ..css_dialog("Export CSS variables")
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let mut path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => return s.fail(t("The file dialog couldn’t open"), error.to_string()),
        };
        if path.extension().is_none() {
            path.set_extension("css");
        }
        s.link.run(
            move || std::fs::write(&path, css).map(|()| path),
            |s, written, _| match written {
                Ok(path) => s.say(t("CSS exported"), path.display().to_string()),
                Err(error) => s.fail(t("The stylesheet couldn’t be written"), error.to_string()),
            },
        );
    });
}

fn copy_css(s: &mut Ink, tx: &mut Tx) {
    tx.copy(ink_model::design::css::export(s.full()));
    s.say(t("CSS copied"), "");
}

/// Whether the selection is a component that can become an ordinary layer.
pub fn can_unmake(s: &Ink) -> bool {
    s.single()
        .and_then(|id| s.full().nodes.get(id))
        .is_some_and(|node| node.component)
}

/// Turns the selected component, and its instances, into ordinary layers.
pub fn unmake_component(s: &mut Ink, _: &mut Tx) {
    if let Some(id) = s.single().map(str::to_owned) {
        run(s, "Turn into layer", |doc| doc.unmake_component(&id));
    }
}
