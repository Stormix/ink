//! What a layer has to do with values, scrolling and where to start.

use ink_model::{Node, Pin, Scalar, Scroll, Tests, Tie};
use rune::El;
use serde_json::{Value, json};

use super::{
    components,
    fields::{button, checkbox, name, text_box},
    steps::{first_test, scalar, tests},
    values_here,
};
use crate::{
    icons,
    inspector::note,
    prototype::fold,
    settings::{t, tf},
    state::{Ink, patch},
    widgets::{mini, select, select_names},
};

const NONE: &str = "";

pub(super) fn set(s: &mut Ink, label: &str, setting: &str, value: Value) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    if !s.finish_drafts() {
        return;
    }
    let base = s.revision();
    let design = json!({ "prototype": { setting: value } });
    let commands = s.set(&id, patch([("design", design)]));
    s.apply_from(base, label, commands);
}

fn own_values(s: &Ink) -> serde_json::Map<String, Value> {
    let id = s.single().unwrap_or_default();
    let node = s.committed().node(id);
    let values = node.and_then(|node| node.design.prototype.get("values").cloned());
    match values {
        Some(Value::Object(values)) => values,
        _ => serde_json::Map::new(),
    }
}

fn set_values(s: &mut Ink, label: &str, values: serde_json::Map<String, Value>) {
    let value = if values.is_empty() {
        Value::Null
    } else {
        Value::Object(values)
    };
    set(s, label, "values", value);
}

/// Whether values can belong to a layer: a screen, or a component for each of its instances.
fn owns_values(s: &Ink, id: &str, node: &Node) -> bool {
    node.component || is_top(s, id, node)
}

/// Whether a layer is a screen that a prototype can start from.
pub fn is_top(s: &Ink, id: &str, node: &Node) -> bool {
    let doc = s.full();
    doc.roots.iter().any(|root| root == id) && doc.is_screen(id) && !node.component
}

pub fn controls(s: &Ink, layer: &mut Vec<El>, id: &str, node: &Node) -> Vec<El> {
    let design = &node.design;
    let mut body = vec![];
    let is_top = is_top(s, id, node);
    if is_top {
        let start = design.start();
        let own = node.name.clone();
        body.push(checkbox("Starting point", start.is_some(), move |s, on| {
            let value = if on {
                json!({ "name": own })
            } else {
                Value::Null
            };
            set(s, "Set starting point", "start", value);
        }));
        if let Some(start) = start {
            let key = "prototype-start".to_owned();
            body.push(text_box(s, key, "Name", &start.name, |s, typed| {
                let typed = typed.trim();
                if !typed.is_empty() {
                    set(
                        s,
                        "Rename starting point",
                        "start",
                        json!({ "name": typed }),
                    );
                }
            }));
        }
    }
    if owns_values(s, id, node) {
        body.extend(list(s, design.values()));
    }
    let names = values_here(s);
    let is_text = node.kind == ink_model::Kind::Text;
    if !names.is_empty() {
        let holds_text = |id: &str| {
            let mut inside = s.shown().scene.items.iter();
            inside.any(|item| {
                item.node.kind == ink_model::Kind::Text
                    && s.shown().ancestry(&item.node.id).any(|around| around == id)
            })
        };
        if is_text || node.kind == ink_model::Kind::Frame && !is_top && holds_text(id) {
            body.push(value_select(
                s,
                layer,
                "input",
                "Typing changes",
                &names,
                node,
            ));
        }
        if is_text && design.input().is_none() {
            body.push(value_select(
                s,
                layer,
                "shows",
                "Shows the value",
                &names,
                node,
            ));
        }
        body.extend(tie(s, layer, id, node));
        if !is_top {
            body.extend(visible(s, layer, node));
        }
    }
    if node.kind == ink_model::Kind::Frame {
        let options = [
            (NONE, "Off"),
            ("vertical", "Up and down"),
            ("horizontal", "Sideways"),
            ("both", "Both ways"),
        ];
        let current = match design.scroll() {
            None => NONE,
            Some(Scroll::Vertical) => "vertical",
            Some(Scroll::Horizontal) => "horizontal",
            Some(Scroll::Both) => "both",
        };
        let height = s
            .shown()
            .item(id)
            .map_or(node.height, |item| item.local.height);
        let add_fold = is_top && design.fold().is_none() && crate::theme::ink().wet.is_some();
        body.push(select(
            s,
            layer,
            "prototype-scroll",
            "Scrolls",
            &options,
            Some(current),
            move |s, value, _| {
                if add_fold && matches!(value, "vertical" | "both") {
                    if !s.finish_drafts() {
                        return;
                    }
                    let Some(id) = s.single() else { return };
                    let design =
                        json!({ "prototype": { "scroll": value, "fold": fold::initial(height) } });
                    let commands = s.set(id, patch([("design", design)]));
                    s.apply_from(s.revision(), "Change scrolling", commands);
                    return;
                }
                let value = if value == NONE {
                    Value::Null
                } else {
                    json!(value)
                };
                set(s, "Change scrolling", "scroll", value);
            },
        ));
        if is_top && matches!(current, "vertical" | "both") {
            let shown = design
                .fold()
                .map(|value| value.round().to_string())
                .unwrap_or_default();
            body.push(
                rune::row()
                    .w_full()
                    .items_center()
                    .child(
                        rune::text(t("Fold"))
                            .font(crate::theme::kit().ty.ui)
                            .grow(1.),
                    )
                    .child(text_box(
                        s,
                        "prototype-fold".into(),
                        "Auto",
                        &shown,
                        move |s, value| {
                            let value = value.trim();
                            if value.is_empty() {
                                set(s, "Reset fold", "fold", Value::Null);
                            } else if let Ok(value) = value.parse::<f32>()
                                && value.is_finite()
                            {
                                set(
                                    s,
                                    "Change fold",
                                    "fold",
                                    json!(value.round().clamp(1., height.floor().max(1.))),
                                );
                            }
                        },
                    )),
            );
        }
    }
    let parent = s
        .shown()
        .parent(id)
        .and_then(|parent| s.shown().node(parent));
    if parent.is_some_and(|parent| parent.design.scroll().is_some()) {
        let options = [
            (NONE, "Moves along"),
            ("fixed", "Stays in place"),
            ("sticky", "Stops at the edge"),
        ];
        let current = match design.pin() {
            None => NONE,
            Some(Pin::Fixed) => "fixed",
            Some(Pin::Sticky) => "sticky",
        };
        body.push(select(
            s,
            layer,
            "prototype-pin",
            "When scrolling",
            &options,
            Some(current),
            |s, value, _| {
                let value = if value == NONE {
                    Value::Null
                } else {
                    json!(value)
                };
                set(s, "Change pin", "pin", value);
            },
        ));
    }
    body
}

