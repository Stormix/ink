//! Variables, themes, libraries and components in the editor.

mod components;
mod inspect;
mod library;
pub mod manager;
pub mod motion_styles;
mod properties;
mod recipes;
pub mod review;
pub mod selection_colors;
mod styles;
pub mod tokens;
mod variables;

use crate::wet::Pours;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use crate::widgets::Button;
use ink_model::{Command, Document, StyleKind, Theme, Usage};
use rune::{
    El, FileDialogOptions, Icon, Key, Pixels, ScrollSpec, TextEdit, Tx, col, row, text, text_input,
};
use rune_kit::{ControlSize, Menu, MenuItem, Placement};

use crate::{
    icons::icon,
    settings::{t, tf, tn},
    state::Ink,
    tabs,
    theme::{ink, kit, menu_kit},
    widgets::{CONTROL, control_inset, is_tight, search_shell, select_trigger as value},
};

pub use components::panel as components_panel;
pub use inspect::{other_sections, property_names, sections};
pub use library::{link_library, refresh_libraries};
pub use recipes::build_section as recipe_section;
pub use styles::{effect_label, picker as style_picker};

macro_rules! icons {
    ($($name:ident $d:literal)*) => {$(
        static $name: Icon = Icon {
            name: concat!("ink-design-", stringify!($name)),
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
    MORE "M5 11A1 1 0 1 1 5 13A1 1 0 1 1 5 11ZM12 11A1 1 0 1 1 12 13A1 1 0 1 1 12 11ZM19 11A1 1 0 1 1 19 13A1 1 0 1 1 19 11Z"
    REFRESH "M19 12A7 7 0 1 1 16.5 6.6M17 3V7H13"
    RETURN "M9 6L4 11L9 16M4 11H14A6 6 0 0 1 20 17V19"
    SOURCE "M10 5H5V19H19V14M14 4H20V10M20 4L11 13"
    BOUND "M10 14L14 10M8.5 11L6 13.5A3.2 3.2 0 0 0 10.5 18L13 15.5M11 8.5L13.5 6A3.2 3.2 0 0 1 18 10.5L15.5 13"
    NUMBER "M9 4L7 20M17 4L15 20M4 9H20M4 15H20"
    LETTERS "M5 8V5H19V8M12 5V19M9 19H15"
    TOGGLE "M8 7H16A5 5 0 0 1 16 17H8A5 5 0 0 1 8 7ZM16 10A2 2 0 1 1 16 14A2 2 0 1 1 16 10Z"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemePanel {
    Sidebar,
    Manager,
}

impl ThemePanel {
    fn prefix(self) -> &'static str {
        match self {
            Self::Sidebar => "",
            Self::Manager => "manager/",
        }
    }
}

/// The one thing being typed in these panels.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Variable(String),
    /// A value of a variable, by position.
    Value(String, usize),
    Axis(ThemePanel, String),
    AxisValue(ThemePanel, String, String),
    NewAxisValue(ThemePanel, String),
    Slot(String),
    Family(String),
    /// A property of a family, by position.
    Property(String, usize),
    /// The value a component has for a family's property.
    Choice(String, String),
    /// A variable's value in a theme, and the code in its color picker.
    Cell(String, Theme),
    CellCode(String, Theme),
    /// A variable's description.
    About(String),
    Style(String),
    StyleAbout(String),
    /// A property of a style.
    StylePart(String, String),
    /// The name of a style made from the selection.
    NewStyle(StyleKind),
    /// The name of an effect recipe, by its ID.
    Recipe(String),
    /// The name of a recipe made from the selected layer.
    NewRecipe,
    MotionStyle(String),
    /// The name of a motion style made from an animation of a layer.
    NewMotion(String, String),
    /// A property of a component, and a text property of an instance.
    Offer(String, String),
    Knob(String, String),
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
    Known {
        /// Whether a refresh would change anything.
        pending: bool,
        review: Vec<ink_model::design::library::LibraryChange>,
        versions: review::Versions,
        /// Layers whose changes a refresh cannot keep.
        lost: Vec<String>,
    },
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
    components: components::State,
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
    /// The last animation that stopped following a motion style, by its layer, its name and the
    /// style.
    left_motion: Option<[String; 3]>,
    /// The folder each saved design was last seen in.
    folders: HashMap<u64, std::path::PathBuf>,
    busy: bool,
    previews: HashMap<(&'static str, bool), Pixels>,
    drawn: bool,
    dark: bool,
    watched: Cell<bool>,
    tokens: tokens::State,
    colors: selection_colors::State,
    manager: manager::State,
    recipe: recipes::State,
    review: Option<review::State>,
    /// What follows each variable and style, with the tab and revision it was read at.
    usage: RefCell<Option<((u64, u64), Rc<Usage>)>>,
}

/// Whether there is an effect style to offer a layer without effects.
pub fn has_effect_styles(s: &Ink) -> bool {
    let mut styles = s.full().design.styles.values();
    styles.any(|style| style.kind == StyleKind::Effects)
}

/// The variable manager and the review of a library, over everything else.
pub fn dialogs(s: &Ink, layer: &mut Vec<El>) {
    manager::build(s, layer);
    review::build(s, layer);
}

/// Follows the tab, and draws previews once someone looks. True when something changed.
pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    let changed = s.ext.design.tab != s.tab_id;
    if changed {
        switched(s);
    }
    if let Some(review) = &s.ext.design.review
        && !s.full().design.libraries.contains_key(&review.library)
    {
        s.ext.design.review = None;
        s.say(t("This library is no longer linked"), "");
    }
    library::follow_folder(s);
    if s.ext.design.watched.replace(false) {
        library::draw_previews(s, tx.scale());
        if s.ext.design.checked.is_none() {
            library::check(s);
        }
    }
    library::keep_checking(s);
    let colors = selection_colors::poll(s);
    components::poll(s, tx) || changed || colors
}

/// Forgets what belonged to the tab that was on screen.
pub fn switched(s: &mut Ink) {
    let state = &mut s.ext.design;
    state.editing = None;
    state.menu = None;
    state.binding = None;
    state.tokens = tokens::State::default();
    state.colors = selection_colors::State::default();
    state.manager = manager::State::default();
    state.recipe = recipes::State::default();
    state.review = None;
    state.left_motion = None;
    if state.tab == s.tab_id {
        return;
    }
    state.tab = s.tab_id;
    state.components = components::State::default();
    state.expanded = None;
    state.held = None;
    state.libraries.clear();
    state.checked = None;
    state.busy = false;
}

pub(crate) fn page_sections(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    let system = &s.full().design;
    let theme = system.base_theme();
    let k = &*kit();
    let mut rows = vec![];
    for (name, variable) in system.variables.iter().take(6) {
        let value = system.resolve(name, &theme).ok();
        let target = name.clone();
        let label = value.map(variables::shown).unwrap_or_default();
        rows.push(
            k.interactive(
                row()
                    .key(format!("page-variable/{name}"))
                    .h(28.)
                    .gap(8.)
                    .items_center()
                    .role("button")
                    .label(name)
                    .help(format!("{name}: {label}")),
            )
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink, tx: &mut Tx| manager::inspect(s, &target, false, tx))
            .child(icon(&BOUND, 14.).color(k.c.icon_muted))
            .child(
                text(name)
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(variables::sample(variable.kind, value))
            .children((variable.kind != ink_model::VariableKind::Color).then(|| {
                text(label)
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
                    .max_w(72.)
                    .truncate()
            })),
        );
    }
    rows.push(button("page-variables", t("Manage variables"), manager::open).h(28.));
    let add = variables::add_menu(
        s,
        layer,
        "page-add-variable",
        small(&crate::icons::PLUS, t("Add variable")),
    );
    let mut sections = vec![
        variables::themes(s, layer, ThemePanel::Sidebar),
        crate::widgets::block("page-variables", "Variables", false, vec![add], rows),
    ];
    for kind in StyleKind::ALL {
        let title = match kind {
            StyleKind::Text => "Text styles",
            StyleKind::Effects => "Effect styles",
        };
        let mut rows = vec![];
        for (name, style) in system
            .styles
            .iter()
            .filter(|(_, style)| style.kind == kind)
            .take(6)
        {
            let target = name.clone();
            let detail = styles::summary(s, style);
            rows.push(
                k.interactive(
                    row()
                        .key(format!("page-style/{name}"))
                        .h(28.)
                        .items_center()
                        .gap(8.)
                        .role("button")
                        .label(name)
                        .help(format!("{name}: {detail}")),
                )
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink, tx: &mut Tx| manager::inspect(s, &target, true, tx))
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .grow(1.)
                        .truncate(),
                )
                .child(
                    text(detail)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .max_w(108.)
                        .truncate(),
                ),
            );
        }
        if rows.is_empty() && kind == StyleKind::Effects {
            continue;
        }
        rows.push(
            button(
                if kind == StyleKind::Text {
                    "page-text"
                } else {
                    "page-effects"
                },
                t("Manage styles"),
                manager::open_styles,
            )
            .h(28.),
        );
        sections.push(crate::widgets::section(title, vec![], rows));
    }
    sections
}

