//! Shared type and effect styles: the row in the inspector and the list in the manager.

use ink_model::{Command, Effect, EffectKind, Style, StyleKind, Term, set_design};
use rune::{El, col, el, row, text};
use serde_json::json;

use super::{
    BOUND, MORE, What, editable, editable_cell, item, manager, menu, note, run, small, start, tokens, value,
    variables,
};
use crate::{
    icons::icon,
    icons,
    overlay::number,
    settings::{t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, control_inset, is_tight, mini},
};

fn kind_label(kind: StyleKind) -> &'static str {
    match kind {
        StyleKind::Text => "Text style",
        StyleKind::Effects => "Effect style",
    }
}

/// Names of the properties a layer sets itself, as people read them.
fn own_names(s: &Ink, id: &str, kind: StyleKind) -> Vec<&'static str> {
    let Some(node) = s.shown().node(id) else {
        return vec![];
    };
    let set = |path: &&&str| {
        let bound = kind == StyleKind::Text && node.design.bindings.contains_key(**path);
        bound || node.design.local.get(**path) == Some(&true)
    };
    let own = kind.properties().iter().filter(set);
    own.map(|path| property_label(path)).collect()
}

fn property_label(path: &str) -> &'static str {
    t(match path {
        "font_family" => "Font",
        "font_size" => "Size",
        "font_weight" => "Weight",
        "typography.line_height" => "Line height",
        "typography.letter_spacing" => "Letter spacing",
        "typography.italic" => "Italic",
        "typography.underline" => "Underline",
        "typography.strikethrough" => "Strikethrough",
        _ => "Effects",
    })
}

/// Commands that put every selected layer on one style.
fn apply(s: &mut Ink, name: &str) {
    let ids = s.selection.clone();
    run(s, "Use style", |doc| {
        let mut commands = vec![];
        for id in &ids {
            commands.extend(doc.apply_style(id, name)?);
        }
        Ok(commands)
    });
}

fn detach(s: &mut Ink, kind: StyleKind) {
    let ids = s.selection.clone();
    run(s, "Detach style", |doc| {
        let mut commands = vec![];
        for id in &ids {
            commands.extend(doc.detach_style(id, kind)?);
        }
        Ok(commands)
    });
}

/// Which style the selected layers share, and what one of them changed about it.
pub fn picker(s: &Ink, layer: &mut Vec<El>, kind: StyleKind) -> El {
    let names: Vec<Option<&String>> = s
        .selection
        .iter()
        .map(|id| s.shown().node(id)?.design.styles.get(&kind))
        .collect();
    let first = names.first().copied().flatten();
    let mixed = names.iter().any(|name| *name != first);
    let naming = What::NewStyle(kind);
    let typing = s.ext.design.editing.as_ref();
    if typing.is_some_and(|editing| editing.what == naming) {
        return editable(s, naming, "", t("Style name"));
    }
    let shown = match (mixed, first) {
        (true, _) => t("Mixed"),
        (_, Some(name)) => name.as_str(),
        _ => t("None"),
    };
    let own = first
        .filter(|_| !mixed && s.selection.len() == 1)
        .map(|_| own_names(s, &s.selection[0], kind))
        .unwrap_or_default();
    let system = &s.full().design;
    let choose = menu(
        s,
        layer,
        format!("style/{kind:?}"),
        t(kind_label(kind)),
        value(t("Style"), shown),
        |mut menu| {
            let fitting = system.styles.iter().filter(|(_, style)| style.kind == kind);
            let mut any = false;
            for (name, style) in fitting {
                any = true;
                let chosen = name.clone();
                menu = menu.item(
                    item(name.clone(), move |s, _| apply(s, &chosen))
                        .description(summary(s, style))
                        .checked(!mixed && first == Some(name)),
                );
            }
            if any {
                menu = menu.separator();
            }
            menu = menu.item(item(t("Create style…"), move |s, tx| {
                start(s, What::NewStyle(kind), String::new(), tx);
            }));
            if let Some(name) = first.filter(|_| !mixed) {
                if !own.is_empty() {
                    let (name, id) = (name.clone(), s.selection[0].clone());
                    menu = menu.item(item(tf("Update {0} from this layer", &[&name]), move |s, _| {
                        run(s, "Update style", |doc| doc.update_style(&name, &id));
                    }));
                }
                menu = menu.item(item(t("Detach, and keep the look"), move |s, _| {
                    detach(s, kind);
                }));
            }
            menu.item(item(t("Manage styles…"), |s, tx| {
                manager::open_styles(s, tx);
            }))
        },
    );
    if own.is_empty() {
        return choose;
    }
    let name = first.cloned().unwrap_or_default();
    col().gap(4.).child(choose).child(
        row()
            .gap(4.)
            .items_center()
            .child(
                note(tf("Changed on this layer: {0}", &[&own.join(", ")]))
                    .grow(1.)
                    .min_w(0.),
            )
            .child(mini(
                format!("reset-style/{kind:?}"),
                &icons::UNDO,
                "Go back to the style",
                move |s, _| apply(s, &name),
            )),
    )
}

