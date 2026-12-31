//! The window for a design's variables and styles: a table with a column for each theme.

use crate::wet::Pours;
use std::collections::{BTreeMap, BTreeSet};

use ink_model::{Document, Term, Theme, ThemedValue, Variable, VariableKind, set_design};
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Combobox, ComboboxOption, ComboboxState, Dialog, Hsv, Placement, Popover, ScrollBar,
    SegmentedControl,
    headless::{ColorPicker, Slider},
};
use serde_json::json;

use super::{
    BOUND, MORE, What, editable, editable_cell, export_css, export_tokens, import_css,
    import_tokens, item, menu, note, review, run, search_field, small, start, styles, tokens,
    value, variables,
};
use crate::{
    appearance::{join, split},
    design_files::{self, Token},
    icons,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::mini,
};

/// Rows drawn at once. Searching and groups reach the rest.
const MOST: usize = 250;
/// The least width of a value. More of them than fit scroll sideways.
const VALUE: f32 = 96.;
/// The space at the end of every row, so the columns line up under the dialog's close button.
pub const ROW_END: f32 = 13.;

fn width(s: &Ink) -> f32 {
    (s.view.size[0] - 64.).clamp(560., 1080.)
}

fn is_narrow(s: &Ink) -> bool {
    width(s) < 860.
}

/// Widths of the groups, the names and the use counts.
fn column_widths(s: &Ink) -> [f32; 3] {
    if is_narrow(s) {
        [160., 140., 56.]
    } else {
        [212., 236., 74.]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Variables,
    Styles,
}

/// A value that can link to a variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    /// A variable's value in a theme.
    Variable(String, Theme),
    /// The same value among a variable's unfolded settings.
    Detail(String, Theme),
    /// A property of a style.
    Style(String, String),
}

#[derive(Default)]
pub struct State {
    page: Option<Page>,
    search: TextEdit,
    group: Option<String>,
    /// The theme axis the columns show.
    axis: Option<String>,
    /// The variable or style whose settings are unfolded.
    pub expanded: Option<String>,
    usage: (String, ComboboxState),
    linking: Option<Cell>,
    /// The color being picked, and what the picker shows meanwhile.
    coloring: Option<(String, Theme)>,
    shown: Option<(Hsv, f32)>,
}

pub enum Origin {
    Manager(State),
    Review(review::State),
}

impl Origin {
    pub(crate) fn return_label(&self) -> &'static str {
        match self {
            Self::Review(_) => t("Return to library review"),
            Self::Manager(state) if state.page == Some(Page::Styles) => t("Return to styles"),
            Self::Manager(_) => t("Return to variables"),
        }
    }

    pub(crate) fn restore(self, s: &mut Ink, tx: &mut Tx) {
        match self {
            Self::Manager(state) => state.restore(s, tx),
            Self::Review(state) => state.restore(s, tx),
        }
    }
}

impl State {
    fn restore(self, s: &mut Ink, tx: &mut Tx) {
        crate::extensions::close_drawer(s);
        s.ext.design.menu = None;
        if let Some(name) = &self.expanded {
            let prefix = match self.page {
                Some(Page::Styles) => "style-row",
                _ => "row",
            };
            tx.scroll_into_view(format!("{prefix}/{name}"));
        }
        s.ext.design.manager = self;
        tx.focus(SEARCH, false);
    }

    /// Forgets what a color picker showed, once a code was typed.
    pub fn recolored(&mut self) {
        self.shown = None;
    }
}

fn show(s: &mut Ink, page: Page, tx: &mut Tx) {
    s.finish_drafts();
    // Its list and this one would share the field that names are typed in.
    crate::extensions::close_drawer(s);
    s.cancel_preview();
    s.open = None;
    s.ext.design.menu = None;
    let manager = &mut s.ext.design.manager;
    manager.page = Some(page);
    manager.search = TextEdit::new("");
    tx.focus(SEARCH, false);
}

pub fn open(s: &mut Ink, tx: &mut Tx) {
    show(s, Page::Variables, tx);
}

pub fn open_styles(s: &mut Ink, tx: &mut Tx) {
    show(s, Page::Styles, tx);
}

pub(super) fn inspect(s: &mut Ink, name: &str, style: bool, tx: &mut Tx) {
    show(s, if style { Page::Styles } else { Page::Variables }, tx);
    let manager = &mut s.ext.design.manager;
    manager.group = None;
    manager.search = TextEdit::new(name);
    manager.expanded = Some(name.to_owned());
}

