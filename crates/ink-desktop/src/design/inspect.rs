//! What the inspector shows about components, slots, variants, variables and themes.

use std::collections::BTreeMap;

use crate::widgets::Button;
use ink_model::{
    Bindable, Command, ComponentSlot, Document, Kind, Node, Point, SlotContent, Theme,
    VariantFamily, bindable, set_design, set_layer,
};
use rune::{El, col, row, text};
use rune_kit::{ButtonVariant, Menu};
use serde_json::json;

use super::{
    BOUND, MORE, SOURCE, What, button, editable_cell, go_to_component, item, library, menu,
    neutral_button, note, properties, run, small, value, variables,
};
use crate::{
    edit, icons,
    icons::icon,
    settings::{ready, t, tf, tn},
    state::{Ink, is_virtual, new_id},
    theme::{ink, kit, space},
    widgets::{block, keyboard_button, mini, section},
};

fn component_selection(s: &Ink) -> bool {
    s.selection.iter().all(|id| {
        is_virtual(id)
            || s.shown().is_instance(id)
            || s.shown().node(id).is_some_and(|n| n.component)
    })
}

pub fn sections(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    let Some(first) = s.selection.first().and_then(|id| s.shown().node(id)) else {
        return vec![];
    };
    let selected = component_selection(s);
    let mut out = vec![];
    if let Some(id) = s.single() {
        if selected {
            out.extend(component(s, layer, id, first));
        }
        if let Some(owner) = component_parent(s, id) {
            out.extend(slot(s, layer, id, first));
            out.extend(properties::of_layer(s, id, owner));
        }
    } else {
        out.extend(combine(s));
        out.extend(variants(s, layer, &s.selection));
    }
    if selected {
        out.extend(layer_variables(s, layer, first));
    }
    out
}

pub fn other_sections(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    let Some(first) = s.selection.first().and_then(|id| s.shown().node(id)) else {
        return vec![];
    };
    if component_selection(s) {
        return vec![];
    }
    let mut out = layer_variables(s, layer, first);
    if let Some(id) = s.single() {
        out.push(create_component(s, layer, id));
    }
    out
}

pub(super) fn labeled(label: &str, control: El) -> El {
    let k = &*kit();
    let width = ((crate::settings::inspector_width() - space::EDGE * 2.) * 0.4).min(140.);
    row()
        .gap(space::TIGHT)
        .items_center()
        .child(
            text(label)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w(width - space::TIGHT)
                .shrink_by(0.)
                .truncate()
                .help_when_truncated(label),
        )
        .child(control.grow(1.).min_w(0.))
}

fn named(label: &str, control: El) -> El {
    let k = &*kit();
    row()
        .items_center()
        .fill(ink().field)
        .pl(space::ROW)
        .child(text(label).font(k.ty.mono).color(k.c.text_muted))
        .child(control.grow(1.).min_w(0.))
}

fn expand(id: &str) {
    crate::settings::change(|prefs| {
        if !prefs.unfolded.iter().any(|key| key == id) {
            prefs.unfolded.push(id.into());
        }
    });
}

// Components

fn swap(s: &mut Ink, swaps: &[(String, String)], label: &str) {
    let mut lost = vec![];
    let done = run(s, label, |doc| {
        let mut commands = vec![];
        for (id, master) in swaps {
            let swap = doc.swap_layer(id, master)?;
            lost.extend(swap.lost);
            commands.extend(swap.commands);
        }
        lost.sort();
        lost.dedup();
        Ok(commands)
    });
    if done && !lost.is_empty() {
        s.say(
            t("Some changes had no matching layer"),
            tf("They were on {0}", &[&lost.join(", ")]),
        );
    }
}

/// Components to choose from, a few first and the others after them.
pub fn components(
    mut menu: Menu,
    doc: &Document,
    first: &[String],
    current: Option<&str>,
    pick: impl Fn(&mut Ink, &str) + Clone + 'static,
) -> Menu {
    let entry = |id: &str, name: &str| {
        let selected = current == Some(id);
        let (id, pick) = (id.to_owned(), pick.clone());
        item(name.to_owned(), move |s: &mut Ink, _: &mut rune::Tx| {
            if !selected {
                pick(s, &id)
            }
        })
        .checked(selected)
    };
    let mut suggested = false;
    for id in first {
        if let Some(node) = doc.nodes.get(id).filter(|node| node.component) {
            menu = menu.item(entry(id, &node.name));
            suggested = true;
        }
    }
    if suggested {
        menu = menu.separator();
    }
    for hit in doc.search_components("") {
        if !first.contains(&hit.id) {
            let entry = entry(&hit.id, &hit.name);
            menu = menu.item(match hit.library {
                Some(library) => entry.description(library),
                None => entry,
            });
        }
    }
    menu
}

fn component(s: &Ink, layer: &mut Vec<El>, id: &str, node: &Node) -> Vec<El> {
    if is_virtual(id) || s.shown().is_instance(id) {
        let mut out = vec![instance(s, layer, id, node)];
        out.extend(variants(s, layer, std::slice::from_ref(&s.selection[0])));
        out.extend(properties::of_instance(s, layer, id));
        out.extend(slots(s, layer, id));
        out.extend(changes(s, id));
        if node.component {
            out.push(master(s, layer, id));
        }
        return out;
    }
    let mut out = vec![master(s, layer, id)];
    out.extend(family(s, layer, id));
    out.extend(properties::of_component(s, layer, id));
    out
}

