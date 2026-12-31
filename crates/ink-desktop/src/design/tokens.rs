//! Variables on the controls themselves: what a field follows, the list to choose from, and
//! unlinking it.

use crate::wet::Pours;
use std::{collections::BTreeSet, rc::Rc};

use ink_model::{
    Command, Node, Term, Usage, Variable, VariableKind, is_unitless, property_kind, property_value,
    set_design,
};
use rune::{El, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{Placement, Popover};
use serde_json::json;

use super::{BOUND, button, note, run, search_box, search_input, variables};
use crate::{
    appearance::Field,
    icons,
    icons::icon,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, control_inset, is_tight, mini},
};

/// Rows drawn at once. Searching reaches the rest.
const MOST: usize = 150;

/// What a control edits on the selected layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Property(&'static str),
    Look(Field),
}

impl Subject {
    /// The property on one layer. Stacked paints and effects are kept in different places.
    fn path(self, node: &Node) -> Option<String> {
        match self {
            Self::Property(path) => Some(path.into()),
            Self::Look(field) => field.path(node),
        }
    }

    fn kind(self) -> VariableKind {
        match self {
            Self::Property(path) => property_kind(path).unwrap_or(VariableKind::Number),
            Self::Look(field) => field.variable_kind(),
        }
    }
}

#[derive(Default)]
pub struct State {
    open: Option<Subject>,
    pub search: TextEdit,
}

enum Bound {
    Free,
    One(String),
    Mixed,
}

/// Which variables, styles and layers follow one another, read once per change to the document.
pub fn usage(s: &Ink) -> Rc<Usage> {
    let mut kept = s.ext.design.usage.borrow_mut();
    let now = (s.tab_id, s.revision());
    match &*kept {
        Some((at, usage)) if *at == now => usage.clone(),
        _ => {
            let usage = Rc::new(Usage::of(s.full()));
            *kept = Some((now, usage.clone()));
            usage
        }
    }
}

fn bound(s: &Ink, subject: Subject) -> Bound {
    let mut all = s.selection.iter().map(|id| {
        let node = s.shown().node(id)?;
        node.design.bindings.get(&subject.path(node)?)
    });
    let first = all.next().flatten();
    if !all.all(|other| other == first) {
        return Bound::Mixed;
    }
    first.map_or(Bound::Free, |name| Bound::One(name.clone()))
}

/// Whether any selected layer follows a variable here.
pub fn is_bound(s: &Ink, subject: Subject) -> bool {
    !matches!(bound(s, subject), Bound::Free)
}

pub fn open(s: &mut Ink, subject: Subject, tx: &mut Tx) {
    s.finish_drafts();
    s.cancel_preview();
    s.open = None;
    let state = &mut s.ext.design;
    state.menu = None;
    state.tokens.open = Some(subject);
    state.tokens.search = TextEdit::new("");
    tx.focus(SEARCH, false);
}

pub fn close(s: &mut Ink) {
    s.ext.design.tokens.open = None;
}

/// Makes the selected layers follow a variable, or keep their value without one.
fn bind(s: &mut Ink, subject: Subject, variable: Option<&str>) {
    close(s);
    let ids = s.selection.clone();
    let label = if variable.is_some() {
        "Use variable"
    } else {
        "Stop using variable"
    };
    let paths = paths(s, subject, &ids);
    run(s, label, |doc| {
        let mut commands = vec![];
        for (id, path) in &paths {
            commands.extend(doc.bind(id, path, variable)?);
        }
        Ok(commands)
    });
}

fn paths(s: &Ink, subject: Subject, ids: &[String]) -> Vec<(String, String)> {
    let one = |id: &String| Some((id.clone(), subject.path(s.committed().node(id)?)?));
    ids.iter().filter_map(one).collect()
}