pub fn is_closed(s: &Ink) -> bool {
    s.ext.design.manager.page.is_none()
}

pub fn dialogs_closed(s: &Ink) -> bool {
    is_closed(s) && s.ext.design.review.is_none() && s.token_review.is_none()
}

pub fn close(s: &mut Ink) {
    dismiss_popovers(s);
    s.ext.design.manager.page = None;
}

fn dismiss_popovers(s: &mut Ink) {
    super::finish(s);
    s.cancel_preview();
    let manager = &mut s.ext.design.manager;
    manager.usage = Default::default();
    manager.linking = None;
    manager.coloring = None;
}

/// Unfolds a variable and shows only its group.
pub fn reveal(s: &mut Ink, name: &str) {
    let manager = &mut s.ext.design.manager;
    if manager
        .group
        .as_ref()
        .is_some_and(|group| !within(name, group))
    {
        manager.group = None;
    }
    manager.search = TextEdit::new("");
}

fn within(name: &str, group: &str) -> bool {
    name.strip_prefix(group)
        .is_some_and(|rest| rest.starts_with('/'))
}

const SEARCH: &str = "manager/search";

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(page) = s.ext.design.manager.page else {
        return;
    };
    let k = &*kit();
    let mut popovers = vec![];
    let height = (s.view.size[1] - 72.).clamp(320., 760.);
    let pages = SegmentedControl::new(
        &[t("Variables"), t("Styles")],
        Some(usize::from(page == Page::Styles)),
    )
    .key("manager/page")
    .label(t("Show"))
    .on_pick(|s: &mut Ink, index, _| {
        super::finish(s);
        let page = if index == 0 {
            Page::Variables
        } else {
            Page::Styles
        };
        s.ext.design.manager.page = Some(page);
    })
    .build(k);
    let mut bar = row()
        .w_full()
        .h(44.)
        .shrink_by(0.)
        .pl(16.)
        .pr(ROW_END)
        .gap(8.)
        .items_center()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(pages)
        .child(
            search_field(
                &s.ext.design.manager.search,
                SEARCH,
                t(if page == Page::Styles {
                    "Find a style"
                } else if is_narrow(s) {
                    "Find a variable"
                } else {
                    "Find by name, value or description"
                }),
                |s| &mut s.ext.design.manager.search,
            )
            .grow(1.)
            .min_w(0.),
        );
    if page == Page::Variables {
        bar = bar.children(axis_choice(s, &mut popovers));
        let trigger = small(&icons::PLUS, t("Add variable"));
        bar = bar.child(variables::add_menu(
            s,
            &mut popovers,
            "manager-add",
            trigger,
        ));
    }
    bar = bar.child(menu(
        s,
        &mut popovers,
        "manager-more".into(),
        t("Import and export"),
        small(&MORE, t("Import and export")),
        |menu| {
            menu.item(item(t("Import CSS variables…"), import_css))
                .item(item(t("Export CSS variables…"), export_css))
                .separator()
                .item(item(t("Import design tokens…"), import_tokens))
                .item(item(t("Export design tokens…"), export_tokens))
        },
    ));
    let query = s.ext.design.manager.search.text.to_lowercase();
    let content = match page {
        Page::Variables => variables_page(s, &mut popovers, &query),
        Page::Styles => scroll("manager/styles", {
            let rows = styles::rows(s, &mut popovers, &query);
            col().w_full().pb(12.).children(rows)
        })
        .grow(1.)
        .min_h(0.),
    };
    let body = col().w_full().h(height - 50.).child(bar).child(content);
    Dialog::new("design-manager", t("Variables and styles"))
        .open(true)
        .width(width(s))
        .height(height)
        .body_padded(false)
        .body_scrollable(false)
        .child(body)
        .on_close(close)
        .build(k, layer);
    layer.extend(popovers);
}

fn scroll(key: &'static str, content: El) -> El {
    kit().scroll_bar(
        col()
            .key(key)
            .w_full()
            .h_full()
            .scroll(ScrollSpec::default())
            .child(content),
    )
}

/// The axis with a column for each value: the chosen one, or the first.
fn axis(s: &Ink) -> Option<&String> {
    let themes = &s.full().design.themes;
    let chosen = s.ext.design.manager.axis.as_ref();
    let chosen = chosen.and_then(|axis| themes.get_key_value(axis));
    chosen
        .or_else(|| themes.first_key_value())
        .map(|(axis, _)| axis)
}

