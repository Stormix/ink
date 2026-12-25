//! Variables and theme axes: the first part of the design system panel.

use ink_model::{
    Command, DesignSystem, Term, Theme, ThemeChange, ThemedValue, Variable, VariableKind,
    parse_color, set_design,
};
use rune::{El, Icon, col, el, icon, row, text};
use rune_kit::Switch;
use serde_json::json;

use super::{
    LETTERS, MORE, NUMBER, State, TOGGLE, What, button, copy_css, copy_tokens, editable, export_css,
    export_tokens, import_css, import_tokens, item, manager, menu, note, run, search_input, small,
    start, value,
};
use crate::{
    icons,
    overlay::number,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, is_tight, mini, search_shell, section},
};

pub fn blocks(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    vec![themes(s, layer), list(s, layer)]
}

/// A name nothing uses yet.
pub fn unused(base: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base} {n}")))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

// Themes

fn change_theme(s: &mut Ink, label: &str, change: ThemeChange) -> bool {
    run(s, label, |doc| doc.change_theme(&change))
}

/// The document's theme axes. The editor's own look is a preference and separate from these.
pub fn themes(s: &Ink, layer: &mut Vec<El>) -> El {
    let system = &s.full().design;
    let base = system.base_theme();
    let add = menu(
        s,
        layer,
        "add-theme".into(),
        t("Add theme"),
        small(&icons::PLUS, t("Add theme")),
        |mut menu| {
            let kinds: [(&str, &str, &[&str]); 3] = [
                ("Light and dark", "mode", &["light", "dark"]),
                ("Desktop and phone", "device", &["desktop", "phone"]),
                ("Something else", "theme", &["default", "alternate"]),
            ];
            for (label, axis, values) in kinds {
                menu = menu.item(item(t(label), move |s, _| {
                    let name = unused(axis, |name| s.full().design.themes.contains_key(name));
                    let values = values.iter().map(|value| (*value).to_owned()).collect();
                    change_theme(s, "Add theme", ThemeChange::Axis { name, values });
                }));
            }
            menu
        },
    );
    let mut body = vec![];
    if system.themes.is_empty() {
        body.push(note(t(
            "Themes give this design’s variables a value for each situation, such as light and dark.",
        )));
    }
    for (axis, values) in &system.themes {
        let current = base.get(axis).map_or("", String::as_str);
        let adding = What::NewAxisValue(axis.clone());
        let editing = s.ext.design.editing.as_ref().map(|editing| &editing.what);
        let side = match editing {
            Some(What::AxisValue(of, value)) if of == axis => editable(
                s,
                What::AxisValue(axis.clone(), value.clone()),
                value,
                t("Theme value"),
            ),
            Some(what) if *what == adding => editable(s, adding, "", t("New theme value")),
            _ => axis_menu(s, layer, axis, values, current),
        };
        body.push(
            row()
                .key(format!("axis/{axis}"))
                .flex_wrap()
                .gap(8.)
                .child(
                    row().grow(1.).min_w(80.).child(
                        editable(s, What::Axis(axis.clone()), axis, t("Theme name")).grow(1.),
                    ),
                )
                .child(side.grow(1.).min_w(80.)),
        );
    }
    section("Document themes", vec![add], body)
}