/// Creates a variable with the value the first selected layer has, and uses it on all of them.
fn create(s: &mut Ink, subject: Subject, name: &str) {
    close(s);
    let paths = paths(s, subject, &s.selection);
    let value = paths.first().and_then(|(id, path)| {
        let value = property_value(s.committed().node(id)?, path)?;
        Some((value, is_unitless(path)))
    });
    let Some((value, unitless)) = value else {
        return s.fail(t("This property has no value to make a variable from"), "");
    };
    let kind = subject.kind();
    let variable = Variable {
        unitless: unitless && kind == VariableKind::Number,
        ..Variable::new(kind, value)
    };
    run(s, "Create variable", |doc| {
        if doc.design.variables.contains_key(name) {
            return Err(tf("There is already a variable {0}", &[name]));
        }
        let mut next = doc.clone();
        let made = json!({ "variables": { name: variable } });
        next.design.variables.insert(name.into(), variable);
        let mut commands = vec![set_design(made)];
        for (id, path) in &paths {
            commands.extend(next.bind(id, path, Some(name))?);
        }
        Ok(commands)
    });
}

/// A name nothing uses yet, in the group most variables of the type are in.
pub fn fresh_name(s: &Ink, kind: VariableKind) -> String {
    let base = match kind {
        VariableKind::Color => "color/new",
        VariableKind::Number => "number/new",
        VariableKind::Text => "text/new",
        VariableKind::Boolean => "switch/new",
    };
    variables::unused(base, |name| s.full().design.variables.contains_key(name))
}

// Controls

/// The small button on a field that opens its variables.
fn link(subject: Subject) -> El {
    let k = &*kit();
    let label = t("Use a variable");
    k.interactive(
        row()
            .key(format!("link/{subject:?}"))
            .size(18., crate::theme::space::REGULAR)
            .mr(2.)
            .shrink_by(0.)
            .center()
            .radius(k.radius.xs)
            .role("button")
            .label(label)
            .help(label),
    )
    .keyboard_focus_only()
    .on_press(move |s: &mut Ink, tx: &mut Tx| open(s, subject, tx))
    .child(icon(&BOUND, 12.).color(k.c.text_faint))
}

/// The last part of a variable's name, which is what tells it from its neighbours.
pub fn short(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// A field that can follow a variable. `plain` draws it without one, given the button that opens
/// the list. With a variable the field shows its name instead, and is unlinked before it is edited.
pub fn control(
    s: &Ink,
    layer: &mut Vec<El>,
    subject: Subject,
    label: &'static str,
    plain: impl FnOnce(&mut Vec<El>, El) -> El,
) -> El {
    let bound = bound(s, subject);
    let name = match &bound {
        Bound::Free => {
            let link = popover(s, layer, subject, link(subject), None);
            return plain(layer, link);
        }
        Bound::One(name) => Some(name.as_str()),
        Bound::Mixed => None,
    };
    let trigger = pill(s, subject, label, name);
    popover(s, layer, subject, trigger, name)
}

fn pill(s: &Ink, subject: Subject, label: &'static str, name: Option<&str>) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let theme = s.selection.first().map(|id| s.shown().theme_at(id));
    let value = name
        .zip(theme.as_ref())
        .and_then(|(name, theme)| system.resolve(name, theme).ok());
    let help = match (name, value) {
        (Some(name), Some(value)) => format!("{name}: {}", variables::shown(value)),
        (Some(name), None) => name.to_owned(),
        _ => t("These layers follow different variables").to_owned(),
    };
    let main = k
        .interactive(
            row()
                .key(format!("pill/{subject:?}"))
                .h_full()
                .grow(1.)
                .min_w(0.)
                .pl(control_inset())
                .gap(6.)
                .items_center()
                .radius(k.radius.sm)
                .role("button")
                .label(help.clone())
                .help(help),
        )
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink, tx: &mut Tx| open(s, subject, tx))
        .children((!label.is_empty()).then(|| {
            text(t(label))
                .font(if is_tight() { k.ty.small } else { k.ty.ui })
                .color(ink().on_row.alpha(0.7))
        }))
        .child(variables::sample(subject.kind(), value))
        .child(
            text(name.map_or(t("Mixed"), short).to_owned())
                .font(if is_tight() { k.ty.small } else { k.ty.ui })
                .color(ink().on_row)
                .truncate()
                .grow(1.),
        );
    row()
        .h(CONTROL)
        .w_full()
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().row)
        .child(main)
        .child(
            mini(
                format!("unlink/{subject:?}"),
                &icons::CLOSE,
                "Keep the value and stop using the variable",
                move |s, _| bind(s, subject, None),
            )
            .size(18., crate::theme::space::REGULAR)
            .mr(2.)
            .shrink_by(0.)
            .radius(k.radius.xs),
        )
}