fn axis_choice(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let themes = &s.full().design.themes;
    let current = axis(s).filter(|_| themes.len() > 1)?;
    let choice = menu(
        s,
        layer,
        "manager-axis".into(),
        t("Theme to show in columns"),
        value(t("Columns"), current).h(28.),
        |mut menu| {
            for axis in themes.keys() {
                let chosen = axis.clone();
                menu = menu.item(
                    item(axis.clone(), move |s, _| {
                        s.ext.design.manager.axis = Some(chosen.clone());
                    })
                    .checked(axis == current),
                );
            }
            menu
        },
    );
    Some(row().w(168.).child(choice.grow(1.).min_w(0.)))
}

// Variables

/// Groups by the parts of the names, with how many variables are in each.
fn groups(names: impl Iterator<Item = String>) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for name in names {
        for (at, _) in name.match_indices('/') {
            *out.entry(name[..at].to_owned()).or_default() += 1;
        }
    }
    out
}

fn sidebar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let current = s.ext.design.manager.group.as_ref();
    let line = |label: String, depth: usize, count: usize, group: Option<String>| {
        let on = current == group.as_ref();
        let name = label.clone();
        let line = row()
            .key(format!("group/{}", group.as_deref().unwrap_or("")))
            .h(28.)
            .pl(8. + depth as f32 * 12.)
            .pr(8.)
            .gap(6.)
            .items_center()
            .radius(k.radius.sm)
            .role("button")
            .label(name)
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| s.ext.design.manager.group = group.clone())
            .child(
                text(label)
                    .font(k.ty.ui)
                    .color(if on { ink().on_row } else { k.c.text_base })
                    .truncate()
                    .grow(1.),
            )
            .child(
                text(count.to_string())
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            );
        if on {
            line.fill(ink().row)
        } else {
            line.hover(k.c.hover)
        }
    };
    let mut list = col().w_full().gap(2.).child(line(
        t("All variables").into(),
        0,
        system.variables.len(),
        None,
    ));
    for (group, count) in groups(system.variables.keys().cloned()) {
        let depth = group.matches('/').count();
        let label = tokens::short(&group).to_owned();
        list = list.child(line(label, depth, count, Some(group)));
    }
    let list = col()
        .w_full()
        .child(col().w_full().padding(8.).child(list))
        .child(variables::themes(s, layer, super::ThemePanel::Manager).px(16.));
    col()
        .w(column_widths(s)[0])
        .h_full()
        .shrink_by(0.)
        .border_sides([0., 1., 0., 0.], k.c.border_base)
        .child(scroll("manager/groups", list))
}

/// What a column stands for. The first value of an axis is the default one, unless a variable
/// names it.
fn column(variable: &Variable, axis: Option<&String>, value: &str, first: bool) -> Theme {
    let Some(axis) = axis else {
        return Theme::new();
    };
    let own = Theme::from([(axis.clone(), value.to_owned())]);
    let named = variable.values.iter().any(|entry| entry.theme == own);
    if first && !named { Theme::new() } else { own }
}