fn axis_menu(s: &Ink, layer: &mut Vec<El>, axis: &str, values: &[String], current: &str) -> El {
    let axis = axis.to_owned();
    menu(
        s,
        layer,
        format!("axis-menu/{axis}"),
        t("Theme values"),
        value("", current),
        |mut menu| {
            for value in values {
                let (axis, chosen) = (axis.clone(), value.clone());
                menu = menu.item(
                    item(value.clone(), move |s, _| {
                        let theme = json!({ "theme": { axis.as_str(): chosen } });
                        run(s, "Change theme", |_| Ok(vec![set_design(theme)]));
                    })
                    .checked(value == current),
                );
            }
            let (adding, renaming, removing) = (axis.clone(), axis.clone(), axis.clone());
            let (from, gone) = (current.to_owned(), current.to_owned());
            menu = menu
                .separator()
                .item(item(t("Add value…"), move |s, tx| {
                    start(s, What::NewAxisValue(adding.clone()), String::new(), tx);
                }))
                .item(item(tf("Rename {0}…", &[current]), move |s, tx| {
                    let what = What::AxisValue(renaming.clone(), from.clone());
                    start(s, what, from.clone(), tx);
                }));
            if values.len() > 1 {
                menu = menu.item(
                    item(tf("Delete {0}", &[current]), move |s, _| {
                        let mut values = s.full().design.themes[&removing].clone();
                        values.retain(|value| *value != gone);
                        let name = removing.clone();
                        change_theme(s, "Delete theme value", ThemeChange::Axis { name, values });
                    })
                    .danger(true),
                );
            }
            menu.item(
                item(tf("Delete theme {0}", &[&axis]), move |s, _| {
                    let name = axis.clone();
                    change_theme(s, "Delete theme", ThemeChange::RemoveAxis { name });
                })
                .danger(true),
            )
        },
    )
}

// Variables

fn glyph(kind: VariableKind) -> &'static Icon {
    match kind {
        VariableKind::Color => &icons::ELLIPSE,
        VariableKind::Number => &NUMBER,
        VariableKind::Text => &LETTERS,
        VariableKind::Boolean => &TOGGLE,
    }
}

pub fn shown(term: &Term) -> String {
    match term {
        Term::Number(value) => number(*value),
        Term::Boolean(true) => t("On").into(),
        Term::Boolean(false) => t("Off").into(),
        other => other.to_string(),
    }
}

/// The color of a resolved value, or the glyph of its type.
pub fn sample(kind: VariableKind, value: Option<&Term>) -> El {
    let k = &*kit();
    match (kind, value) {
        (VariableKind::Color, Some(Term::Text(color))) => el()
            .size(14., 14.)
            .shrink_by(0.)
            .radius(k.radius.xs)
            .fill(rune::color::hex(color).unwrap_or(k.c.layer_03))
            .border(1., k.c.white.alpha(0.18)),
        _ => icon(glyph(kind), 14.).color(k.c.icon_muted),
    }
}

pub fn is_linked(system: &DesignSystem, name: &str) -> bool {
    system
        .libraries
        .values()
        .any(|link| link.variables.iter().any(|variable| variable == name))
}

/// Offers the types a new variable can have.
pub fn add_menu(s: &Ink, layer: &mut Vec<El>, key: &str, trigger: El) -> El {
    menu(
        s,
        layer,
        key.into(),
        t("Add variable"),
        trigger,
        |mut menu| {
            for (label, kind) in [
                ("Color", VariableKind::Color),
                ("Number", VariableKind::Number),
                ("Text", VariableKind::Text),
                ("On or off", VariableKind::Boolean),
            ] {
                menu = menu
                    .item(item(t(label), move |s, tx| add_variable(s, kind, tx)).icon(glyph(kind)));
            }
            menu
        },
    )
}

