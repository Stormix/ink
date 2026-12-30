//! What a proposed edit changes, judged by its result and not by the commands that make it.
use std::collections::BTreeMap;

use ink_model::design::{DesignSystem, StyleKind, Term, Theme, VariableKind};
use ink_model::{Document, Kind, MODEL_MIME};

use super::chat::denied;
use crate::wire::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdditionKind {
    /// Its value where no layer chooses a theme, when it has one.
    Color(Option<String>),
    Number,
    Text,
    Switch,
    TextStyle,
    EffectStyle,
    Recipe,
    MotionStyle,
    Theme,
    Component,
    Image,
    Font,
    /// A 3D model for paints to show.
    Model,
}

/// Something the whole design gets from an edit, which a picture of its layers does not show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addition {
    pub name: String,
    pub kind: AdditionKind,
}

pub(super) struct Reach {
    /// The new top-level layers, and the layers from before that change.
    pub targets: Vec<String>,
    /// Every target is new.
    pub new_frames: bool,
    pub adds: Vec<Addition>,
}

/// Fails when the edit would change something the user can't see in its picture.
pub(super) fn of(before: &Document, after: &Document, page: &str) -> Result<Reach, Fault> {
    let mut adds = shared(before, after)?;
    let mut targets = Vec::new();
    let mut new_frames = true;
    for (id, node) in &after.nodes {
        match before.nodes.get(id) {
            Some(old) if old == node => continue,
            Some(_) => {
                new_frames = false;
                targets.push(id.clone());
            }
            None => {
                if node.component {
                    adds.push(Addition {
                        name: node.name.clone(),
                        kind: AdditionKind::Component,
                    });
                }
                if !after.roots.contains(id) {
                    continue;
                }
                if !matches!(node.kind, Kind::Frame | Kind::Group | Kind::Instance) {
                    return Err(denied(
                        "Put new layers in a frame. Only frames, groups and instances can be at the top level.",
                    ));
                }
                targets.push(id.clone());
            }
        }
        if after.page_of(id) != Some(page) {
            return Err(denied("Propose changes to one page at a time."));
        }
    }
    let mut kept = after
        .roots
        .iter()
        .filter(|id| before.nodes.contains_key(*id));
    if !before.roots.iter().all(|id| kept.next() == Some(id)) {
        return Err(denied(
            "A proposal can't delete, reorder or nest top-level layers. The user can do that, or give this chat Can edit.",
        ));
    }
    if targets.is_empty() {
        return Err(Fault::invalid(if adds.is_empty() {
            "This proposal would not change any layers."
        } else {
            "Add variables, styles and images together with the layers that use them."
        }));
    }
    Ok(Reach {
        targets,
        new_frames,
        adds,
    })
}

/// What the edit adds outside the layers. It may add, but not change what others already use.
fn shared(before: &Document, after: &Document) -> Result<Vec<Addition>, Fault> {
    // Naming every field makes a new one a decision here.
    let Document {
        version: _,
        id: _,
        name,
        revision: _,
        pages,
        slides,
        comments,
        design,
        fonts,
        roots: _,
        nodes: _,
        assets,
    } = after;
    if (name, pages, slides, comments)
        != (
            &before.name,
            &before.pages,
            &before.slides,
            &before.comments,
        )
    {
        return Err(denied(
            "A proposal can't change the document's name, pages, slides or comments. That needs Can edit.",
        ));
    }
    let DesignSystem {
        themes,
        theme,
        variables,
        styles,
        recipes,
        motion_styles,
        families,
        libraries,
        light,
    } = design;
    let old = &before.design;
    if (theme, libraries, light) != (&old.theme, &old.libraries, &old.light) {
        return Err(denied(
            "A proposal can't change the document's theme, light or libraries. That needs Can edit.",
        ));
    }
    let mut adds = Vec::new();
    for (name, variable) in added("variable", &old.variables, variables)? {
        let kind = match variable.kind {
            VariableKind::Color => {
                AdditionKind::Color(match design.resolve(name, &Theme::default()) {
                    Ok(Term::Text(color)) => Some(color.clone()),
                    _ => None,
                })
            }
            VariableKind::Number => AdditionKind::Number,
            VariableKind::Text => AdditionKind::Text,
            VariableKind::Boolean => AdditionKind::Switch,
        };
        adds.push(Addition {
            name: name.clone(),
            kind,
        });
    }
    let mut add = |name: &str, kind| {
        adds.push(Addition {
            name: name.into(),
            kind,
        });
    };
    for (name, style) in added("style", &old.styles, styles)? {
        add(
            name,
            match style.kind {
                StyleKind::Text => AdditionKind::TextStyle,
                StyleKind::Effects => AdditionKind::EffectStyle,
            },
        );
    }
    for (_, recipe) in added("recipe", &old.recipes, recipes)? {
        add(&recipe.name, AdditionKind::Recipe);
    }
    for (name, _) in added("motion style", &old.motion_styles, motion_styles)? {
        add(name, AdditionKind::MotionStyle);
    }
    added("component family", &old.families, families)?;
    for (name, _) in added("theme", &old.themes, themes)? {
        add(name, AdditionKind::Theme);
    }
    for (_, asset) in added("file", &before.assets, assets)? {
        if asset.mime.starts_with("image/") || asset.mime.starts_with("video/") {
            add("", AdditionKind::Image);
        } else if asset.mime == MODEL_MIME {
            add("3D model", AdditionKind::Model);
        }
    }
    if !fonts.starts_with(&before.fonts) {
        return Err(changed("font", ""));
    }
    for font in &fonts[before.fonts.len()..] {
        add(&font.family, AdditionKind::Font);
    }
    Ok(adds)
}

fn changed(what: &str, name: &str) -> Fault {
    denied(&format!(
        "A proposal can add a {what} but not change or remove {}, because other layers may use it. Use another name, or the user can give this chat Can edit.",
        if name.is_empty() {
            "an existing one".to_owned()
        } else {
            format!("'{name}'")
        }
    ))
}

fn added<'a, T: PartialEq>(
    what: &str,
    before: &BTreeMap<String, T>,
    after: &'a BTreeMap<String, T>,
) -> Result<Vec<(&'a String, &'a T)>, Fault> {
    if let Some((name, _)) = before
        .iter()
        .find(|(name, old)| after.get(*name) != Some(*old))
    {
        return Err(changed(what, name));
    }
    Ok(after
        .iter()
        .filter(|(name, _)| !before.contains_key(*name))
        .collect())
}