fn create_component(s: &Ink, layer: &mut Vec<El>, id: &str) -> El {
    let mut trailing = vec![];
    let mut create = neutral_button(t("Create component"));
    if let Err(reason) = ready::component(s) {
        create = create
            .skin_with(|skin| skin.disabled_opacity(0.45).shadows(Vec::new()))
            .disabled(true)
            .help(t(reason));
    }
    let mut body = vec![
        create
            .on_press(edit::make_component)
            .build(&kit())
            .key("make-component")
            .h(space::REGULAR),
    ];
    if s.ext.design.held.as_deref() == Some(id) {
        let name = s.full().nodes.get(id).map_or("", |node| node.name.as_str());
        body.push(note(tf(
            "Now select a slot or a layer in an instance to put {0} there.",
            &[name],
        )));
    } else {
        trailing.push(menu(
            s,
            layer,
            "layer-component-more".into(),
            t("More component actions"),
            small(&MORE, t("More component actions")),
            |menu| {
                let id = id.to_owned();
                menu.item(item(t("Insert into instance…"), move |s, _| {
                    expand("create-component");
                    s.ext.design.held = Some(id.clone());
                }))
            },
        ));
    }
    block("create-component", "Component", true, trailing, body)
}

/// The held layer, while it exists.
fn held(s: &Ink) -> Option<(String, String)> {
    let id = s.ext.design.held.as_ref()?;
    let node = s.full().nodes.get(id)?;
    Some((id.clone(), node.name.clone()))
}

fn instance(s: &Ink, layer: &mut Vec<El>, id: &str, node: &Node) -> El {
    let doc = s.full();
    let root = id.split('/').next().unwrap_or(id);
    let Some(owner) = doc.nodes.get(root) else {
        return section("Instance", vec![], vec![]);
    };
    let own = doc.nested(id).ok().and_then(|node| node.master);
    let master = own.clone().or_else(|| owner.master.clone());
    let from = master.as_deref().and_then(|id| doc.nodes.get(id));
    let detail = tf(
        "From {0}",
        &[from.map_or(t("a component"), |node| node.name.as_str())],
    );
    let target = id.to_owned();
    let held = held(s).filter(|_| is_virtual(id));
    let changing = menu(
        s,
        layer,
        "swap-component".into(),
        t("Swap with a component"),
        value("", t("Swap with…")).h(space::REGULAR),
        |mut menu| {
            if let Some((source, name)) = held {
                let target = target.clone();
                menu = menu
                    .item(item(name, move |s, _| {
                        run(s, "Replace layer", |doc| {
                            doc.replace_layer(&target, &source)
                        });
                    }))
                    .separator();
            }
            // A component cannot contain itself.
            let around: Vec<String> = s
                .shown()
                .ancestry(root)
                .filter(|id| doc.nodes.get(*id).is_some_and(|node| node.component))
                .map(str::to_owned)
                .collect();
            let target = target.clone();
            components(menu, doc, &[], own.as_deref(), move |s, master| {
                if around.iter().any(|id| id == master) {
                    s.fail(t("A component can’t contain itself"), "");
                } else {
                    let swaps = [(target.clone(), master.to_owned())];
                    swap(s, &swaps, "Swap component");
                }
            })
        },
    );
    let mut body = vec![note(detail).font(kit().ty.ui), changing];
    let replaced = node
        .design
        .replacements
        .get("")
        .is_some_and(|content| content.whole);
    if replaced && is_virtual(id) {
        let id = id.to_owned();
        body.push(button(
            "restore-layer",
            t("Restore the component’s layer"),
            move |s, _| {
                run(s, "Restore layer", |doc| doc.restore_content(&id));
            },
        ));
    }
    if let Some((slot, _)) = id.rsplit_once('/')
        && is_virtual(slot)
        && s.shown()
            .node(slot)
            .and_then(|node| node.design.replacements.get(""))
            .is_some_and(|content| !content.whole)
    {
        body.push(in_slot(id));
    }
    body.push(
        row()
            .gap(space::TIGHT)
            .child(
                button("reset", t("Reset"), |s, _| edit::reset(s))
                    .grow(1.)
                    .min_w(0.)
                    .h(space::REGULAR),
            )
            .child(
                button("detach", t("Detach"), |s, _| edit::detach(s))
                    .grow(1.)
                    .min_w(0.)
                    .h(space::REGULAR),
            ),
    );
    let mut trailing = vec![];
    if let Some(master) = master.filter(|id| doc.library_of(id).is_some()) {
        trailing.push(mini(
            "open-source".into(),
            &SOURCE,
            t("Open the component in its library"),
            move |s, _| library::open_source(s, &master),
        ));
    }
    trailing.push(mini(
        "go-to-master".into(),
        &icons::COMPONENT,
        t("Go to component"),
        |s, _| go_to_component(s),
    ));
    section("Instance", trailing, body)
}