/// Creates a style from the first selected layer and puts the others on it.
pub fn create(s: &Ink, kind: StyleKind, name: &str) -> Result<Vec<Command>, String> {
    let doc = s.full();
    let mut ids = s.selection.iter();
    let first = ids.next().ok_or("Select a layer first")?;
    let mut commands = doc.create_style(first, kind, name)?;
    if ids.len() > 0 {
        let mut next = (**doc).clone();
        let node = s.committed().node(first).ok_or("Select a layer first")?;
        let style = Style::of(node, kind, &doc.design);
        next.design.styles.insert(name.into(), style);
        for id in ids {
            commands.extend(next.apply_style(id, name)?);
        }
    }
    Ok(commands)
}

/// What a style looks like, in a few words.
pub fn summary(s: &Ink, style: &Style) -> String {
    let system = &s.full().design;
    let node = style.resolved(system, &system.base_theme());
    let Ok(node) = node else { return String::new() };
    match style.kind {
        StyleKind::Text => {
            let family = node.family().unwrap_or_default().to_owned();
            let mut parts = vec![family, number(node.font_size), node.font_weight.to_string()];
            if let Some(height) = node.typography.line_height {
                parts.push(format!("× {}", number(height)));
            }
            parts.join(", ")
        }
        StyleKind::Effects => {
            let effects = node.effect_list();
            let names = effects.iter().map(|effect| t(effect_label(effect)));
            names.collect::<Vec<_>>().join(", ")
        }
    }
}

pub fn effect_label(effect: &Effect) -> &'static str {
    match effect.kind {
        EffectKind::DropShadow(_) => "Drop shadow",
        EffectKind::InnerShadow(_) => "Inner shadow",
        EffectKind::LayerBlur(_) => "Layer blur",
        EffectKind::BackdropBlur(_) => "Background blur",
        EffectKind::Glass(_) => "Glass",
        EffectKind::Shader(_) => "Shader",
    }
}

// Manager

fn is_linked(s: &Ink, name: &str) -> bool {
    let links = s.full().design.libraries.values();
    links.into_iter().any(|link| link.styles.iter().any(|own| own == name))
}

pub fn rows(s: &Ink, layer: &mut Vec<El>, query: &str) -> Vec<El> {
    let k = &*kit();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut out = vec![];
    for kind in StyleKind::ALL {
        let styles: Vec<_> = s
            .full()
            .design
            .styles
            .iter()
            .filter(|(name, style)| {
                let text = format!("{name}\n{}", style.description).to_lowercase();
                style.kind == kind && words.iter().all(|word| text.contains(word))
            })
            .collect();
        let title = match kind {
            StyleKind::Text => "Text styles",
            StyleKind::Effects => "Effect styles",
        };
        out.push(
            row().pl(16.).pr(manager::ROW_END).pt(12.).pb(4.).child(
                text(t(title))
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            ),
        );
        if styles.is_empty() {
            out.push(row().pl(16.).pr(manager::ROW_END).pb(6.).child(note(t(match kind {
                StyleKind::Text => {
                    "Select a text layer and choose Create style in its Text section."
                }
                StyleKind::Effects => {
                    "Select a layer with a shadow or blur and choose Create style in its Effects section."
                }
            }))));
        }
        for (name, style) in styles {
            out.push(line(s, layer, name, style));
        }
    }
    out
}

fn line(s: &Ink, layer: &mut Vec<El>, name: &str, style: &Style) -> El {
    let k = &*kit();
    let linked = is_linked(s, name);
    let open = s.ext.design.manager.expanded.as_deref() == Some(name);
    let id = name.to_owned();
    let usage = tokens::usage(s);
    let layers = usage.style_layers(name).to_vec();
    let head = row()
        .min_h(36.)
        .pl(16.)
        .pr(manager::ROW_END)
        .gap(8.)
        .items_center()
        .child(mini(
            format!("style-fold/{name}"),
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            if open { "Fold" } else { "Show settings" },
            move |s, _| {
                let expanded = &mut s.ext.design.manager.expanded;
                *expanded = (expanded.as_deref() != Some(&id)).then(|| id.clone());
            },
        ))
        .child(if linked {
            text(name.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .px(8.)
                .w(240.)
        } else {
            editable_cell(s, What::Style(name.into()), name, t("Style name")).w(240.)
        })
        .child(
            text(summary(s, style))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.),
        )
        .child(manager::used(s, layer, name, layers))
        .child(more(s, layer, name, style, linked));
    let mut out = col()
        .key(format!("style-row/{name}"))
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(head);
    if open {
        out = out.child(settings(s, layer, name, style, linked));
    }
    out
}