/// The values of a layer, with what they are at first.
fn list(s: &Ink, values: std::collections::BTreeMap<String, Scalar>) -> Vec<El> {
    let mut body = vec![];
    if values.is_empty() {
        body.push(note(
            "Values remember what someone types, picks or counts while they use the design.",
        ));
    }
    for (name, first) in &values {
        let (from, before) = (name.clone(), name.clone());
        let key = |part: &str| format!("prototype-value-{name}-{part}");
        let named = text_box(s, key("name"), "Name", name, move |s, typed| {
            let typed = typed.trim();
            let mut values = own_values(s);
            if typed.is_empty() || values.contains_key(typed) {
                return;
            }
            if let Some(first) = values.remove(&from) {
                values.insert(typed.into(), first);
                set_values(s, "Rename value", values);
            }
        });
        let first = text_box(s, key("first"), "Empty", &first.shown(), move |s, typed| {
            let mut values = own_values(s);
            values.insert(before.clone(), json!(scalar(typed)));
            set_values(s, "Change first value", values);
        });
        let gone = name.clone();
        let remove = mini(
            key("remove"),
            &icons::CLOSE,
            t("Remove value"),
            move |s, _| {
                let mut values = own_values(s);
                values.remove(&gone);
                set_values(s, "Remove value", values);
            },
        );
        body.push(
            rune::row()
                .w_full()
                .gap(6.)
                .items_center()
                .child(named)
                .child(first)
                .child(remove),
        );
    }
    body.push(button(
        "prototype-add-value",
        "Add value",
        |button| button,
        |s, _| {
            let mut values = own_values(s);
            let mut name = t("value").to_owned();
            let mut count = 2;
            while values.contains_key(&name) {
                name = format!("{} {count}", t("value"));
                count += 1;
            }
            values.insert(name, json!(""));
            set_values(s, "Add value", values);
        },
    ));
    body
}

fn value_select(
    s: &Ink,
    layer: &mut Vec<El>,
    setting: &'static str,
    label: &'static str,
    names: &[String],
    node: &Node,
) -> El {
    let current = node.design.prototype.get(setting);
    let current = current.and_then(|value| value.get("value")?.as_str());
    let mut options = vec![(NONE, t("Nothing"))];
    options.extend(names.iter().map(|name| (name.as_str(), name.as_str())));
    if let Some(current) = current.filter(|name| !names.iter().any(|known| known == name)) {
        options.push((current, current));
    }
    select_names(
        s,
        layer,
        name(format!("prototype-{setting}")),
        label,
        &options,
        Some(current.unwrap_or(NONE)),
        move |s, value, _| {
            let value = if value == NONE {
                Value::Null
            } else {
                json!({ "value": value })
            };
            set(s, "Change value", setting, value);
        },
    )
}