/// Order and removal for a layer someone put in a slot.
fn in_slot(id: &str) -> El {
    let act = |key: &'static str, label: &str, by: Option<isize>| {
        let id = id.to_owned();
        button(key, t(label), move |s, _| {
            let done = run(s, "Change slot", |doc| match by {
                Some(by) => doc.move_in_slot(&id, by),
                None => doc.remove_from_slot(&id),
            });
            if done && by.is_none() {
                let slot = id.rsplit_once('/').map_or(id.as_str(), |(slot, _)| slot);
                s.select(vec![slot.to_owned()]);
            }
        })
        .grow(1.)
        .min_w(0.)
        .h(space::REGULAR)
        .px(4.)
    };
    row()
        .gap(space::TIGHT)
        .child(act("slot-back", "Earlier", Some(-1)))
        .child(act("slot-forward", "Later", Some(1)))
        .child(act("slot-remove", "Remove", None))
}

/// Switches between the variants of the component that every selected instance is of.
fn variants(s: &Ink, layer: &mut Vec<El>, ids: &[String]) -> Option<El> {
    let doc = s.full();
    let mut masters = vec![];
    for id in ids {
        if !is_virtual(id) && !s.shown().is_instance(id) {
            return None;
        }
        masters.push((id.clone(), doc.nested(id).ok()?.master?));
    }
    let (key, family) = doc.family_of(&masters.first()?.1)?;
    if masters
        .iter()
        .any(|(_, master)| doc.family_of(master).is_none_or(|(k, _)| k != key))
    {
        return None;
    }
    let value_of = |master: &str, property: &str| family.variants.get(master)?.get(property);
    let body = family
        .properties
        .iter()
        .map(|property| {
            let chosen = value_of(&masters[0].1, &property.name).map_or("", String::as_str);
            let mixed = masters
                .iter()
                .any(|(_, master)| value_of(master, &property.name).is_none_or(|v| v != chosen));
            let shown = if mixed { t("Mixed") } else { chosen };
            let select = menu(
                s,
                layer,
                format!("variant/{}", property.name),
                &property.name,
                value("", shown).h(space::REGULAR),
                |mut menu| {
                    for choice in &property.values {
                        let mut swaps = vec![];
                        let mut others = vec![];
                        for (id, master) in &masters {
                            if value_of(master, &property.name) == Some(choice) {
                                continue;
                            }
                            let Some(to) = family
                                .switch(master, &property.name, choice)
                                .filter(|to| doc.nodes.contains_key(*to))
                            else {
                                continue;
                            };
                            // No variant may have this value with everything else unchanged.
                            let rest = family.properties.iter().filter(|p| p.name != property.name);
                            for other in rest {
                                let now = value_of(to, &other.name);
                                if now != value_of(master, &other.name) {
                                    others.extend(now.cloned());
                                }
                            }
                            swaps.push((id.clone(), to.to_owned()));
                        }
                        let current = !mixed && choice == chosen;
                        if swaps.is_empty() && !current {
                            continue;
                        }
                        others.sort();
                        others.dedup();
                        let mut entry = item(choice.clone(), move |s, _| {
                            if !swaps.is_empty() {
                                swap(s, &swaps, "Switch variant");
                            }
                        })
                        .checked(current);
                        if !others.is_empty() {
                            entry = entry.description(others.join(", "));
                        }
                        menu = menu.item(entry);
                    }
                    menu
                },
            );
            labeled(&property.name, select).key(format!("variant-row/{}", property.name))
        })
        .collect();
    Some(block(
        "instance-variants",
        &family.name,
        false,
        vec![],
        body,
    ))
}

// What an instance changed

/// Rows drawn at once.
const MOST: usize = 12;