fn more(s: &Ink, layer: &mut Vec<El>, name: &str, style: &Style, linked: bool) -> El {
    menu(
        s,
        layer,
        format!("style-more/{name}"),
        t("More"),
        small(&MORE, t("More")),
        |mut menu| {
            let fits = !s.selection.is_empty()
                && s.selection.iter().all(|id| {
                    let node = s.shown().node(id);
                    node.is_some_and(|node| {
                        style.kind == StyleKind::Effects || node.kind == ink_model::Kind::Text
                    })
                });
            if fits {
                let name = name.to_owned();
                menu = menu.item(item(t("Use on the selection"), move |s, _| apply(s, &name)));
            }
            let (from, copy) = (name.to_owned(), style.clone());
            menu = menu.item(item(t("Duplicate"), move |s, _| duplicate(s, &from, &copy)));
            if !linked {
                let (gone, about) = (name.to_owned(), name.to_owned());
                let before = style.description.clone();
                menu = menu
                    .item(item(t("Edit description…"), move |s, tx| {
                        s.ext.design.manager.expanded = Some(about.clone());
                        start(s, What::StyleAbout(about.clone()), before.clone(), tx);
                    }))
                    .separator()
                    .item(
                        item(t("Delete, and keep the look of its layers"), move |s, _| {
                            run(s, "Delete style", |doc| doc.delete_style(&gone));
                        })
                        .danger(true),
                    );
            }
            menu
        },
    )
}

fn duplicate(s: &mut Ink, from: &str, style: &Style) {
    let base = tf("{0} copy", &[tokens::short(from)]);
    let base = match from.rsplit_once('/') {
        Some((group, _)) => format!("{group}/{base}"),
        None => base,
    };
    let name = variables::unused(&base, |name| s.full().design.styles.contains_key(name));
    let copy = Style {
        origin: None,
        ..style.clone()
    };
    let change = json!({ "styles": { name.as_str(): copy } });
    run(s, "Duplicate style", |_| Ok(vec![set_design(change)]));
}

/// The parts of a style that can be edited one by one, with the label each has.
fn parts(style: &Style) -> Vec<(String, String)> {
    match style.kind {
        StyleKind::Text => ink_model::TEXT_PROPERTIES
            .into_iter()
            .map(|path| (path.to_owned(), property_label(path).to_owned()))
            .collect(),
        StyleKind::Effects => {
            let mut out = vec![];
            for (index, effect) in style.effects.iter().enumerate() {
                for dial in crate::appearance::Dial::ALL {
                    if let Some(part) = dial.part(&effect.kind) {
                        let words = part.replace(['_', '.'], " ");
                        let mut chars = words.chars();
                        let first = chars.next().map(|c| c.to_uppercase().to_string());
                        let words = first.unwrap_or_default() + chars.as_str();
                        let label = format!("{}: {}", t(effect_label(effect)), t(&words));
                        out.push((format!("{index}.{part}"), label));
                    }
                }
                if let EffectKind::Shader(shader) = &effect.kind {
                    for (part, label, _) in ink_model::shader_parts(shader) {
                        let label = format!("{}: {label}", t(effect_label(effect)));
                        out.push((format!("{index}.{part}"), label));
                    }
                }
            }
            out
        }
    }
}

fn part_value(style: &Style, path: &str) -> Option<Term> {
    let mut plain = style.clone();
    plain.bindings.clear();
    let node = plain.resolved(&ink_model::DesignSystem::default(), &Default::default()).ok()?;
    let place = match (style.kind, path.split_once('.')) {
        (StyleKind::Effects, Some((index, part))) => {
            node.effect_property(index.parse().ok()?, part)
        }
        _ => path.to_owned(),
    };
    ink_model::property_value(&node, &place)
}

