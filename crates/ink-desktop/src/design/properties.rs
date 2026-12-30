//! Component properties: what a component offers its instances by name, and setting it on one.

use ink_model::{InstanceProperty, Node, PropertyKind, PropertyValue, Swap, set_layer};
use rune::{El, col, row, text};
use serde_json::json;

use super::{What, button, editable_cell, inspect, item, menu, note, run, value};
use crate::{
    icons,
    settings::{t, tf},
    state::Ink,
    theme::{kit, space},
    widgets::{mini, section},
};

fn describe(kind: PropertyKind) -> &'static str {
    match kind {
        PropertyKind::Text => "Text",
        PropertyKind::Visible => "Visibility",
        PropertyKind::Swap => "Swap",
    }
}

// On an instance

/// Sets a property on an instance and says what a swap could not carry over.
fn set(s: &mut Ink, id: &str, name: &str, value: &PropertyValue) {
    let mut lost = vec![];
    let done = run(s, "Change property", |doc| {
        let Swap {
            commands,
            lost: gone,
        } = doc.set_property(id, name, value)?;
        lost = gone;
        Ok(commands)
    });
    if done && !lost.is_empty() {
        s.say(
            t("Some changes had no matching layer"),
            tf("They were on {0}", &[&lost.join(", ")]),
        );
    }
}

/// The properties an instance's component offers, with what they are now.
pub fn of_instance(s: &Ink, layer: &mut Vec<El>, id: &str) -> Option<El> {
    let properties = s.full().instance_properties(&s.shown().expanded, id);
    if properties.is_empty() {
        return None;
    }
    let rows = properties.iter().map(|own| knob(s, layer, id, own));
    Some(section("Properties", vec![], rows.collect()))
}

fn knob(s: &Ink, layer: &mut Vec<El>, id: &str, own: &InstanceProperty) -> El {
    let name = &own.name;
    let control = match &own.value {
        PropertyValue::Visible(on) => {
            let (id, name, on) = (id.to_owned(), name.clone(), *on);
            row().h(space::REGULAR).items_center().justify_end().child(
                crate::widgets::switch(on, name.clone())
                    .on_toggle(move |s: &mut Ink| {
                        set(s, &id, &name, &PropertyValue::Visible(!on));
                    })
                    .build(),
            )
        }
        PropertyValue::Text(shown) if own.kind == PropertyKind::Text => {
            editable_cell(s, What::Knob(id.into(), name.clone()), shown, name)
        }
        PropertyValue::Text(master) => {
            let doc = s.full();
            let shown = doc.nodes.get(master).map_or("", |node| node.name.as_str());
            let (id, wanted) = (id.to_owned(), name.clone());
            menu(
                s,
                layer,
                format!("knob/{id}/{name}"),
                name,
                value("", shown).h(space::REGULAR),
                |menu| {
                    inspect::components(
                        menu,
                        doc,
                        &own.suggestions,
                        Some(master),
                        move |s, master| {
                            set(s, &id, &wanted, &PropertyValue::Text(master.into()));
                        },
                    )
                },
            )
        }
    };
    let mut line = row()
        .gap(space::TIGHT)
        .items_center()
        .child(control.grow(1.).min_w(0.));
    if own.changed {
        let (id, name) = (id.to_owned(), name.clone());
        line = line.child(mini(
            format!("knob-reset/{name}"),
            &icons::UNDO,
            "Restore the component’s version",
            move |s, _| {
                run(s, "Reset property", |doc| doc.reset_property(&id, &name));
            },
        ));
    }
    inspect::labeled(name, line).key(format!("knob-row/{name}"))
}

// On a component

/// What a component offers, for its own inspector.
pub fn of_component(s: &Ink, layer: &mut Vec<El>, id: &str) -> Option<El> {
    let doc = s.full();
    let node = doc.nodes.get(id)?;
    if node.kind == ink_model::Kind::Instance || doc.library_of(id).is_some() {
        return None;
    }
    let mut body = vec![];
    if node.design.properties.is_empty() {
        body.push(note(t(
            "Select a layer inside this component to let instances change its text, hide it or swap it.",
        )));
    }
    for (name, property) in &node.design.properties {
        let first = property
            .target
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        let there = doc.nodes.get(&first).map(|node| node.name.clone());
        let missing = doc.property_path(node, &property.target).is_none();
        let detail = match there.filter(|_| !missing) {
            Some(layer) => tf("{0}, {1}", &[t(describe(property.kind)), &layer]),
            None => t("Its layer is gone").to_owned(),
        };
        let (gone, owner) = (name.clone(), id.to_owned());
        let mut line = row().gap(space::TIGHT).items_center().child(
            editable_cell(
                s,
                What::Offer(id.into(), name.clone()),
                name,
                t("Property name"),
            )
            .grow(1.)
            .min_w(0.),
        );
        if !missing {
            line = line.child(mini(
                format!("offer-go/{name}"),
                &icons::CHEVRON_RIGHT,
                "Show layer",
                move |s, _| {
                    s.reveal_layer(&first);
                },
            ));
        }
        line = line.child(mini(
            format!("offer-remove/{name}"),
            &icons::MINUS,
            "Stop offering this",
            move |s, _| {
                run(s, "Remove property", |doc| {
                    doc.remove_property(&owner, &gone)
                });
            },
        ));
        let mut entry = col()
            .key(format!("offer/{name}"))
            .gap(space::TIGHT)
            .child(line)
            .child(note(detail).font(kit().ty.ui).pl(space::ROW));
        if property.kind == PropertyKind::Swap {
            entry = entry.child(suggestions(s, layer, id, name, &property.suggestions));
        }
        body.push(entry);
    }
    Some(section("Properties", vec![], body))
}