fn variables_page(s: &Ink, layer: &mut Vec<El>, query: &str) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let [side, name_width, used_width] = column_widths(s);
    let axis = axis(s);
    let values: Vec<String> = match axis {
        Some(axis) => system.themes[axis].clone(),
        None => vec![t("Value").into()],
    };
    let head = |label: &str| {
        text(label.to_owned())
            .font(k.ty.small_medium)
            .color(k.c.text_muted)
            .truncate()
    };
    let mut titles = row()
        .w_full()
        .h(30.)
        .shrink_by(0.)
        .pl(8.)
        .pr(ROW_END)
        .gap(8.)
        .items_center()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(head(t("Name")).w(name_width + 26.));
    for (index, value) in values.iter().enumerate() {
        let label = if axis.is_some() && index == 0 {
            tf("{0} (default)", &[value])
        } else {
            value.clone()
        };
        titles = titles.child(head(&label).pl(8.).grow(1.).flex_basis(0.).min_w(VALUE));
    }
    titles = titles
        .child(head(t("Used")).w(used_width))
        .child(el().w(22.));
    let least = 72. + ROW_END + name_width + used_width + (VALUE + 8.) * values.len() as f32;

    let words: Vec<&str> = query.split_whitespace().collect();
    let group = s.ext.design.manager.group.as_ref();
    let theme = system.base_theme();
    let mut rows = col().w_full().pb(12.);
    let mut found = 0;
    let mut last = None;
    // Ones without a group come first, so they don't seem to belong to the group above them.
    let place = |name: &str| {
        name.rsplit_once('/')
            .map_or("", |(place, _)| place)
            .to_owned()
    };
    let mut all: Vec<_> = system.variables.iter().collect();
    all.sort_by_cached_key(|(name, _)| (place(name), (*name).clone()));
    for (name, variable) in all {
        if group.is_some_and(|group| !within(name, group)) {
            continue;
        }
        if !words.is_empty() {
            let shown = system.resolve(name, &theme).map(variables::shown);
            let targets = variable.aliases().collect::<Vec<_>>().join("\n");
            let text = [
                name,
                variable.description.as_str(),
                &shown.unwrap_or_default(),
                &targets,
            ];
            let text = text.join("\n").to_lowercase();
            if !words.iter().all(|word| text.contains(word)) {
                continue;
            }
        }
        found += 1;
        if found > MOST {
            continue;
        }
        let place = name.rsplit_once('/').map_or("", |(place, _)| place);
        if last != Some(place) && !place.is_empty() {
            rows = rows.child(
                row()
                    .key(format!("place/{place}"))
                    .px(8.)
                    .pt(12.)
                    .pb(4.)
                    .child(head(&place.replace('/', " / "))),
            );
        }
        last = Some(place);
        rows = rows.child(line(s, layer, name, variable, axis, &values));
    }
    if system.variables.is_empty() {
        rows = rows.child(row().px(8.).py(16.).child(note(t(
            "A variable is a value many layers share. Change it once and all of them follow.",
        ))));
    } else if found == 0 {
        rows = rows.child(
            row()
                .px(8.)
                .py(16.)
                .child(note(t("No variable has that name."))),
        );
    } else if found > MOST {
        rows = rows.child(row().px(8.).py(12.).child(note(tn(
            found - MOST,
            "{0} more. Type to narrow the list.",
            "{0} more. Type to narrow the list.",
        ))));
    }
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(sidebar(s, layer))
        .child(
            row()
                .key("manager/table")
                .h_full()
                .grow(1.)
                .min_w(0.)
                .scroll_xy()
                .child(
                    col()
                        .w(least.max(width(s) - side))
                        .child(titles.sticky_top(0.).fill(k.c.layer_01))
                        .child(rows),
                )
                .scroll_bars_xy(k),
        )
}