fn settings(s: &Ink, layer: &mut Vec<El>, name: &str, style: &Style, linked: bool) -> El {
    let k = &*kit();
    let mut out = col().pl(53.).pr(manager::ROW_END).pb(8.).gap(4.);
    let about = What::StyleAbout(name.into());
    let writing = s.ext.design.editing.as_ref().is_some_and(|e| e.what == about);
    if writing {
        out = out.child(editable(s, about, &style.description, t("Description")));
    } else if !style.description.is_empty() {
        out = out.child(note(style.description.clone()));
    }
    if linked {
        return out.child(note(t(
            "This comes from a library. Change it there and refresh.",
        )));
    }
    for (path, label) in parts(style) {
        let Some(kind) = style.property_kind(&path) else {
            continue;
        };
        let bound = style.bindings.get(&path);
        let shown = part_value(style, &path);
        let cell = match (bound, &shown) {
            (Some(variable), _) => row()
                .h(CONTROL)
                .px(control_inset())
                .gap(6.)
                .grow(1.)
                .min_w(0.)
                .items_center()
                .radius(k.radius.sm)
                .fill(ink().row)
                .child(icon(&BOUND, 12.).color(ink().on_row))
                .child(
                    text(variable.clone())
                        .font(if is_tight() { k.ty.small } else { k.ty.ui })
                        .color(ink().on_row)
                        .truncate(),
                ),
            (None, Some(Term::Boolean(on))) => {
                let (name, path, on) = (name.to_owned(), path.clone(), *on);
                row().h(CONTROL).grow(1.).items_center().child(
                    rune_kit::Switch::new(on)
                        .label(label.clone())
                        .hide_label()
                        .on_toggle(move |s: &mut Ink| {
                            set(s, &name, &path, &Term::Boolean(!on));
                        })
                        .build(k),
                )
            }
            (None, shown) => {
                let shown = shown.as_ref().map(variables::shown).unwrap_or_default();
                editable(s, What::StylePart(name.into(), path.clone()), &shown, &label).grow(1.)
            }
        };
        let target = manager::Cell::Style(name.into(), path.clone());
        let mut line = row()
            .key(format!("style-part/{path}"))
            .gap(4.)
            .items_center()
            .child(
                text(label)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .w(195.),
            )
            .child(cell)
            .child(manager::alias_button(
                s,
                layer,
                target,
                kind,
                bound.map(String::as_str),
            ));
        if bound.is_some() {
            let (name, path) = (name.to_owned(), path.clone());
            line = line.child(mini(
                format!("style-unlink/{path}"),
                &icons::CLOSE,
                "Keep the value and stop using the variable",
                move |s, _| unlink(s, &name, &path),
            ));
        } else if !style.bindings.is_empty() {
            line = line.child(el().w(22.));
        }
        out = out.child(line);
    }
    out
}

/// Changes one property of a style everywhere it is used.
pub fn set(s: &mut Ink, name: &str, path: &str, value: &Term) {
    run(s, "Change style", |doc| change(doc, name, path, value));
}

fn change(
    doc: &ink_model::Document,
    name: &str,
    path: &str,
    value: &Term,
) -> Result<Vec<Command>, String> {
    let style = doc.design.styles.get(name);
    let mut style = style
        .cloned()
        .ok_or_else(|| tf("There is no style {0}", &[name]))?;
    match value {
        Term::Alias(target) => {
            style.bindings.insert(path.into(), target.alias.clone());
        }
        value => style.set(path, value)?,
    }
    Ok(vec![set_design(json!({ "styles": { name: style } }))])
}

fn unlink(s: &mut Ink, name: &str, path: &str) {
    run(s, "Stop using variable", |doc| {
        let system = &doc.design;
        let variable = system.styles.get(name).and_then(|own| own.bindings.get(path));
        let variable = variable.ok_or_else(|| tf("There is no style {0}", &[name]))?;
        let value = system.resolve(variable, &system.base_theme())?.clone();
        change(doc, name, path, &value)
    });
}

/// Commands for text typed into a style.
pub fn typed(s: &Ink, what: &What, typed: &str) -> Result<Vec<Command>, String> {
    let doc = s.full();
    match what {
        What::NewStyle(kind) => create(s, *kind, typed),
        What::Style(from) => doc.rename_style(from, typed),
        What::StyleAbout(name) => {
            let style = doc.design.styles.get(name);
            let style = Style {
                description: typed.into(),
                ..style.cloned().ok_or("The style was removed")?
            };
            Ok(vec![set_design(json!({ "styles": { name: style } }))])
        }
        What::StylePart(name, path) => {
            let style = doc.design.styles.get(name).ok_or("The style was removed")?;
            let kind = style.property_kind(path).ok_or("The style changed")?;
            change(doc, name, path, &variables::term(kind, typed)?)
        }
        _ => Ok(vec![]),
    }
}