fn list(s: &Ink, layer: &mut Vec<El>) -> El {
    let system = &s.full().design;
    let theme = system.base_theme();
    let add = add_menu(
        s,
        layer,
        "add-variable",
        small(&icons::PLUS, t("Add variable")),
    );
    let more = menu(
        s,
        layer,
        "variables-more".into(),
        t("More"),
        small(&MORE, t("More")),
        |menu| {
            menu.item(item(t("Import CSS variables…"), import_css))
                .item(item(t("Export CSS variables…"), export_css))
                .item(item(t("Copy as CSS"), copy_css))
                .separator()
                .item(item(t("Import design tokens…"), import_tokens))
                .item(item(t("Export design tokens…"), export_tokens))
                .item(item(t("Copy as design tokens"), copy_tokens))
        },
    );
    if system.variables.is_empty() {
        let body = vec![
            note(t(
                "A variable is a value many layers share. Change it once and all of them follow.",
            )),
            button("import-css", t("Import CSS variables…"), import_css),
            button("import-tokens", t("Import design tokens…"), import_tokens),
        ];
        return section("Variables", vec![more, add], body);
    }
    let State {
        filter, expanded, ..
    } = &s.ext.design;
    let mut body = vec![
        button("open-manager", t("Open variables and styles"), manager::open),
        search_shell(search_input(filter, "design/filter", t("Find a variable"), |s| {
            &mut s.ext.design.filter
        })),
    ];
    let mut rows = col().w_full().gap(1.);
    let wanted = filter.text.trim().to_lowercase();
    let mut found = 0;
    for (name, variable) in &system.variables {
        if !name.to_lowercase().contains(&wanted) {
            continue;
        }
        found += 1;
        // A long list stays quick to draw, and the filter reaches the rest.
        if found > 200 {
            continue;
        }
        let open = expanded.as_ref() == Some(name);
        rows = rows.child(line(system, &theme, name, variable, open));
        if open {
            rows = rows.child(detail(s, layer, name, variable).pt(7.));
        }
    }
    if found == 0 {
        body.push(note(t("No variable has that name.")));
    } else {
        body.push(rows);
        if found > 200 {
            body.push(note(tn(
                found - 200,
                "{0} more. Type to narrow the list.",
                "{0} more. Type to narrow the list.",
            )));
        }
    }
    section("Variables", vec![more, add], body)
}

/// Creates a variable and shows it, ready to be named.
fn add_variable(s: &mut Ink, kind: VariableKind, tx: &mut rune::Tx) {
    let (base, value) = match kind {
        VariableKind::Color => ("color", Term::Text("#387FFC".into())),
        VariableKind::Number => ("number", Term::Number(16.)),
        VariableKind::Text => ("text", Term::Text("Text".into())),
        VariableKind::Boolean => ("switch", Term::Boolean(true)),
    };
    let base = match manager::group_for(s) {
        Some(group) => format!("{group}/{base}"),
        None => base.to_owned(),
    };
    let name = unused(&base, |name| s.full().design.variables.contains_key(name));
    let variable = Variable::new(kind, value);
    let change = json!({ "variables": { name.as_str(): variable } });
    if run(s, "Add variable", |_| Ok(vec![set_design(change)])) {
        if manager::is_closed(s) {
            crate::extensions::open_design(s);
            s.ext.design.filter.replace_text(String::new());
            s.ext.design.expanded = Some(name.clone());
        } else {
            manager::reveal(s, &name);
        }
        start(s, What::Variable(name.clone()), name, tx);
    }
}

fn line(system: &DesignSystem, theme: &Theme, name: &str, variable: &Variable, open: bool) -> El {
    let k = &*kit();
    let resolved = system.resolve(name, theme).ok();
    let id = name.to_owned();
    let row = row()
        .key(format!("variable/{name}"))
        .h(28.)
        .px(10.)
        .gap(8.)
        .items_center()
        .radius(k.radius.sm)
        .role("button")
        .label(name)
        .expanded(open)
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| {
            let expanded = &mut s.ext.design.expanded;
            *expanded = (expanded.as_ref() != Some(&id)).then(|| id.clone());
        })
        .child(sample(variable.kind, resolved))
        .child(
            text(name)
                .font(k.ty.ui)
                .color(if open { ink().on_row } else { k.c.text_base })
                .truncate()
                .grow(1.),
        )
        .child(
            text(resolved.map(shown).unwrap_or_default())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .max_w(96.),
        );
    if open {
        row.fill(ink().row)
    } else {
        row.hover(k.c.hover)
    }
}