fn line(
    s: &Ink,
    layer: &mut Vec<El>,
    name: &str,
    variable: &Variable,
    axis: Option<&String>,
    values: &[String],
) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let token = design_files::token(&s.owner, name, variable);
    let linked = variables::is_linked(system, name) || matches!(token, Some(Token::Computed(_)));
    let open = s.ext.design.manager.expanded.as_deref() == Some(name);
    let resolved = system.resolve(name, &system.base_theme()).ok();
    // Values for other axes, or for several at once, only show when the row is unfolded.
    let columns: Vec<Theme> = values
        .iter()
        .enumerate()
        .map(|(index, value)| column(variable, axis, value, index == 0))
        .collect();
    let hidden = variable
        .values
        .iter()
        .filter(|entry| !entry.theme.is_empty() && !columns.contains(&entry.theme))
        .count();
    let mut label = col().w(column_widths(s)[1]).min_w(0.).child(if linked {
        row().h(28.).px(8.).items_center().child(
            text(name.to_owned())
                .font(k.ty.small)
                .color(k.c.text_base)
                .truncate(),
        )
    } else {
        editable_cell(s, What::Variable(name.into()), name, t("Variable name"))
            .fill(k.c.bg_base.alpha(0.))
    });
    if !open && (hidden > 0 || !variable.description.is_empty()) {
        let quiet = |shown: String| text(shown).font(k.ty.small).color(k.c.text_muted);
        let mut about = row().gap(8.).px(8.).pb(4.);
        if !variable.description.is_empty() {
            about = about.child(quiet(variable.description.clone()).truncate());
        }
        if hidden > 0 {
            let count = tn(hidden, "{0} more value", "{0} more values");
            about = about.child(quiet(count).shrink_by(0.));
        }
        label = label.child(about);
    }
    let toggled = name.to_owned();
    let fold = k
        .interactive(
            row()
                .key(format!("unfold/{name}"))
                .size(22., 28.)
                .shrink_by(0.)
                .center()
                .radius(k.radius.sm)
                .role("button")
                .expanded(open)
                .label(t("Show every value"))
                .help(t("Show every value")),
        )
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| {
            let expanded = &mut s.ext.design.manager.expanded;
            *expanded = (expanded.as_deref() != Some(&toggled)).then(|| toggled.clone());
        })
        .child(variables::sample(variable.kind, resolved));
    let mut head = row()
        .w_full()
        .min_h(34.)
        .pl(8.)
        .pr(ROW_END)
        .py(4.)
        .gap(8.)
        .items_start()
        .child(row().gap(4.).child(fold).child(label));
    for (index, theme) in columns.into_iter().enumerate() {
        let shown = column_theme(system.base_theme(), axis, &values[index]);
        let inherited_input = matches!(token, Some(Token::Input)) && !theme.is_empty();
        let mut value = cell(
            s,
            layer,
            name,
            variable,
            &theme,
            &shown,
            linked || inherited_input,
        );
        if let Some(Token::Computed(id)) = token
            && let Some(input) = design_files::input_for(id, &values[index])
            && let Some((target, _)) = system.variables.get_key_value(&input).or_else(|| {
                system
                    .variables
                    .iter()
                    .find(|(_, v)| v.origin.as_ref() == Some(&input))
            })
        {
            let target = target.clone();
            value = press(value.help(target.clone()), name, &theme, move |s, _| {
                dismiss_popovers(s);
                let manager = &mut s.ext.design.manager;
                manager.group = None;
                manager.search = TextEdit::new(&target);
                manager.expanded = Some(target.clone());
            });
        }
        head = head.child(value.grow(1.).flex_basis(0.).min_w(VALUE));
    }
    let reach = tokens::usage(s).reach(name);
    let layers = reach.layers().into_iter().map(str::to_owned).collect();
    head = head.child(used(s, layer, name, layers)).child(
        row()
            .h(28.)
            .items_center()
            .child(more(s, layer, name, variable, linked)),
    );
    let mut out = col()
        .key(format!("row/{name}"))
        .w_full()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(head);
    if open {
        out = out.child(
            col()
                .key("detail")
                .w_full()
                .pl(33.)
                .pr(ROW_END)
                .pb(8.)
                .child(variables::detail(s, layer, name, variable)),
        );
    }
    out
}

fn column_theme(mut theme: Theme, axis: Option<&String>, value: &str) -> Theme {
    if let Some(axis) = axis {
        theme.insert(axis.clone(), value.to_owned());
    }
    theme
}

/// One value of a variable. Text and numbers are typed in place, colors open a picker, and the
/// button at the end links to another variable.
fn cell(
    s: &Ink,
    layer: &mut Vec<El>,
    name: &str,
    variable: &Variable,
    theme: &Theme,
    shown: &Theme,
    linked: bool,
) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let own = variable.values.iter().find(|entry| entry.theme == *theme);
    let term = own
        .map(|entry| &entry.value)
        .or_else(|| variable.pick(shown));
    let resolved = system.resolve(name, shown).ok();
    let inherited = own.is_none();
    let color = if inherited {
        k.c.text_faint
    } else {
        k.c.text_base
    };
    let words = |shown: String| {
        text(shown)
            .font(k.ty.small)
            .color(color)
            .truncate()
            .grow(1.)
    };
    let base = || {
        row()
            .h(28.)
            .px(8.)
            .gap(6.)
            .grow(1.)
            .min_w(0.)
            .items_center()
            .radius(k.radius.sm)
    };
    let target = Cell::Variable(name.into(), theme.clone());
    let what = What::Cell(name.into(), theme.clone());
    if s.ext
        .design
        .editing
        .as_ref()
        .is_some_and(|e| e.what == what)
    {
        return row()
            .gap(2.)
            .items_center()
            .child(editable_cell(s, what, "", t("Value")).grow(1.))
            .child(alias_button(s, layer, target, variable.kind, None));
    }
    let main = match term {
        Some(Term::Alias(alias)) => base()
            .help(alias.alias.clone())
            .child(variables::sample(variable.kind, resolved))
            .child(words(format!("→ {}", alias.alias))),
        Some(Term::Boolean(on)) => {
            let (name, theme, on) = (name.to_owned(), theme.clone(), *on);
            base().child(
                k.disabled_dim(
                    crate::widgets::switch(on, t("Value"))
                        .disabled(linked)
                        .on_toggle(move |s: &mut Ink| {
                            set(s, &name, &theme, Term::Boolean(!on));
                        })
                        .build(),
                    linked,
                ),
            )
        }
        Some(term) => {
            let shown = variables::shown(term);
            let mut field = base();
            if variable.kind == VariableKind::Color {
                field = field.child(variables::sample(variable.kind, resolved));
            }
            field.child(words(shown))
        }
        None => base(),
    };
    if linked {
        return main;
    }
    let main = match term {
        Some(Term::Alias(_)) => {
            let target = target.clone();
            press(main, name, theme, move |s, tx| link(s, target.clone(), tx))
        }
        Some(Term::Text(code)) if variable.kind == VariableKind::Color => {
            return row()
                .gap(2.)
                .items_center()
                .child(
                    color_cell(s, layer, name, theme, code, main)
                        .grow(1.)
                        .min_w(0.),
                )
                .child(alias_button(s, layer, target, variable.kind, None));
        }
        Some(Term::Boolean(_)) => main,
        Some(term) => {
            let before = variables::shown(term);
            press(main, name, theme, move |s, tx| {
                start(s, what.clone(), before.clone(), tx);
            })
        }
        None => main,
    };
    let current = match term {
        Some(Term::Alias(alias)) => Some(alias.alias.as_str()),
        _ => None,
    };
    row().gap(2.).items_center().child(main).child(alias_button(
        s,
        layer,
        target,
        variable.kind,
        current,
    ))
}