fn suggestions(s: &Ink, layer: &mut Vec<El>, id: &str, name: &str, chosen: &[String]) -> El {
    let doc = s.full();
    let names = chosen.iter().filter_map(|id| doc.nodes.get(id));
    let names: Vec<&str> = names.map(|node| node.name.as_str()).collect();
    let shown = if names.is_empty() {
        t("Any component").to_owned()
    } else {
        names.join(", ")
    };
    let menu = menu(
        s,
        layer,
        format!("offer-suggest/{name}"),
        t("Suggested components"),
        value("", &shown).h(space::REGULAR),
        |mut menu| {
            for hit in doc.search_components("") {
                if hit.id == id {
                    continue;
                }
                let on = chosen.contains(&hit.id);
                let mut next = chosen.to_vec();
                if on {
                    next.retain(|id| *id != hit.id);
                } else {
                    next.push(hit.id);
                }
                let (id, name) = (id.to_owned(), name.to_owned());
                menu = menu.item(
                    item(hit.name, move |s, _| {
                        run(s, "Change suggestions", |doc| {
                            doc.suggest_swaps(&id, &name, &next)
                        });
                    })
                    .checked(on),
                );
            }
            menu
        },
    );
    inspect::labeled(t("Suggest"), menu)
}

/// On a layer inside a component: what instances may change about it.
pub fn of_layer(s: &Ink, id: &str, component: &Node) -> Option<El> {
    let doc = s.full();
    let node = doc.nodes.get(id)?;
    if component.kind == ink_model::Kind::Instance || doc.library_of(&component.id).is_some() {
        return None;
    }
    let own: Vec<_> = component
        .design
        .properties
        .iter()
        .filter(|(_, property)| property.target == id)
        .collect();
    let mut body = vec![];
    for (name, property) in &own {
        body.push(
            row()
                .key(format!("offered/{name}"))
                .items_center()
                .gap(space::ROW)
                .h(space::REGULAR)
                .child(
                    text(name.as_str())
                        .font(kit().ty.ui)
                        .color(kit().c.text_base)
                        .truncate()
                        .help_when_truncated(name.as_str())
                        .grow(1.)
                        .min_w(0.),
                )
                .child(note(t(describe(property.kind)))),
        );
    }
    for kind in PropertyKind::offered(node) {
        if own.iter().any(|(_, property)| property.kind == kind) {
            continue;
        }
        let words = match kind {
            PropertyKind::Text => "Let instances set the text",
            PropertyKind::Visible => "Let instances hide it",
            PropertyKind::Swap => "Let instances swap it",
        };
        let id = id.to_owned();
        body.push(
            button(&format!("offer/{kind:?}"), t(words), move |s, _| {
                offer(s, &id, kind)
            })
            .h(space::REGULAR),
        );
    }
    let owner = component.id.clone();
    let go = mini(
        "show-property-owner".into(),
        &icons::COMPONENT,
        t("Go to component"),
        move |s, _| {
            s.reveal_layer(&owner);
        },
    );
    Some(section("Component property", vec![go], body))
}

fn offer(s: &mut Ink, id: &str, kind: PropertyKind) {
    let doc = s.full();
    let Some(node) = doc.nodes.get(id) else {
        return;
    };
    let base = match kind {
        PropertyKind::Visible => tf("Show {0}", &[&node.name]),
        _ => node.name.clone(),
    };
    let taken = |name: &str| {
        let component = doc.component_around(id);
        component.is_some_and(|component: &Node| component.design.properties.contains_key(name))
    };
    let name = super::variables::unused(&base, taken);
    if run(s, "Add property", |doc| doc.offer_property(id, kind, &name)) {
        s.say(
            tf("Instances can now set {0}", &[&name]),
            t("Rename it on the component."),
        );
    }
}

/// Commands for text typed into these controls.
pub fn typed(s: &Ink, what: &What, typed: &str) -> Result<Vec<ink_model::Command>, String> {
    let doc = s.full();
    match what {
        What::Knob(id, name) => {
            let value = PropertyValue::Text(typed.into());
            Ok(doc.set_property(id, name, &value)?.commands)
        }
        What::Offer(component, from) => doc.rename_property(component, from, typed),
        What::Slot(id) => Ok(vec![set_layer(
            id,
            json!({ "design": { "slot": { "name": typed } } }),
        )]),
        _ => Ok(vec![]),
    }
}