/// Changes one variable and keeps its values in the order they take precedence.
pub fn edit(s: &mut Ink, label: &str, name: &str, change: impl FnOnce(&mut Variable)) {
    run(s, label, |doc| {
        let mut variable = doc
            .design
            .variables
            .get(name)
            .cloned()
            .ok_or_else(|| tf("There is no variable {0}", &[name]))?;
        change(&mut variable);
        variable.values.sort_by_key(|entry| entry.theme.len());
        Ok(vec![set_design(json!({ "variables": { name: variable } }))])
    });
}

pub fn detail(s: &Ink, layer: &mut Vec<El>, name: &str, variable: &Variable) -> El {
    let k = &*kit();
    let system = &s.full().design;
    let mut out = col()
        .key(format!("variable-detail/{name}"))
        .gap(6.)
        .pl(8.)
        .pb(6.);
    if is_linked(system, name) {
        return out
            .child(note(t(
                "This comes from a library. Change it there and refresh.",
            )))
            .children(about(s, name, variable))
            .child(note(reach(s, name)));
    }
    // The manager has these in the row above.
    if manager::is_closed(s) {
        let gone = name.to_owned();
        out = out.child(
            row()
                .gap(4.)
                .items_center()
                .child(
                    editable(s, What::Variable(name.into()), name, t("Variable name"))
                        .grow(1.)
                        .min_w(0.),
                )
                .child(mini(
                    "delete-variable".into(),
                    &icons::TRASH,
                    t("Delete, and keep the values where it is used"),
                    move |s, _| {
                        run(s, "Delete variable", |doc| doc.delete_variable(&gone));
                    },
                )),
        );
    }
    out = out.children(about(s, name, variable));
    for (index, entry) in variable.values.iter().enumerate() {
        if !system.themes.is_empty() {
            out = out.child(condition(s, layer, name, index, &entry.theme));
        }
        let mut line = row().gap(4.).items_center();
        line = line.child(match &entry.value {
            Term::Boolean(on) => {
                let (name, on) = (name.to_owned(), *on);
                row().h(CONTROL).grow(1.).items_center().child(
                    Switch::new(on)
                        .label(t("Value"))
                        .hide_label()
                        .on_toggle(move |s: &mut Ink| {
                            edit(s, "Change variable", &name, |variable| {
                                if let Some(entry) = variable.values.get_mut(index) {
                                    entry.value = Term::Boolean(!on);
                                }
                            });
                        })
                        .build(k),
                )
            }
            Term::Alias(target) => row()
                .h(CONTROL)
                .grow(1.)
                .min_w(0.)
                .gap(6.)
                .items_center()
                .child(icon(&super::BOUND, 13.).color(k.c.icon_muted))
                .child(
                    text(target.alias.as_str())
                        .font(if is_tight() { k.ty.small } else { k.ty.ui })
                        .color(k.c.text_base)
                        .truncate()
                        .grow(1.),
                ),
            value => editable(
                s,
                What::Value(name.into(), index),
                &shown(value),
                t("Value"),
            )
            .grow(1.),
        });
        line = line.child(alias_menu(s, layer, name, variable, index));
        if index > 0 {
            let name = name.to_owned();
            line = line.child(mini(
                format!("remove-value/{index}"),
                &icons::MINUS,
                t("Remove this value"),
                move |s, _| {
                    edit(s, "Remove value", &name, |variable| {
                        variable.values.remove(index);
                    });
                },
            ));
        } else if variable.values.len() > 1 {
            line = line.child(el().w(22.));
        }
        out = out.child(line);
    }
    if !system.themes.is_empty() {
        out = out.child(add_value(s, layer, name, variable));
    }
    out.child(note(reach(s, name)))
}

/// A variable's description, or the field to write it in.
fn about(s: &Ink, name: &str, variable: &Variable) -> Option<El> {
    let what = What::About(name.into());
    let writing = s.ext.design.editing.as_ref().is_some_and(|e| e.what == what);
    if writing {
        return Some(editable(s, what, &variable.description, t("Description")));
    }
    (!variable.description.is_empty()).then(|| note(variable.description.clone()))
}