fn press(main: El, name: &str, theme: &Theme, act: impl Fn(&mut Ink, &mut Tx) + 'static) -> El {
    main.key(format!("cell/{name}/{theme:?}"))
        .role("button")
        .label(t("Value"))
        .hover(kit().c.hover)
        .keyboard_focus_only()
        .on_press(act)
}

fn color_cell(s: &Ink, layer: &mut Vec<El>, name: &str, theme: &Theme, code: &str, main: El) -> El {
    let k = &*kit();
    let here = (name.to_owned(), theme.clone());
    let open = s.ext.design.manager.coloring.as_ref() == Some(&here);
    let spot = here.clone();
    let trigger = press(main, name, theme, move |s, _| {
        super::finish(s);
        let manager = &mut s.ext.design.manager;
        manager.shown = None;
        manager.coloring = (manager.coloring.as_ref() != Some(&spot)).then(|| spot.clone());
    });
    let mut popover = Popover::new(format!("variable-color/{name}/{theme:?}"))
        .label(t("Colour"))
        .open(open)
        .placement(Placement::BottomStart)
        .padding(12.)
        .trigger(trigger)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| {
            super::finish(s);
            s.cancel_preview();
            s.ext.design.manager.coloring = None;
        });
    if open {
        let (hsv, alpha) = s.ext.design.manager.shown.unwrap_or_else(|| split(code));
        let (a, b, c) = (here.clone(), here.clone(), here.clone());
        let picker = crate::widgets::color_picker(
            ColorPicker::new(hsv)
                .on_change(move |s: &mut Ink, hsv, _| pick(s, &a, (hsv, alpha), false))
                .on_commit(move |s: &mut Ink, hsv, _| pick(s, &b, (hsv, alpha), true))
                .on_cancel(|s: &mut Ink, _, _| {
                    s.ext.design.manager.shown = None;
                    s.cancel_preview();
                }),
            208.,
            140.,
        );
        let opacity = crate::widgets::labeled_slider(
            Slider::new("variable-alpha", alpha)
                .value_text(format!("{}%", (alpha * 100.).round()))
                .on_change(move |s: &mut Ink, alpha, done| pick(s, &c, (hsv, alpha), done)),
            t("Strength"),
        );
        let shown = join((hsv, alpha));
        let what = What::CellCode(name.into(), theme.clone());
        popover = popover.child(col().w(208.).gap(12.).child(picker).child(opacity).child(
            editable(s, what, &shown, t("Colour code, CSS name, rgb() or hsl()")),
        ));
    }
    popover.pour(k, layer)
}

fn pick(s: &mut Ink, (name, theme): &(String, Theme), color: (Hsv, f32), done: bool) {
    s.ext.design.manager.shown = Some(color);
    let term = Term::Text(join(color));
    if done {
        set(s, name, theme, term);
    } else if let Ok(commands) = write(s.full(), name, theme, term) {
        s.preview(commands);
    }
}