fn popover(
    s: &Ink,
    layer: &mut Vec<El>,
    subject: Subject,
    trigger: El,
    current: Option<&str>,
) -> El {
    let open = s.ext.design.tokens.open == Some(subject);
    let mut popover = Popover::new(format!("tokens/{subject:?}"))
        .label(t("Variables"))
        .open(open)
        .placement(Placement::LeftStart)
        .gutter(10.)
        .padding(8.)
        .trigger(trigger)
        .close_on_escape(true)
        .on_close(close);
    if open {
        // Level with the field, but beside the whole panel so that no field is covered.
        if let Some([_, y, _, height]) = rune::memo::layout(&format!("tokens/{subject:?}-trigger"))
        {
            let width = crate::settings::inspector_width();
            let left = s.view.size[0] - ink().gutter - width;
            popover = popover.anchor_rect([left, y, width, height]);
        }
        let mut body = list(
            s,
            subject.kind(),
            current,
            &BTreeSet::new(),
            move |s, name, _| bind(s, subject, Some(name)),
        );
        let typed = s.ext.design.tokens.search.text.trim().to_owned();
        let free = !typed.is_empty() && !s.full().design.variables.contains_key(&typed);
        let name = if free {
            typed
        } else {
            fresh_name(s, subject.kind())
        };
        let label = tf("Create “{0}” from this value", &[&name]);
        let mut foot = col()
            .gap(4.)
            .pt(6.)
            .border_sides([1., 0., 0., 0.], kit().c.border_base)
            .child(
                button("tokens/create", &label, move |s, _| {
                    create(s, subject, &name);
                })
                .h(28.),
            );
        if !matches!(bound(s, subject), Bound::Free) {
            foot = foot.child(
                button("tokens/unlink", t("Stop using variable"), move |s, _| {
                    bind(s, subject, None);
                })
                .h(28.),
            );
        }
        foot = foot.child(
            button("tokens/manage", t("Manage variables…"), |s, tx| {
                close(s);
                super::manager::open(s, tx);
            })
            .h(28.),
        );
        body = body.child(foot);
        popover = popover.child(body);
    }
    popover.pour_left(&kit(), layer)
}

const SEARCH: &str = "tokens/search";