/// Variables, themes, linked libraries and starters.
pub fn panel(s: &Ink, layer: &mut Vec<El>) -> El {
    s.ext.design.watched.set(true);
    // The first section’s rule falls on the one under the panel’s title.
    let mut out = col().w_full().mt(-1.);
    for block in variables::blocks(s, layer) {
        out = out.child(block);
    }
    for block in library::blocks(s, layer) {
        out = out.child(block);
    }
    scrolls("design", s.right_panel_height(), out)
}

fn scrolls(key: &'static str, height: f32, content: El) -> El {
    kit().scroll_bar(
        col()
            .key(key)
            .w_full()
            .max_h(height.max(80.))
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
        What::Offer(..) | What::Knob(..) => properties::typed(s, &what, &typed),
        What::Style(_) | What::StyleAbout(_) | What::StylePart(..) | What::NewStyle(_) => {
            styles::typed(s, &what, &typed)
        }
        What::Recipe(_) | What::NewRecipe => recipes::typed(s, &what, &typed),
        What::MotionStyle(_) | What::NewMotion(..) => motion_styles::typed(s, &what, &typed),
        _ => variables::typed(s, &what, &typed),
    };
    match commands {
        Ok(commands) => {
            let kept = s.apply_from(base, "Edit design system", commands);
            s.ext.design.manager.recolored();
            if kept && let What::Variable(from) | What::Style(from) = &what {
                let state = &mut s.ext.design;
                for expanded in [&mut state.expanded, &mut state.manager.expanded] {
                    if expanded.as_ref() == Some(from) {
                        *expanded = Some(typed.clone());
                    }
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
    neutral_button(label)
        .on_press(press)
        .build(&kit())
        .key(key.to_owned())
        .h(CONTROL)
}

fn neutral_button(label: &str) -> Button {
    crate::widgets::soft_button(label)
        .control_size(ControlSize::Regular)
        .press_on_return(true)
}

/// Text that turns into a field when pressed.
fn editable(s: &Ink, what: What, shown: &str, label: &str) -> El {
    edit_box(s, what, shown, label, CONTROL, control_inset())
}

/// `editable` for a row of a table.
fn editable_cell(s: &Ink, what: What, shown: &str, label: &str) -> El {
    edit_box(s, what, shown, label, 28., 7.)
}

fn edit_box(s: &Ink, what: What, shown: &str, label: &str, height: f32, inset: f32) -> El {
    let k = &*kit();
    let font = if height < CONTROL || is_tight() {
        k.ty.small
    } else {
        k.ty.ui
    };
    let base = row()
        .h(height)
        .min_w(0.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field);
    if let Some(editing) = s.ext.design.editing.as_ref().filter(|e| e.what == what) {
        let input = text_input(&editing.edit, font)
            .key(EDIT)
            .single_line()
            .grow(1.)
            .min_w(0.)
            .px(inset)
            .color(k.c.text_base)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .select_all_on_focus(true)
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
    k.interactive(base.key(format!("{what:?}")).px(inset).role("button"))
        .keyboard_focus_only()
        .label(label)
        .help(label)
        .on_press(move |s: &mut Ink, tx: &mut Tx| start(s, what.clone(), value.clone(), tx))
        .child(
            text(shown)
                .font(font)
                .color(k.c.text_base)
                .truncate()
                .grow(1.),
        )
}

/// Opens a menu from any element.
pub(crate) fn menu(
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
    menu.pour(&menu_kit(), layer)
}

pub(crate) fn item(
    label: impl Into<String>,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> MenuItem {
    MenuItem::new(label).on_select_tx(move |s: &mut Ink, tx| {
        s.ext.design.menu = None;
        press(s, tx);
    })
}

/// A menu's trigger that looks like a small icon button.
pub(crate) fn small(glyph: &'static Icon, label: &str) -> El {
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
    .child(icon(glyph, 16.).color(k.c.icon_muted))
}

fn search_field(
    edit: &TextEdit,
    key: &'static str,
    label: &str,
    lens: impl Fn(&mut Ink) -> &mut TextEdit + 'static,
) -> El {
    search_box(search_input(edit, key, label, lens))
}

/// The input of a search field, for one that also acts on Return.
fn search_input(
    edit: &TextEdit,
    key: &'static str,
    label: &str,
    lens: impl Fn(&mut Ink) -> &mut TextEdit + 'static,
) -> El {
    let k = &*kit();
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
        .on_edit(lens)
}

fn search_box(input: El) -> El {
    search_shell(input).h(28.)
}

// Files

/// A format variables can come from and go to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Css,
    Tokens,
}

impl Format {
    fn dialog(self, title: &str) -> FileDialogOptions {
        let (name, extension) = match self {
            Self::Css => ("CSS", "css"),
            Self::Tokens => ("JSON", "json"),
        };
        FileDialogOptions {
            title: t(title).into(),
            filters: vec![(name.into(), vec![extension.into()])],
            ..FileDialogOptions::default()
        }
    }
}

pub fn import_css(s: &mut Ink, tx: &mut Tx) {
    import(s, tx, Format::Css, "Import CSS variables");
}

pub fn import_tokens(s: &mut Ink, tx: &mut Tx) {
    import(s, tx, Format::Tokens, "Import design tokens");
}

fn import(s: &mut Ink, tx: &mut Tx, format: Format, title: &'static str) {
    let tab = s.tab_id;
    tx.open_file(format.dialog(title), move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => return s.fail(t("The file dialog couldn’t open"), error.to_string()),
        };
        s.link.run(
            move || {
                let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
                if size > 8 * 1024 * 1024 {
                    return Err("The file is larger than 8 MiB".into());
                }
                std::fs::read_to_string(&path).map_err(|e| e.to_string())
            },
            move |s, text: Result<String, String>, _| {
                tabs::with(s, tab, |s| match text {
                    Ok(text) => take(s, &text, format, title),
                    Err(error) => s.fail(t("The file couldn’t be read"), error),
                });
            },
        );
    });
}

fn take(s: &mut Ink, text: &str, format: Format, title: &'static str) {
    let system = &s.full().design;
    let import = match format {
        Format::Css => ink_model::design::css::import(system, text),
        Format::Tokens => ink_model::design::tokens::import(system, text),
    };
    match import {
        Ok(import) if import.variables.is_empty() && import.styles.is_empty() => s.fail(
            t("The file has no variables Ink can use"),
            crate::files::summary(&import.notes),
        ),
        Ok(import) => {
            let (count, styles) = (import.variables.len(), import.styles.len());
            let commands = ink_model::design::css::import_commands(&import);
            if s.finish_drafts() && s.apply(title, commands) {
                let mut told = tn(count, "{0} variable imported", "{0} variables imported");
                if styles > 0 {
                    told = format!("{told}, {}", tn(styles, "{0} style", "{0} styles"));
                }
                s.say(told, crate::files::summary(&import.notes));
            }
        }
        Err(error) => s.fail(t("The file couldn’t be used"), error),
    }
}

pub fn export_css(s: &mut Ink, tx: &mut Tx) {
    export(s, tx, Format::Css, "Export CSS variables");
}

pub fn export_tokens(s: &mut Ink, tx: &mut Tx) {
    export(s, tx, Format::Tokens, "Export design tokens");
}

fn export(s: &mut Ink, tx: &mut Tx, format: Format, title: &str) {
    let doc = s.full();
    let styles = format == Format::Tokens && !doc.design.styles.is_empty();
    if doc.design.variables.is_empty() && !styles {
        return s.fail(t("There are no variables to export"), "");
    }
    let (text, name, extension) = match format {
        Format::Css => (ink_model::design::css::export(doc), "variables.css", "css"),
        Format::Tokens => (
            ink_model::design::tokens::export(doc),
            "design.tokens.json",
            "json",
        ),
    };
    let options = FileDialogOptions {
        file_name: Some(name.into()),
        ..format.dialog(title)
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let mut path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => return s.fail(t("The file dialog couldn’t open"), error.to_string()),
        };
        if path.extension().is_none() {
            path.set_extension(extension);
        }
        s.link.run(
            move || std::fs::write(&path, text).map(|()| path),
            |s, written, _| match written {
                Ok(path) => s.say(t("Variables exported"), path.display().to_string()),
                Err(error) => s.fail(t("The file couldn’t be written"), error.to_string()),
            },
        );
    });
}

fn copy_css(s: &mut Ink, tx: &mut Tx) {
    tx.copy(ink_model::design::css::export(s.full()));
    s.say(t("CSS copied"), "");
}

fn copy_tokens(s: &mut Ink, tx: &mut Tx) {
    tx.copy(ink_model::design::tokens::export(s.full()));
    s.say(t("Design tokens copied"), "");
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