/// Commands that give a variable a value in a theme.
pub fn write(
    doc: &Document,
    name: &str,
    theme: &Theme,
    value: Term,
) -> Result<Vec<ink_model::Command>, String> {
    let variable = doc.design.variables.get(name);
    let mut variable = variable
        .cloned()
        .ok_or_else(|| tf("There is no variable {0}", &[name]))?;
    match variable.values.iter_mut().find(|v| v.theme == *theme) {
        Some(entry) => entry.value = value,
        None => variable.values.push(ThemedValue {
            value,
            theme: theme.clone(),
        }),
    }
    variable.values.sort_by_key(|entry| entry.theme.len());
    Ok(vec![set_design(json!({ "variables": { name: variable } }))])
}

fn set(s: &mut Ink, name: &str, theme: &Theme, value: Term) {
    run(s, "Change variable", |doc| write(doc, name, theme, value));
}

// Links

fn link(s: &mut Ink, cell: Cell, tx: &mut Tx) {
    super::finish(s);
    s.ext.design.menu = None;
    s.ext.design.tokens.search = TextEdit::new("");
    s.ext.design.manager.linking = Some(cell);
    tx.focus("tokens/search", false);
}

/// The button that links a value to a variable, with the list it opens.
pub fn alias_button(
    s: &Ink,
    layer: &mut Vec<El>,
    cell: Cell,
    kind: VariableKind,
    current: Option<&str>,
) -> El {
    let open = s.ext.design.manager.linking.as_ref() == Some(&cell);
    let wanted = cell.clone();
    let trigger = mini(
        format!("alias/{cell:?}"),
        &BOUND,
        "Use another variable",
        move |s, tx| link(s, wanted.clone(), tx),
    );
    let mut popover = Popover::new(format!("alias-list/{cell:?}"))
        .label(t("Variables"))
        .open(open)
        .placement(Placement::BottomEnd)
        .padding(8.)
        .trigger(trigger)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.ext.design.manager.linking = None);
    if open {
        // Leave out what would lead back here.
        let without: BTreeSet<String> = match &cell {
            Cell::Variable(name, _) | Cell::Detail(name, _) => {
                let usage = tokens::usage(s);
                let followers = usage.followers(name).map(str::to_owned);
                std::iter::once(name.clone()).chain(followers).collect()
            }
            Cell::Style(..) => BTreeSet::new(),
        };
        let wanted = cell.clone();
        let mut body = tokens::list(s, kind, current, &without, move |s, to, _| {
            s.ext.design.manager.linking = None;
            match &wanted {
                Cell::Variable(name, theme) | Cell::Detail(name, theme) => {
                    set(s, name, theme, Term::alias(to));
                }
                Cell::Style(name, path) => styles::set(s, name, path, &Term::alias(to)),
            }
        });
        if let (Cell::Variable(name, theme) | Cell::Detail(name, theme), Some(_)) = (&cell, current)
        {
            let (name, theme) = (name.clone(), theme.clone());
            let keep = super::button("alias/keep", t("Stop using variable"), move |s, _| {
                s.ext.design.manager.linking = None;
                let system = &s.full().design;
                let shown = column_all(system.base_theme(), &theme);
                if let Ok(value) = system.resolve(&name, &shown).cloned() {
                    set(s, &name, &theme, value);
                }
            });
            body = body.child(keep.h(28.));
        }
        popover = popover.child(body);
    }
    popover.pour(&kit(), layer)
}

fn column_all(mut theme: Theme, more: &Theme) -> Theme {
    theme.extend(more.clone());
    theme
}

// Rows