/// Property names as people read them.
pub fn property_names(patch: &ink_model::Patch) -> String {
    let mut names: Vec<String> = vec![];
    for (key, value) in patch {
        let parts: Vec<&str> = if key == "design" {
            value
                .as_object()
                .into_iter()
                .flatten()
                .map(|(part, _)| part.as_str())
                .collect()
        } else {
            vec![key]
        };
        for part in parts {
            let name = match part {
                // Setting a value by hand records that its variable no longer applies.
                "bindings" if patch.len() > 1 => continue,
                "bindings" => "Variables",
                "styles" => "Styles",
                // Says that a value beside it was set by hand.
                "local" => continue,
                "x" | "y" => "Position",
                "width" | "height" | "width_mode" | "height_mode" => "Size",
                "font_family" | "font_size" | "font_weight" | "typography" => "Type",
                "radius" | "shape" => "Shape",
                "opacity" => "Strength",
                "visible" => "Visibility",
                other => other,
            };
            let mut words = t(name).replace('_', " ");
            if let Some(first) = words.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            names.push(t(&words).to_owned());
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    names.retain(|name| seen.insert(name.clone()));
    names.join(", ")
}

/// The layers of an instance that differ from its component, each with a way there and back.
fn changes(s: &Ink, id: &str) -> Option<El> {
    let k = &*kit();
    let doc = s.full();
    let (root, inside) = id
        .split_once('/')
        .map_or((id, None), |(r, path)| (r, Some(path)));
    let node = doc.nodes.get(root)?;
    let master = node.master.as_deref()?;
    let within = |key: &str| match inside {
        None => true,
        Some(path) => key
            .strip_prefix(path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/')),
    };
    // Path in the instance, what changed, and whether it is content rather than properties.
    let mut rows: Vec<(String, String, bool)> = vec![];
    for (path, content) in node
        .design
        .replacements
        .iter()
        .filter(|(path, _)| within(path))
    {
        let what = if content.whole {
            "Swapped"
        } else {
            "Slot content"
        };
        rows.push((path.clone(), t(what).to_owned(), true));
    }
    for (path, patch) in &node.overrides {
        if within(path) && (path != master || inside.is_none()) {
            rows.push((path.clone(), property_names(patch), false));
        }
    }
    if rows.is_empty() {
        return None;
    }
    rows.sort();
    let more = rows.len().saturating_sub(MOST);
    let mut body: Vec<El> =
        rows.into_iter()
            .take(MOST)
            .map(|(path, what, content)| {
                let layer = if path == master {
                    root.to_owned()
                } else {
                    format!("{root}/{path}")
                };
                let name = s
                    .shown()
                    .node(&layer)
                    .map_or(path.clone(), |node| node.name.clone());
                // Layers in different places can share a name.
                let shown = s.shown();
                let mut place: Vec<&str> = shown
                    .ancestry(&layer)
                    .take_while(|id| is_virtual(id))
                    .filter_map(|id| shown.node(id).map(|node| node.name.as_str()))
                    .collect();
                place.reverse();
                let place = place.join(" › ");
                let (to, back, owner) = (layer.clone(), path.clone(), root.to_owned());
                let kind = if content { "content" } else { "layer" };
                let link =
                    keyboard_button(
                        k.interactive(
                            row()
                                .key(format!("change/{kind}/{path}"))
                                .grow(1.)
                                .min_w(0.)
                                .h(space::BAR)
                                .px(space::ROW)
                                .gap(space::ROW)
                                .items_center()
                                .radius(k.radius.sm)
                                .role("button")
                                .label(tf("Show {0}", &[&name]))
                                .help(if place.is_empty() {
                                    name.clone()
                                } else {
                                    place
                                }),
                        ),
                    )
                    .hover(k.c.hover)
                    .on_press(move |s: &mut Ink| {
                        s.reveal_layer(&to);
                    })
                    .children(shown.node(&layer).map(|node| {
                        icon(crate::layers::glyph(shown, node), 16.).color(k.c.icon_muted)
                    }))
                    .child(
                        text(name)
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .truncate()
                            .grow(1.)
                            .min_w(0.),
                    )
                    .child(
                        text(what.as_str())
                            .font(k.ty.ui)
                            .color(k.c.text_muted)
                            .truncate()
                            .help_when_truncated(&what)
                            .max_w(82.),
                    );
                row()
                    .key(format!("override/{kind}/{path}"))
                    .gap(space::TIGHT)
                    .fill(ink().context.cell)
                    .items_center()
                    .child(link)
                    .child(mini(
                        format!("undo-change/{kind}/{path}"),
                        &icons::UNDO,
                        t("Restore the component’s version"),
                        move |s, _| {
                            run(s, "Restore layer", |doc| {
                                if content {
                                    doc.restore_content(&layer)
                                } else {
                                    Ok(doc.restore_layer(&owner, &back))
                                }
                            });
                        },
                    ))
            })
            .collect();
    if more > 0 {
        body.push(note(tn(more, "{0} more layer", "{0} more layers")));
    }
    Some(section("Changes in this instance", vec![], body))
}

/// The slots of an instance, and what can go in them.
fn slots(s: &Ink, layer: &mut Vec<El>, id: &str) -> Option<El> {
    let doc = s.full();
    let slots = doc.slots(&s.shown().expanded, id);
    if slots.is_empty() {
        return None;
    }
    let mut body = vec![];
    for (id, slot, filled) in slots {
        let name = if slot.name.is_empty() {
            t("Slot")
        } else {
            slot.name.as_str()
        };
        let held = held(s);
        let target = id.clone();
        let add = menu(
            s,
            layer,
            format!("fill/{id}"),
            &tf("Add to slot {0}", &[name]),
            value("", if filled { t("Add…") } else { t("Fill…") }).h(space::REGULAR),
            |mut menu| {
                if let Some((source, name)) = held {
                    let target = target.clone();
                    menu = menu
                        .item(item(name, move |s, _| {
                            let start = s.owner.snapshot().scene.starts(vec![source.clone()]);
                            run(s, "Fill slot", |doc| {
                                doc.fill_slot(&target, &SlotContent::Layers(start?))
                            });
                        }))
                        .separator();
                }
                components(menu, doc, &slot.suggestions, None, move |s, master| {
                    let content = SlotContent::Component(master.to_owned());
                    run(s, "Fill slot", |doc| doc.fill_slot(&target, &content));
                })
            },
        );
        let key = format!("slot/{id}");
        let mut line = row()
            .gap(space::TIGHT)
            .items_center()
            .child(add.grow(1.).min_w(0.));
        if filled {
            line = line.child(mini(
                format!("empty/{id}"),
                &icons::UNDO,
                t("Restore what the component has here"),
                move |s, _| {
                    run(s, "Restore slot", |doc| doc.restore_content(&id));
                },
            ));
        }
        body.push(labeled(name, line).key(key));
    }
    Some(section("Slots", vec![], body))
}

fn master(s: &Ink, layer: &mut Vec<El>, id: &str) -> El {
    let doc = s.full();
    let uses = doc
        .nodes
        .values()
        .filter(|node| node.master.as_deref() == Some(id))
        .count();
    let placed = doc.instances_of(id);
    let count = tn(placed.len(), "{0} instance", "{0} instances");
    let instances = if placed.is_empty() {
        note(count)
    } else {
        menu(
            s,
            layer,
            "show-instance".into(),
            t("Show an instance"),
            value("", &count).h(space::REGULAR),
            |mut menu| {
                for (at, name, around) in placed.into_iter().take(60) {
                    let entry = item(name, move |s: &mut Ink, _: &mut rune::Tx| {
                        s.reveal_layer(&at);
                    });
                    menu = menu.item(match around {
                        Some(around) => entry.description(around),
                        None => entry,
                    });
                }
                menu
            },
        )
    };
    let insert = button("insert", t("Insert instance"), |s, _| {
        if let Some(id) = s.single().map(str::to_owned)
            && let Some(area) = s.bounds(&s.selection)
        {
            let at = Point {
                x: area.x + area.width * 1.5 + 40.,
                y: area.y + area.height / 2.,
            };
            edit::instantiate(s, &id, at);
        }
    })
    .h(space::REGULAR);
    let mut body = if crate::settings::inspector_width() < 264. {
        vec![instances, insert]
    } else {
        vec![
            row()
                .gap(space::TIGHT)
                .items_center()
                .child(instances.w(104.).shrink_by(0.))
                .child(insert.grow(1.).min_w(0.)),
        ]
    };
    if super::can_go_back(s) {
        body.push(
            button(
                "back-to-instance-here",
                t("Back to instance"),
                super::back_to_instance,
            )
            .h(space::REGULAR),
        );
    }
    let link = doc.library_of(id);
    if let Some((_, link)) = link {
        body.push(note(tf(
            "Changes here last until {0} changes the same property.",
            &[&link.name],
        )));
    }
    let more = menu(
        s,
        layer,
        "component-more".into(),
        t("More component actions"),
        small(&MORE, t("More component actions")),
        |mut menu| {
            if link.is_some() {
                let id = id.to_owned();
                menu = menu.item(item(t("Open the component in its library"), move |s, _| {
                    library::open_source(s, &id);
                }));
            }
            let id = id.to_owned();
            let label = if uses == 0 {
                t("Turn into an ordinary layer").to_owned()
            } else {
                tn(
                    uses,
                    "Turn into an ordinary layer and detach {0} instance",
                    "Turn into an ordinary layer and detach {0} instances",
                )
            };
            menu.item(item(label, move |s, _| {
                run(s, "Turn into layer", |doc| doc.unmake_component(&id));
            }))
        },
    );
    section("Component", vec![more], body)
}

// Families

fn combine(s: &Ink) -> Option<El> {
    let doc = s.full();
    let all = s
        .selection
        .iter()
        .all(|id| doc.nodes.get(id).is_some_and(|node| node.component));
    if !all || s.selection.iter().any(|id| doc.family_of(id).is_some()) {
        return None;
    }
    Some(section(
        "Variants",
        vec![],
        vec![
            note(t(
                "Use names like Finish=Steel to turn the finish into a property.",
            )),
            button("combine-variants", t("Combine as variants"), |s, _| {
                let ids = s.selection.clone();
                run(s, "Combine as variants", |doc| {
                    doc.make_family(&new_id("family"), &ids)
                });
            })
            .h(space::REGULAR),
        ],
    ))
}

fn write_family(id: &str, family: Option<&VariantFamily>) -> Vec<Command> {
    vec![set_design(json!({ "families": { id: family } }))]
}

fn family(s: &Ink, layer: &mut Vec<El>, component: &str) -> Option<El> {
    let doc = s.full();
    let (key, family) = doc.family_of(component)?;
    let choice = family.variants.get(component)?;
    if doc.library_of(component).is_some() {
        let component = component.to_owned();
        let source = mini(
            "family-source".into(),
            &SOURCE,
            t("Open the component in its library"),
            move |s, _| library::open_source(s, &component),
        );
        let mut body = vec![note(family.name.clone())];
        for (property, value) in choice {
            body.push(labeled(
                property,
                text(value.as_str())
                    .font(kit().ty.small)
                    .color(kit().c.text_base)
                    .truncate()
                    .help_when_truncated(value),
            ));
        }
        return Some(block(
            "library-variants",
            "Variants",
            true,
            vec![source],
            body,
        ));
    }
    let mut body = vec![named(
        t("Family"),
        editable_cell(s, What::Family(key.into()), &family.name, t("Family name")),
    )];
    for (index, property) in family.properties.iter().enumerate() {
        body.push(
            row()
                .key(format!("property/{index}"))
                .gap(space::HAIR)
                .child(
                    editable_cell(
                        s,
                        What::Property(key.into(), index),
                        &property.name,
                        t("Property name"),
                    )
                    .grow(1.)
                    .min_w(0.),
                )
                .child(
                    editable_cell(
                        s,
                        What::Choice(component.into(), property.name.clone()),
                        choice.get(&property.name).map_or("", String::as_str),
                        t("Value for this variant"),
                    )
                    .grow(1.)
                    .min_w(0.),
                ),
        );
    }
    let more = menu(
        s,
        layer,
        "family-more".into(),
        t("More variant actions"),
        small(&MORE, t("More variant actions")),
        |mut menu| {
            let (id, mut next) = (key.to_owned(), family.clone());
            let name = (1..)
                .map(|n| tf("Property {0}", &[&n.to_string()]))
                .find(|name| next.properties.iter().all(|p| p.name != *name))
                .unwrap_or_default();
            next.properties.push(ink_model::VariantProperty {
                name: name.clone(),
                values: vec!["Default".into()],
            });
            for choice in next.variants.values_mut() {
                choice.insert(name.clone(), "Default".into());
            }
            menu = menu.item(item(t("Add property"), move |s, _| {
                run(s, "Add property", |_| Ok(write_family(&id, Some(&next))));
            }));
            let used: Vec<_> = family.variants.keys().cloned().collect();
            let free = doc
                .search_components("")
                .into_iter()
                .filter(|hit| hit.library.is_none() && !used.contains(&hit.id))
                .filter(|hit| doc.family_of(&hit.id).is_none())
                .take(40);
            for hit in free {
                let (id, mut next) = (key.to_owned(), family.clone());
                next.variants.insert(hit.id.clone(), choice.clone());
                menu = menu.item(item(tf("Add {0}", &[&hit.name]), move |s, _| {
                    run(s, "Add variant", |_| Ok(write_family(&id, Some(&next))));
                }));
            }
            let (id, mut next) = (key.to_owned(), family.clone());
            next.variants.remove(component);
            menu.separator()
                .item(item(t("Leave this family"), move |s, _| {
                    let rest = (next.variants.len() > 1).then_some(&next);
                    run(s, "Leave family", |_| Ok(write_family(&id, rest)));
                }))
        },
    );
    Some(section("Variants", vec![more], body))
}

// Slots in components

fn component_parent<'a>(s: &'a Ink, id: &str) -> Option<&'a Node> {
    if is_virtual(id) {
        return None;
    }
    let doc = s.full();
    if s.shown().item(id).is_none() {
        return doc.component_around(id);
    }
    s.shown()
        .ancestry(id)
        .skip(1)
        .filter_map(|above| doc.nodes.get(above))
        .find(|node| node.component)
}

fn slot(s: &Ink, layer: &mut Vec<El>, id: &str, node: &Node) -> Option<El> {
    if node.kind != Kind::Frame || s.shown().is_instance(id) {
        return None;
    }
    let Some(slot) = &node.design.slot else {
        let (id, name) = (id.to_owned(), node.name.clone());
        let body = vec![
            note(t("Instances can put their own layers here.")),
            button("make-slot", t("Use as a slot"), move |s, _| {
                let slot = ComponentSlot {
                    name: name.clone(),
                    suggestions: vec![],
                };
                run(s, "Create slot", |_| {
                    Ok(vec![set_layer(&id, json!({ "design": { "slot": slot } }))])
                });
            })
            .h(space::REGULAR),
        ];
        return Some(section("Slot", vec![], body));
    };
    let doc = s.full();
    let mut body = vec![named(
        t("Name"),
        editable_cell(s, What::Slot(id.into()), &slot.name, t("Slot name")),
    )];
    let names: Vec<&str> = slot
        .suggestions
        .iter()
        .filter_map(|id| doc.nodes.get(id))
        .map(|node| node.name.as_str())
        .collect();
    let shown = match names.as_slice() {
        [] => t("None").to_owned(),
        names => names.join(", "),
    };
    let target = id.to_owned();
    body.push(labeled(
        t("Suggest"),
        menu(
            s,
            layer,
            "suggestions".into(),
            t("Suggested components"),
            value("", &shown).h(space::REGULAR),
            |mut menu| {
                for hit in doc.search_components("") {
                    if s.shown().ancestry(id).any(|above| above == hit.id) {
                        continue;
                    }
                    let on = slot.suggestions.contains(&hit.id);
                    let mut suggestions = slot.suggestions.clone();
                    if on {
                        suggestions.retain(|id| *id != hit.id);
                    } else {
                        suggestions.push(hit.id);
                    }
                    let target = target.clone();
                    menu = menu.item(
                        item(hit.name, move |s, _| {
                            let change =
                                json!({ "design": { "slot": { "suggestions": suggestions } } });
                            run(s, "Change suggestions", |_| {
                                Ok(vec![set_layer(&target, change)])
                            });
                        })
                        .checked(on),
                    );
                }
                menu
            },
        ),
    ));
    let id = id.to_owned();
    let remove = mini(
        "remove-slot".into(),
        &icons::MINUS,
        t("Stop using as a slot"),
        move |s, _| {
            run(s, "Remove slot", |_| {
                Ok(vec![set_layer(&id, json!({ "design": { "slot": null } }))])
            });
        },
    );
    Some(section("Slot", vec![remove], body))
}

// Variables

fn bind(s: &mut Ink, property: &str, variable: Option<&str>) {
    s.ext.design.binding = None;
    let mut ids = s.selection.clone();
    if variable.is_none() {
        // Unbinding also marks the property as the layer's own, so leave out layers without it.
        ids.retain(|id| {
            let node = s.shown().node(id);
            node.is_some_and(|node| node.design.bindings.contains_key(property))
        });
    }
    let label = if variable.is_some() {
        "Use variable"
    } else {
        "Stop using variable"
    };
    run(s, label, |doc| {
        let mut commands = vec![];
        for id in &ids {
            commands.extend(doc.bind(id, property, variable)?);
        }
        Ok(commands)
    });
}

fn layer_variables(s: &Ink, layer: &mut Vec<El>, first: &Node) -> Vec<El> {
    let expanded = crate::settings::prefs()
        .unfolded
        .iter()
        .any(|id| matches!(id.as_str(), "layer-theme" | "layer-variables"));
    let themes: Vec<_> = if !expanded || s.full().design.themes.is_empty() {
        vec![Theme::default()]
    } else {
        s.selection
            .iter()
            .map(|id| s.shown().theme_at(id))
            .collect()
    };
    let mut out = vec![bindings(s, layer, first, &themes)];
    out.extend(theme_axes(s, layer, first, &themes));
    out
}

fn bindings(s: &Ink, layer: &mut Vec<El>, first: &Node, themes: &[Theme]) -> El {
    let k = &*kit();
    let doc = s.full();
    let mut offered = bindable(first);
    for property in &mut offered {
        if property.path == "opacity" {
            property.label = "Strength".into();
        }
    }
    let nodes: Vec<&Node> = s
        .selection
        .iter()
        .filter_map(|id| s.shown().node(id))
        .collect();
    // A property the layers don't agree on has no name.
    let mut bound: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for (path, name) in nodes.iter().flat_map(|node| &node.design.bindings) {
        if bound.contains_key(path.as_str()) {
            continue;
        }
        let same = nodes
            .iter()
            .all(|other| other.design.bindings.get(path) == Some(name));
        bound.insert(path, same.then_some(name));
    }
    let pending = s.ext.design.binding.as_deref();
    let label = |path: &str| {
        let known = offered.iter().find(|property| property.path == path);
        known.map_or_else(|| path.to_owned(), |property| t(&property.label).to_owned())
    };
    let system = Button::new(t("Design system"))
        .variant(ButtonVariant::Ghost)
        .leading_with(|color| icon(&icons::COMPONENT, 16.).color(color))
        .on_press(crate::extensions::open_design)
        .build(k)
        .h(space::REGULAR)
        .key("bindings-design-system");
    let mut body = vec![];
    if doc.design.variables.is_empty() {
        let add = variables::add_menu(
            s,
            layer,
            "add-first-variable",
            small(&icons::PLUS, t("Add variable")),
        );
        return block(
            "layer-variables",
            "Variables",
            true,
            vec![add],
            vec![system],
        );
    }
    let add = menu(
        s,
        layer,
        "bind".into(),
        t("Use a variable for a property"),
        small(&icons::PLUS, t("Use a variable for a property")),
        |mut menu| {
            let mut available = false;
            for Bindable { path, label, kind } in &offered {
                let any = doc.design.variables.values().any(|v| v.kind == *kind);
                if any && !bound.contains_key(path.as_str()) {
                    available = true;
                    let path = path.clone();
                    menu = menu.item(item(t(label), move |s, _| {
                        expand("layer-variables");
                        s.ext.design.menu = Some(format!("bound/{path}"));
                        s.ext.design.binding = Some(path.clone());
                    }));
                }
            }
            if !available {
                menu = menu.item(item(t("Design system"), |s, _| {
                    crate::extensions::open_design(s)
                }));
            }
            menu
        },
    );
    let waiting = pending.filter(|path| {
        !bound.contains_key(*path) && offered.iter().any(|property| property.path == **path)
    });
    let rows = bound
        .iter()
        .map(|(path, name)| (*path, *name))
        .chain(waiting.map(|path| (path, None)));
    for (path, name) in rows {
        let kind = name
            .and_then(|name| doc.design.variables.get(name))
            .map(|variable| variable.kind)
            .or_else(|| offered.iter().find(|p| p.path == path).map(|p| p.kind));
        let Some(kind) = kind else { continue };
        let resolve = |theme: &Theme| name.and_then(|name| doc.design.resolve(name, theme).ok());
        let resolved = themes.first().and_then(resolve);
        let mixed = themes
            .iter()
            .skip(1)
            .any(|theme| resolve(theme) != resolved);
        let display = if mixed {
            Some(t("Mixed").to_owned())
        } else {
            resolved.map(variables::shown)
        };
        let choose = menu(
            s,
            layer,
            format!("bound/{path}"),
            &tf("Variable for {0}", &[&label(path)]),
            value(
                "",
                name.unwrap_or(t(if bound.contains_key(path) {
                    "Mixed"
                } else {
                    "Choose…"
                })),
            )
            .h(space::REGULAR),
            |mut menu| {
                let fitting = doc.design.variables.iter().filter(|(_, v)| v.kind == kind);
                for (other, _) in fitting {
                    let (path, to) = (path.to_owned(), other.clone());
                    menu = menu.item(
                        item(other.clone(), move |s, _| bind(s, &path, Some(&to)))
                            .checked(name == Some(other.as_str())),
                    );
                }
                menu
            },
        );
        let gone = path.to_owned();
        let head = row()
            .gap(6.)
            .items_center()
            .child(variables::sample(kind, resolved.filter(|_| !mixed)))
            .child(
                text(label(path))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .grow(1.),
            )
            .children(display.map(|value| {
                text(value)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .max_w(96.)
            }));
        let mut line = row()
            .gap(4.)
            .items_center()
            .child(choose.grow(1.).min_w(0.));
        if bound.contains_key(path) {
            line = line.child(mini(
                format!("unbind/{path}"),
                &icons::MINUS,
                t("Keep the value and stop using the variable"),
                move |s, _| bind(s, &gone, None),
            ));
        }
        body.push(
            col()
                .key(format!("bound-row/{path}"))
                .gap(4.)
                .child(head)
                .child(line),
        );
    }
    if body.is_empty() {
        body.push(
            row()
                .gap(6.)
                .items_center()
                .child(icon(&BOUND, 12.).color(k.c.icon_muted))
                .child(note(t("No property uses a variable.")).grow(1.).min_w(0.)),
        );
    }
    body.push(system);
    block("layer-variables", "Variables", true, vec![add], body)
}

fn theme_axes(s: &Ink, layer: &mut Vec<El>, first: &Node, themes: &[Theme]) -> Option<El> {
    let axes = &s.full().design.themes;
    if axes.is_empty() {
        return None;
    }
    let current = themes.first()?;
    let body = axes
        .iter()
        .map(|(axis, values)| {
            let own = first.design.theme.get(axis);
            let mixed = s.selection.iter().skip(1).any(|id| {
                s.shown()
                    .node(id)
                    .and_then(|node| node.design.theme.get(axis))
                    != own
            }) || themes
                .iter()
                .skip(1)
                .any(|theme| theme.get(axis) != current.get(axis));
            let shown = match (mixed, own) {
                (true, _) => t("Mixed").to_owned(),
                (_, Some(value)) => value.clone(),
                (_, None) => tf(
                    "Inherited {0}",
                    &[current.get(axis).map_or("", String::as_str)],
                ),
            };
            let set = |label: String, to: Option<String>| {
                let axis = axis.clone();
                let on = !mixed && own == to.as_ref();
                item(label, move |s, _| {
                    let ids = s.selection.clone();
                    run(s, "Change theme", |doc| {
                        let choose = |id: &String| doc.choose_theme(id, &axis, to.as_deref());
                        Ok(ids.iter().flat_map(choose).collect())
                    });
                })
                .checked(on)
            };
            let select = menu(
                s,
                layer,
                format!("theme/{axis}"),
                axis,
                value("", &shown).h(space::REGULAR),
                |mut menu| {
                    menu = menu.item(set(t("Inherit").into(), None)).separator();
                    for value in values {
                        menu = menu.item(set(value.clone(), Some(value.clone())));
                    }
                    menu
                },
            );
            labeled(axis, select).key(format!("theme-row/{axis}"))
        })
        .collect();
    Some(block("layer-theme", "Document theme", true, vec![], body))
}

/// Commands for text typed into these sections.
pub fn typed(s: &Ink, what: &What, typed: &str) -> Result<Vec<Command>, String> {
    let doc = s.full();
    let find = |id: &str| {
        doc.design
            .families
            .get(id)
            .cloned()
            .ok_or_else(|| "The family was removed".to_owned())
    };
    match what {
        What::Slot(id) => Ok(vec![set_layer(
            id,
            json!({ "design": { "slot": { "name": typed } } }),
        )]),
        What::Family(id) => {
            let mut family = find(id)?;
            family.name = typed.into();
            Ok(write_family(id, Some(&family)))
        }
        What::Property(id, index) => {
            let mut family = find(id)?;
            if family.properties.iter().any(|p| p.name == typed) {
                return Err(tf("There is already a property {0}", &[typed]));
            }
            let property = family
                .properties
                .get_mut(*index)
                .ok_or("The property was removed")?;
            let from = std::mem::replace(&mut property.name, typed.into());
            for choice in family.variants.values_mut() {
                if let Some(value) = choice.remove(&from) {
                    choice.insert(typed.into(), value);
                }
            }
            Ok(write_family(id, Some(&family)))
        }
        What::Choice(component, property) => {
            let (id, family) = doc
                .family_of(component)
                .ok_or("The component left its family")?;
            let mut family = family.clone();
            if let Some(choice) = family.variants.get_mut(component) {
                choice.insert(property.clone(), typed.into());
            }
            let used: Vec<String> = family
                .variants
                .values()
                .filter_map(|choice| choice.get(property).cloned())
                .collect();
            if let Some(property) = family.properties.iter_mut().find(|p| p.name == *property) {
                property.values.retain(|value| used.contains(value));
                if !property.values.iter().any(|value| value == typed) {
                    property.values.push(typed.into());
                }
            }
            Ok(write_family(id, Some(&family)))
        }
        _ => Ok(vec![]),
    }
}