/// Which variant an instance shows, going by values.
fn tie(s: &Ink, layer: &mut Vec<El>, id: &str, node: &Node) -> Vec<El> {
    let doc = s.full();
    let around = components(s, id);
    let Some((component, _)) = around
        .first()
        .filter(|_| node.component || s.shown().is_instance(id) || crate::state::is_virtual(id))
    else {
        return vec![];
    };
    let family = doc.built_on(component).find_map(|id| doc.family_of(id));
    let Some((_, family)) = family else {
        return vec![];
    };
    let own = node.design.tie();
    let first = family
        .properties
        .iter()
        .find(|property| property.values.len() > 1);
    let Some(first) = first.cloned() else {
        return vec![];
    };
    let on = own.is_some();
    let (property, values) = (first.name.clone(), first.values.clone());
    let whose = id.to_owned();
    let mut body = vec![checkbox("Variant follows values", on, move |s, on| {
        let value = if on {
            let tie = Tie {
                tests: vec![first_test(s, &whose)],
                any: false,
                property: property.clone(),
                on: values[values.len() - 1].clone(),
                off: values[0].clone(),
            };
            json!(tie)
        } else {
            Value::Null
        };
        set(s, "Change what the variant follows", "tie", value);
    })];
    let Some(own) = own else {
        return body;
    };
    let kept = own.clone();
    body.extend(tests(
        s,
        layer,
        "prototype-tie",
        id,
        &own.tests,
        own.any,
        move |s, tests, any| {
            let tie = Tie {
                tests,
                any,
                ..kept.clone()
            };
            set(s, "Change what the variant follows", "tie", json!(tie));
        },
    ));
    let properties: Vec<(&str, &str)> = family
        .properties
        .iter()
        .map(|property| (property.name.as_str(), property.name.as_str()))
        .collect();
    if properties.len() > 1 {
        let (kept, all) = (own.clone(), family.properties.clone());
        body.push(select_names(
            s,
            layer,
            "prototype-tie-property",
            "Property",
            &properties,
            Some(&own.property),
            move |s, name, _| {
                if name == kept.property {
                    return;
                }
                let values = all.iter().find(|property| property.name == name);
                let values = values.map_or(&[][..], |property| &property.values);
                let (Some(off), Some(on)) = (values.first(), values.last()) else {
                    return;
                };
                let tie = Tie {
                    property: name.into(),
                    on: on.clone(),
                    off: off.clone(),
                    ..kept.clone()
                };
                set(s, "Change what the variant follows", "tie", json!(tie));
            },
        ));
    }
    let property = family.properties.iter().find(|p| p.name == own.property);
    let values = property.map_or(&[][..], |property| &property.values);
    let values: Vec<(&str, &str)> = values.iter().map(|v| (v.as_str(), v.as_str())).collect();
    for (key, label, current, is_on) in [
        ("prototype-tie-on", "Then", &own.on, true),
        ("prototype-tie-off", "Otherwise", &own.off, false),
    ] {
        let kept = own.clone();
        body.push(select_names(
            s,
            layer,
            key,
            label,
            &values,
            Some(current),
            move |s, value, _| {
                let mut tie = kept.clone();
                *(if is_on { &mut tie.on } else { &mut tie.off }) = value.into();
                set(s, "Change what the variant follows", "tie", json!(tie));
            },
        ));
    }
    body
}

/// When a layer shows.
fn visible(s: &Ink, layer: &mut Vec<El>, node: &Node) -> Vec<El> {
    let own = node.design.shows_when();
    let id = node.id.clone();
    let mut body = vec![checkbox(
        "Show it only when…",
        own.is_some(),
        move |s, on| {
            let value = if on {
                json!(Tests {
                    tests: vec![first_test(s, &id)],
                    any: false,
                })
            } else {
                Value::Null
            };
            set(s, "Change when it shows", "visible", value);
        },
    )];
    if let Some(own) = own {
        body.extend(tests(
            s,
            layer,
            "prototype-visible",
            &node.id,
            &own.tests,
            own.any,
            |s, tests, any| {
                set(
                    s,
                    "Change when it shows",
                    "visible",
                    json!(Tests { tests, any }),
                );
            },
        ));
    }
    body
}

/// How many settings are on, without those that other sections show.
fn count(node: &Node) -> usize {
    let elsewhere = |name: &str| {
        matches!(name, "states" | "pair" | "tests" | "reactions" | "drag")
            || name.starts_with(ink_model::IN)
    };
    let names = node.design.prototype.keys();
    names.filter(|name| !elsewhere(name)).count()
}

pub fn is_set(node: &Node) -> bool {
    count(node) > 0
}

/// What the section is called in the list of settings that are on.
pub fn title(node: &Node) -> String {
    let count = count(node);
    match count {
        0 => t("Values and scrolling").into(),
        _ => tf("Values and scrolling ({0})", &[&count.to_string()]),
    }
}