/// How many layers something is used on, with a way to each of them.
pub fn used(s: &Ink, layer: &mut Vec<El>, name: &str, layers: Vec<String>) -> El {
    let k = &*kit();
    let column = row()
        .w(column_widths(s)[2])
        .h(28.)
        .shrink_by(0.)
        .items_center();
    if layers.is_empty() {
        return column.child(text(t("Unused")).font(k.ty.small).color(k.c.text_faint));
    }
    let count = tn(layers.len(), "{0} layer", "{0} layers");
    let trigger = k
        .interactive(
            row()
                .key(format!("usage-button/{name}"))
                .h(28.)
                .px(6.)
                .items_center()
                .radius(k.radius.sm)
                .focusable(true)
                .focus_ring(2., 1., k.c.border_focus)
                .role("button"),
        )
        .keyboard_focus_only()
        .press_on_return()
        .label(t("Show where it is used"))
        .help(t("Show where it is used"))
        .child(
            text(count)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    let manager = &s.ext.design.manager;
    let key = match manager.page {
        Some(Page::Variables) => format!("used/variable/{name}"),
        Some(Page::Styles) => format!("used/style/{name}"),
        None => format!("used/{name}"),
    };
    let (active, picker) = &manager.usage;
    let closed = ComboboxState::default();
    let state = if active == &key { picker } else { &closed };
    let mut options = Vec::new();
    if state.is_open() {
        for id in layers {
            let label = s
                .resting_node(&id)
                .filter(|node| !node.name.is_empty())
                .map_or(id.as_str(), |node| node.name.as_str());
            options.push(ComboboxOption::new(&id, label));
        }
    }
    let name = name.to_owned();
    let trigger = Combobox::new(key.clone(), state, &options, move |s: &mut Ink| {
        let usage = &mut s.ext.design.manager.usage;
        if usage.0 != key {
            *usage = (key.clone(), ComboboxState::default());
        }
        &mut usage.1
    })
    .label(t("Show where it is used"))
    .search_label(t("Find a layer"))
    .search_placeholder(t("Find a layer"))
    .empty_message(t("No matching layers"))
    .placement(Placement::BottomEnd)
    .show_check(false)
    .trigger(trigger)
    .on_choose(move |s, id, tx| inspect_usage(s, &name, id, tx))
    .build(k, layer);
    column.child(trigger.ml(-6.))
}

fn inspect_usage(s: &mut Ink, name: &str, id: &str, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    dismiss_popovers(s);
    let origin = if let Some(mut review) = s.ext.design.review.take() {
        review.selected = Some(name.to_owned());
        Origin::Review(review)
    } else {
        let mut manager = std::mem::take(&mut s.ext.design.manager);
        manager.expanded = Some(name.to_owned());
        Origin::Manager(manager)
    };
    crate::extensions::history::inspect_usage(s, id, origin, tx);
}

fn more(s: &Ink, layer: &mut Vec<El>, name: &str, variable: &Variable, linked: bool) -> El {
    menu(
        s,
        layer,
        format!("variable-more/{name}"),
        t("More"),
        small(&MORE, t("More")),
        |mut menu| {
            let (from, copy) = (name.to_owned(), variable.clone());
            menu = menu.item(item(t("Duplicate"), move |s, _| duplicate(s, &from, &copy)));
            if linked {
                return menu;
            }
            let (about, before) = (name.to_owned(), variable.description.clone());
            menu = menu.item(item(t("Edit description…"), move |s, tx| {
                s.ext.design.manager.expanded = Some(about.clone());
                start(s, What::About(about.clone()), before.clone(), tx);
            }));
            if variable.kind == VariableKind::Number {
                let (name, on) = (name.to_owned(), variable.unitless);
                menu = menu.item(
                    item(t("Without px in CSS"), move |s, _| {
                        variables::edit(s, "Change variable", &name, |variable| {
                            variable.unitless = !on;
                        });
                    })
                    .checked(on),
                );
            }
            let gone = name.to_owned();
            menu.separator().item(
                item(
                    t("Delete, and keep the values where it is used"),
                    move |s, _| {
                        run(s, "Delete variable", |doc| doc.delete_variable(&gone));
                    },
                )
                .danger(true),
            )
        },
    )
}

fn duplicate(s: &mut Ink, from: &str, variable: &Variable) {
    let base = tf("{0} copy", &[tokens::short(from)]);
    let base = match from.rsplit_once('/') {
        Some((group, _)) => format!("{group}/{base}"),
        None => base,
    };
    let name = variables::unused(&base, |name| s.full().design.variables.contains_key(name));
    let copy = Variable {
        origin: None,
        ..variable.clone()
    };
    let change = json!({ "variables": { name.as_str(): copy } });
    if run(s, "Duplicate variable", |_| Ok(vec![set_design(change)])) {
        reveal(s, &name);
    }
}

/// The group new variables go in, when one is chosen.
pub fn group_for(s: &Ink) -> Option<&str> {
    let manager = &s.ext.design.manager;
    manager.page.and(manager.group.as_deref())
}