/// Variables of one type, grouped by name, with a field to search them. Return takes the first.
pub fn list(
    s: &Ink,
    kind: VariableKind,
    current: Option<&str>,
    without: &BTreeSet<String>,
    pick: impl Fn(&mut Ink, &str, &mut Tx) + Clone + 'static,
) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let theme = match s.selection.first() {
        Some(id) if super::manager::is_closed(s) => s.shown().theme_at(id),
        _ => system.base_theme(),
    };
    let query = s.ext.design.tokens.search.text.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(&String, &Variable)> = system
        .variables
        .iter()
        .filter(|(name, variable)| variable.kind == kind && !without.contains(*name))
        .filter(|(name, variable)| {
            let text = format!("{name}\n{}", variable.description).to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .collect();
    let group = |name: &str| {
        name.rsplit_once('/')
            .map_or("", |(place, _)| place)
            .to_owned()
    };
    found.sort_by_cached_key(|(name, _)| (group(name), (*name).clone()));
    let first = found.first().map(|(name, _)| (*name).clone());
    let choose = pick.clone();
    let input = search_input(
        &s.ext.design.tokens.search,
        SEARCH,
        t("Find a variable"),
        |s| &mut s.ext.design.tokens.search,
    );
    let search = search_box(input.on_submit(move |s: &mut Ink, tx: &mut Tx| {
        if let Some(name) = &first {
            choose(s, name, tx);
        }
    }));
    let mut rows = col().w_full().gap(2.);
    if found.is_empty() {
        rows = rows.child(row().px(6.).py(8.).child(note(if words.is_empty() {
            t("There are no variables of this type yet.")
        } else {
            t("No variable has that name.")
        })));
    }
    let more = found.len().saturating_sub(MOST);
    let mut group = None;
    for (name, variable) in found.into_iter().take(MOST) {
        let place = name.rsplit_once('/').map_or("", |(place, _)| place);
        if group != Some(place) && !place.is_empty() {
            rows = rows.child(
                row().px(6.).pt(6.).pb(2.).child(
                    text(place.replace('/', " / "))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
            );
        }
        group = Some(place);
        let value: Option<&Term> = system.resolve(name, &theme).ok();
        let on = current == Some(name.as_str());
        let (wanted, pick) = (name.clone(), pick.clone());
        let help = if variable.description.is_empty() {
            name.clone()
        } else {
            format!("{name}: {}", variable.description)
        };
        let line = row()
            .key(format!("token/{name}"))
            .h(28.)
            .px(6.)
            .gap(8.)
            .items_center()
            .radius(k.radius.sm)
            .role("button")
            .label(name.clone())
            .help(help)
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink, tx: &mut Tx| pick(s, &wanted, tx))
            .child(variables::sample(kind, value))
            .child(
                text(short(name).to_owned())
                    .font(k.ty.ui)
                    .color(if on { ink().on_row } else { k.c.text_base })
                    .truncate()
                    .grow(1.),
            )
            .child(
                text(value.map(variables::shown).unwrap_or_default())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .max_w(96.),
            );
        rows = rows.child(if on {
            line.fill(ink().row)
        } else {
            line.hover(k.c.hover)
        });
    }
    if more > 0 {
        rows = rows.child(note(tn(
            more,
            "{0} more. Type to narrow the list.",
            "{0} more. Type to narrow the list.",
        )));
    }
    col()
        .w(248.)
        .gap(6.)
        .shrink()
        .min_h(0.)
        .child(search)
        .child(
            k.scroll_bar(
                col()
                    .key("tokens/list")
                    .w_full()
                    .max_h(280.)
                    .shrink()
                    .min_h(0.)
                    .scroll(ScrollSpec::default())
                    .child(rows),
            )
            .shrink()
            .min_h(0.),
        )
}

// Edits made elsewhere

/// What layers follow before an edit, to tell when it unlinks something by the way.
pub fn before(s: &Ink, commands: &[Command]) -> Vec<(String, String, String)> {
    let mut layers = BTreeSet::new();
    for command in commands.iter().take(200) {
        match command {
            Command::Update { id, patch } if !patch.contains_key("design") => {
                layers.insert(id.clone());
            }
            Command::Override { id, target, patch } if !patch.contains_key("design") => {
                let node = s.full().nodes.get(id);
                if node.and_then(|node| node.master.as_ref()) == Some(target) {
                    layers.insert(id.clone());
                } else {
                    layers.insert(format!("{id}/{target}"));
                }
            }
            _ => {}
        }
    }
    let shown = s.committed();
    let bindings = layers.into_iter().filter_map(|id| {
        let bindings = &shown.node(&id)?.design.bindings;
        let one = |(path, name): (&String, &String)| (id.clone(), path.clone(), name.clone());
        Some(bindings.iter().map(one).collect::<Vec<_>>())
    });
    bindings.flatten().collect()
}

/// Says which variables an edit took a property away from.
pub fn after(s: &mut Ink, before: Vec<(String, String, String)>) {
    let shown = s.committed();
    let mut lost: Vec<String> = before
        .into_iter()
        .filter(|(id, path, _)| {
            let node = shown.node(id);
            node.is_some_and(|node| !node.design.bindings.contains_key(path))
        })
        .map(|(_, _, name)| name)
        .collect();
    lost.sort();
    lost.dedup();
    if let [first, rest @ ..] = lost.as_slice() {
        let title = if rest.is_empty() {
            tf("Stopped using {0}", &[first])
        } else {
            tf(
                "Stopped using {0} and {1} more",
                &[first, &rest.len().to_string()],
            )
        };
        s.say(title, t("You set the value by hand. Undo links it again."));
    }
}