/// Where a variable is used, counting what goes through other variables and styles.
fn reach(s: &Ink, name: &str) -> String {
    let reach = super::tokens::usage(s).reach(name);
    if reach.is_empty() {
        return t("Nothing uses this yet.").into();
    }
    let count = reach.layers().len();
    let mut parts = vec![tn(count, "Used on {0} layer", "Used on {0} layers")];
    if !reach.variables.is_empty() {
        let names = super::library::some(&reach.variables);
        parts.push(tf("Variables that use it: {0}", &[&names]));
    }
    if !reach.styles.is_empty() {
        let names = super::library::some(&reach.styles);
        parts.push(tf("Styles that use it: {0}", &[&names]));
    }
    parts.join(". ")
}

fn describe(theme: &Theme) -> String {
    if theme.is_empty() {
        return t("Default").into();
    }
    theme
        .iter()
        .map(|(axis, value)| format!("{axis}: {value}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// When a value applies. Naming several axes narrows it to that combination.
fn condition(s: &Ink, layer: &mut Vec<El>, name: &str, index: usize, theme: &Theme) -> El {
    let k = &*kit();
    let label = describe(theme);
    if index == 0 {
        return note(label);
    }
    let trigger = k
        .interactive(
            row()
                .h(22.)
                .px(6.)
                .gap(4.)
                .items_center()
                .radius(k.radius.xs)
                .role("button"),
        )
        .label(t("When this value applies"))
        .help(t("When this value applies"))
        .child(text(label).font(k.ty.small).color(k.c.text_muted))
        .child(icon(&icons::CHEVRON_DOWN, 10.).color(k.c.icon_muted));
    menu(
        s,
        layer,
        format!("condition/{name}/{index}"),
        t("When this value applies"),
        trigger,
        |mut menu| {
            for (axis, values) in &s.full().design.themes {
                for value in values {
                    let on = theme.get(axis) == Some(value);
                    // The last remaining condition has to stay, or it would be a second default.
                    if on && theme.len() == 1 {
                        continue;
                    }
                    let (name, axis, value) = (name.to_owned(), axis.clone(), value.clone());
                    menu = menu.item(
                        item(format!("{axis}: {value}"), move |s, _| {
                            edit(s, "Change theme of value", &name, |variable| {
                                if let Some(entry) = variable.values.get_mut(index) {
                                    if on {
                                        entry.theme.remove(&axis);
                                    } else {
                                        entry.theme.insert(axis.clone(), value.clone());
                                    }
                                }
                            });
                        })
                        .checked(on),
                    );
                }
            }
            menu
        },
    )
    .ml(-6.)
}

fn add_value(s: &Ink, layer: &mut Vec<El>, name: &str, variable: &Variable) -> El {
    menu(
        s,
        layer,
        format!("add-value/{name}"),
        t("Add a value for a theme"),
        value("", t("Add a value for a theme")),
        |mut menu| {
            for (axis, values) in &s.full().design.themes {
                for value in values {
                    let theme = Theme::from([(axis.clone(), value.clone())]);
                    if variable.values.iter().any(|entry| entry.theme == theme) {
                        continue;
                    }
                    let name = name.to_owned();
                    menu = menu.item(item(format!("{axis}: {value}"), move |s, _| {
                        edit(s, "Add value", &name, |variable| {
                            let value = variable.values[0].value.clone();
                            variable.values.push(ThemedValue {
                                value,
                                theme: theme.clone(),
                            });
                        });
                    }));
                }
            }
            menu
        },
    )
}

fn alias_menu(s: &Ink, layer: &mut Vec<El>, name: &str, variable: &Variable, index: usize) -> El {
    let system = &s.full().design;
    let current = &variable.values[index].value;
    menu(
        s,
        layer,
        format!("alias/{name}/{index}"),
        t("Use another variable"),
        small(&super::BOUND, t("Use another variable")),
        |mut menu| {
            if let Term::Alias(target) = current {
                let mut theme = system.base_theme();
                theme.extend(variable.values[index].theme.clone());
                if let Ok(literal) = system.resolve(&target.alias, &theme) {
                    let (name, literal) = (name.to_owned(), literal.clone());
                    menu = menu
                        .item(item(
                            tf("Use {0} instead", &[&shown(&literal)]),
                            move |s, _| {
                                edit(s, "Change variable", &name, |variable| {
                                    variable.values[index].value = literal.clone();
                                });
                            },
                        ))
                        .separator();
                }
            }
            let others = system
                .variables
                .iter()
                .filter(|(other, v)| *other != name && v.kind == variable.kind);
            for (other, _) in others {
                // Leave out what would lead back here.
                let mut trial = system.clone();
                let alias = Term::alias(other.as_str());
                if let Some(variable) = trial.variables.get_mut(name) {
                    variable.values[index].value = alias.clone();
                }
                if trial.validate().is_err() {
                    continue;
                }
                let name = name.to_owned();
                let on = *current == alias;
                menu = menu.item(
                    item(other.clone(), move |s, _| {
                        edit(s, "Change variable", &name, |variable| {
                            variable.values[index].value = alias.clone();
                        });
                    })
                    .checked(on),
                );
            }
            menu
        },
    )
}

/// A value typed as text.
pub fn term(kind: VariableKind, typed: &str) -> Result<Term, String> {
    Ok(match kind {
        VariableKind::Color => parse_color(typed)
            .or_else(|| parse_color(&format!("#{typed}")))
            .map(Term::Text)
            .ok_or("Type a color such as #3366FF or rgb(51 102 255)")?,
        VariableKind::Number => crate::settings::number(typed)
            .filter(|number: &f32| number.is_finite())
            .map(Term::Number)
            .ok_or("Type a number")?,
        VariableKind::Text => Term::Text(typed.into()),
        VariableKind::Boolean => return Err("Use the switch".into()),
    })
}

/// Commands for text typed into this part of the panel.
pub fn typed(s: &Ink, what: &What, typed: &str) -> Result<Vec<Command>, String> {
    let doc = s.full();
    match what {
        What::Variable(from) => doc.rename_variable(from, typed),
        What::Value(name, index) => {
            let mut variable = doc
                .design
                .variables
                .get(name)
                .cloned()
                .ok_or_else(|| tf("There is no variable {0}", &[name]))?;
            let term = term(variable.kind, typed)?;
            variable
                .values
                .get_mut(*index)
                .ok_or("That value was removed")?
                .value = term;
            Ok(vec![set_design(json!({ "variables": { name: variable } }))])
        }
        What::Cell(name, theme) | What::CellCode(name, theme) => {
            let variable = doc.design.variables.get(name);
            let kind = variable
                .ok_or_else(|| tf("There is no variable {0}", &[name]))?
                .kind;
            manager::write(doc, name, theme, term(kind, typed)?)
        }
        What::About(name) => {
            let variable = doc.design.variables.get(name);
            let variable = Variable {
                description: typed.into(),
                ..variable
                    .cloned()
                    .ok_or_else(|| tf("There is no variable {0}", &[name]))?
            };
            Ok(vec![set_design(json!({ "variables": { name: variable } }))])
        }
        What::Axis(from) => doc.change_theme(&ThemeChange::RenameAxis {
            from: from.clone(),
            to: typed.into(),
        }),
        What::AxisValue(axis, from) => doc.change_theme(&ThemeChange::RenameValue {
            axis: axis.clone(),
            from: from.clone(),
            to: typed.into(),
        }),
        What::NewAxisValue(axis) => {
            let mut values = doc
                .design
                .themes
                .get(axis)
                .cloned()
                .ok_or_else(|| tf("There is no theme {0}", &[axis]))?;
            values.push(typed.into());
            doc.change_theme(&ThemeChange::Axis {
                name: axis.clone(),
                values,
            })
        }
        _ => Ok(vec![]),
    }
}
