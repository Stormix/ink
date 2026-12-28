//! Design system edits that touch several layers at once, as the commands that make them.

use std::collections::BTreeSet;

use ink_model::design::{css, library, starters, tokens};
use ink_model::{
    Command, Document, Point, PropertyKind, PropertyValue, RecipeChoice, RecipePart, SlotContent,
    StyleKind, ThemeChange,
};
use ink_scene::Scene;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::motion_styles::Reduction;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Bind {
        id: String,
        property: String,
        variable: Option<String>,
    },
    ChooseTheme {
        id: String,
        axis: String,
        value: Option<String>,
    },
    RenameVariable {
        from: String,
        to: String,
    },
    DeleteVariable {
        name: String,
    },
    CreateStyle {
        id: String,
        kind: StyleKind,
        name: String,
    },
    ApplyStyle {
        id: String,
        name: String,
    },
    DetachStyle {
        id: String,
        kind: StyleKind,
    },
    UpdateStyle {
        name: String,
        id: String,
    },
    RenameStyle {
        from: String,
        to: String,
    },
    DeleteStyle {
        name: String,
    },
    SaveRecipe {
        id: String,
        name: String,
        parts: Option<BTreeSet<RecipePart>>,
    },
    ApplyRecipe {
        ids: Vec<String>,
        name: String,
        changes: Option<RecipeChoice>,
    },
    UpdateRecipe {
        name: String,
        id: String,
        parts: Option<BTreeSet<RecipePart>>,
    },
    RefreshRecipe {
        name: String,
        changes: Option<RecipeChoice>,
    },
    DetachRecipe {
        ids: Vec<String>,
    },
    RenameRecipe {
        from: String,
        to: String,
    },
    DeleteRecipe {
        name: String,
    },
    CreateMotionStyle {
        id: String,
        animation: String,
        name: String,
    },
    ApplyMotionStyle {
        id: String,
        name: String,
        animation: Option<String>,
        delay_ms: Option<f32>,
    },
    DetachMotionStyle {
        id: String,
        animation: String,
    },
    UpdateMotionStyle {
        name: String,
        id: String,
        animation: String,
    },
    ReduceMotionStyle {
        name: String,
        reduced: Reduction,
    },
    RenameMotionStyle {
        from: String,
        to: String,
    },
    DeleteMotionStyle {
        name: String,
    },
    OfferProperty {
        id: String,
        kind: PropertyKind,
        name: String,
    },
    SetProperty {
        id: String,
        name: String,
        value: Option<PropertyValue>,
    },
    RenameProperty {
        id: String,
        from: String,
        to: String,
    },
    SuggestSwaps {
        id: String,
        name: String,
        components: Vec<String>,
    },
    RemoveProperty {
        id: String,
        name: String,
    },
    SetAxis {
        name: String,
        values: Vec<String>,
    },
    RemoveAxis {
        name: String,
    },
    RenameAxis {
        from: String,
        to: String,
    },
    RenameValue {
        axis: String,
        from: String,
        to: String,
    },
    MakeFamily {
        id: String,
        components: Vec<String>,
    },
    UnmakeComponent {
        id: String,
    },
    SwapComponent {
        id: String,
        master: String,
    },
    ReplaceLayer {
        id: String,
        source: String,
    },
    RestoreLayer {
        id: String,
    },
    RestoreContent {
        id: String,
    },
    FillSlot {
        id: String,
        component: Option<String>,
        #[serde(default)]
        layers: Vec<String>,
    },
    RemoveFromSlot {
        id: String,
    },
    MoveInSlot {
        id: String,
        by: isize,
    },
    Scale {
        ids: Vec<String>,
        by: f32,
        pivot: Option<Point>,
    },
    ImportCss {
        css: String,
    },
    ImportTokens {
        json: String,
    },
    LinkStarter {
        starter: String,
    },
    UnlinkLibrary {
        id: String,
    },
}

/// What an operation will do, and what the agent should know about it.
pub struct Plan {
    pub commands: Vec<Command>,
    /// The page to commit on, when the operation makes its own.
    pub page: Option<String>,
    pub report: Map<String, Value>,
}

impl From<Vec<Command>> for Plan {
    fn from(commands: Vec<Command>) -> Self {
        Self {
            commands,
            page: None,
            report: Map::new(),
        }
    }
}

impl Operation {
    /// The layer an operation is about, if it is not about the document.
    pub fn layer(&self) -> Option<&str> {
        match self {
            Self::Bind { id, .. }
            | Self::ChooseTheme { id, .. }
            | Self::CreateStyle { id, .. }
            | Self::ApplyStyle { id, .. }
            | Self::DetachStyle { id, .. }
            | Self::UpdateStyle { id, .. }
            | Self::SaveRecipe { id, .. }
            | Self::UpdateRecipe { id, .. }
            | Self::CreateMotionStyle { id, .. }
            | Self::ApplyMotionStyle { id, .. }
            | Self::DetachMotionStyle { id, .. }
            | Self::UpdateMotionStyle { id, .. }
            | Self::OfferProperty { id, .. }
            | Self::SetProperty { id, .. }
            | Self::RenameProperty { id, .. }
            | Self::SuggestSwaps { id, .. }
            | Self::RemoveProperty { id, .. }
            | Self::UnmakeComponent { id }
            | Self::SwapComponent { id, .. }
            | Self::ReplaceLayer { id, .. }
            | Self::RestoreLayer { id }
            | Self::RestoreContent { id }
            | Self::FillSlot { id, .. }
            | Self::RemoveFromSlot { id }
            | Self::MoveInSlot { id, .. } => Some(id),
            Self::Scale { ids, .. }
            | Self::ApplyRecipe { ids, .. }
            | Self::DetachRecipe { ids } => ids.first().map(String::as_str),
            _ => None,
        }
    }

    pub fn reaches_every_page(&self) -> bool {
        self.layer().is_none() || matches!(self, Self::UnmakeComponent { .. })
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Bind {
                variable: Some(_), ..
            } => "Bind variable",
            Self::Bind { .. } => "Unbind variable",
            Self::ChooseTheme { .. } => "Choose theme",
            Self::RenameVariable { .. } => "Rename variable",
            Self::DeleteVariable { .. } => "Delete variable",
            Self::CreateStyle { .. } => "Create style",
            Self::ApplyStyle { .. } => "Use style",
            Self::DetachStyle { .. } => "Detach style",
            Self::UpdateStyle { .. } => "Update style",
            Self::RenameStyle { .. } => "Rename style",
            Self::DeleteStyle { .. } => "Delete style",
            Self::SaveRecipe { .. } => "Save recipe",
            Self::ApplyRecipe { .. } => "Use recipe",
            Self::UpdateRecipe { .. } => "Update recipe",
            Self::RefreshRecipe { .. } => "Update layers from recipe",
            Self::DetachRecipe { .. } => "Stop using recipe",
            Self::RenameRecipe { .. } => "Rename recipe",
            Self::DeleteRecipe { .. } => "Delete recipe",
            Self::CreateMotionStyle { .. } => "Create motion style",
            Self::ApplyMotionStyle { .. } => "Use motion style",
            Self::DetachMotionStyle { .. } => "Detach motion style",
            Self::UpdateMotionStyle { .. } => "Update motion style",
            Self::ReduceMotionStyle { .. } => "Change reduced motion",
            Self::RenameMotionStyle { .. } => "Rename motion style",
            Self::DeleteMotionStyle { .. } => "Delete motion style",
            Self::OfferProperty { .. } => "Add property",
            Self::SetProperty { .. } => "Change property",
            Self::RenameProperty { .. } => "Rename property",
            Self::SuggestSwaps { .. } => "Change suggestions",
            Self::RemoveProperty { .. } => "Remove property",
            Self::SetAxis { .. } => "Edit theme",
            Self::RemoveAxis { .. } => "Remove theme",
            Self::RenameAxis { .. } | Self::RenameValue { .. } => "Rename theme",
            Self::MakeFamily { .. } => "Create variants",
            Self::UnmakeComponent { .. } => "Unmake component",
            Self::SwapComponent { .. } => "Swap component",
            Self::ReplaceLayer { .. } => "Replace layer",
            Self::RestoreLayer { .. } => "Restore layer",
            Self::RestoreContent { .. } => "Restore content",
            Self::FillSlot { .. } => "Fill slot",
            Self::RemoveFromSlot { .. } => "Remove from slot",
            Self::MoveInSlot { .. } => "Move in slot",
            Self::Scale { .. } => "Scale",
            Self::ImportCss { .. } => "Import CSS variables",
            Self::ImportTokens { .. } => "Import design tokens",
            Self::LinkStarter { .. } => "Add starter library",
            Self::UnlinkLibrary { .. } => "Unlink library",
        }
    }

    /// `scene` has to be the layout of `doc`, because scaling measures it.
    pub fn plan(self, doc: &Document, scene: &Scene) -> Result<Plan, String> {
        let commands = match self {
            Self::Bind {
                id,
                property,
                variable,
            } => doc.bind(&id, &property, variable.as_deref()),
            Self::ChooseTheme { id, axis, value } => {
                Ok(doc.choose_theme(&id, &axis, value.as_deref()))
            }
            Self::RenameVariable { from, to } => doc.rename_variable(&from, &to),
            Self::DeleteVariable { name } => doc.delete_variable(&name),
            Self::CreateStyle { id, kind, name } => doc.create_style(&id, kind, &name),
            Self::ApplyStyle { id, name } => doc.apply_style(&id, &name),
            Self::DetachStyle { id, kind } => doc.detach_style(&id, kind),
            Self::UpdateStyle { name, id } => doc.update_style(&name, &id),
            Self::RenameStyle { from, to } => doc.rename_style(&from, &to),
            Self::DeleteStyle { name } => doc.delete_style(&name),
            Self::SaveRecipe { id, name, parts } => {
                let (recipe, commands) = doc.save_recipe(&id, &name, parts.as_ref())?;
                let mut plan = Plan::from(commands);
                plan.report.insert("recipe_id".into(), json!(recipe));
                return Ok(plan);
            }
            Self::ApplyRecipe { ids, name, changes } => doc.apply_recipe(&ids, &name, changes),
            Self::UpdateRecipe { name, id, parts } => doc.update_recipe(&name, &id, parts.as_ref()),
            Self::RefreshRecipe { name, changes } => doc.refresh_recipe(&name, changes),
            Self::DetachRecipe { ids } => doc.detach_recipe(&ids),
            Self::RenameRecipe { from, to } => doc.rename_recipe(&from, &to),
            Self::DeleteRecipe { name } => doc.delete_recipe(&name),
            Self::CreateMotionStyle {
                id,
                animation,
                name,
            } => doc.create_motion_style(&id, &animation, &name),
            Self::ApplyMotionStyle {
                id,
                name,
                animation,
                delay_ms,
            } => doc.apply_motion_style(&id, animation.as_deref(), &name, delay_ms),
            Self::DetachMotionStyle { id, animation } => doc.detach_motion_style(&id, &animation),
            Self::UpdateMotionStyle {
                name,
                id,
                animation,
            } => doc.update_motion_style(&name, &id, &animation),
            Self::ReduceMotionStyle { name, reduced } => reduced.plan(doc, &name),
            Self::RenameMotionStyle { from, to } => doc.rename_motion_style(&from, &to),
            Self::DeleteMotionStyle { name } => doc.delete_motion_style(&name),
            Self::OfferProperty { id, kind, name } => doc.offer_property(&id, kind, &name),
            Self::SetProperty { id, name, value } => match value {
                None => doc.reset_property(&id, &name),
                Some(value) => return Ok(swapped(doc.set_property(&id, &name, &value)?)),
            },
            Self::RenameProperty { id, from, to } => doc.rename_property(&id, &from, &to),
            Self::SuggestSwaps {
                id,
                name,
                components,
            } => doc.suggest_swaps(&id, &name, &components),
            Self::RemoveProperty { id, name } => doc.remove_property(&id, &name),
            Self::SetAxis { name, values } => doc.change_theme(&ThemeChange::Axis { name, values }),
            Self::RemoveAxis { name } => doc.change_theme(&ThemeChange::RemoveAxis { name }),
            Self::RenameAxis { from, to } => {
                doc.change_theme(&ThemeChange::RenameAxis { from, to })
            }
            Self::RenameValue { axis, from, to } => {
                doc.change_theme(&ThemeChange::RenameValue { axis, from, to })
            }
            Self::MakeFamily { id, components } => doc.make_family(&id, &components),
            Self::UnmakeComponent { id } => doc.unmake_component(&id),
            Self::SwapComponent { id, master } => {
                return Ok(swapped(doc.swap_layer(&id, &master)?));
            }
            Self::ReplaceLayer { id, source } => doc.replace_layer(&id, &source),
            Self::RestoreLayer { id } => match id.split_once('/') {
                Some((instance, path)) => Ok(doc.restore_layer(instance, path)),
                None => Err("give a node inside an instance, such as card/title".into()),
            },
            Self::RestoreContent { id } => doc.restore_content(&id),
            Self::FillSlot {
                id,
                component,
                layers,
            } => {
                let content = match (component, layers.is_empty()) {
                    (Some(component), true) => SlotContent::Component(component),
                    (None, false) => SlotContent::Layers(scene.starts(layers)?),
                    _ => return Err("give either component or layers".into()),
                };
                doc.fill_slot(&id, &content)
            }
            Self::RemoveFromSlot { id } => doc.remove_from_slot(&id),
            Self::MoveInSlot { id, by } => doc.move_in_slot(&id, by),
            Self::Scale { ids, by, pivot } => doc.scale(&pivots(scene, ids, pivot)?, by),
            Self::ImportCss { css } => return Ok(imported(&css::import(&doc.design, &css)?)),
            Self::ImportTokens { json } => {
                return Ok(imported(&tokens::import(&doc.design, &json)?));
            }
            Self::LinkStarter { starter } => return link_starter(doc, &starter),
            Self::UnlinkLibrary { id } => library::unlink(doc, &id),
        };
        commands.map(Plan::from)
    }
}

fn swapped(swap: ink_model::Swap) -> Plan {
    let mut plan = Plan::from(swap.commands);
    if !swap.lost.is_empty() {
        plan.report
            .insert("overrides_lost_on".into(), json!(swap.lost));
    }
    plan
}

fn imported(import: &css::Import) -> Plan {
    let mut plan = Plan::from(css::import_commands(import));
    let report = json!({
        "variables": import.variables.keys().collect::<Vec<_>>(),
        "styles": import.styles.keys().collect::<Vec<_>>(),
        "themes": import.themes,
        "notes": import.notes,
    });
    plan.report.insert("imported".into(), report);
    plan
}

/// Copies a starter's components and variables in, or refreshes the copies.
fn link_starter(doc: &Document, key: &str) -> Result<Plan, String> {
    let starter = starters::ALL
        .iter()
        .find(|starter| starter.key == key)
        .ok_or_else(|| {
            let keys: Vec<_> = starters::ALL.iter().map(|starter| starter.key).collect();
            format!("There is no starter {key}. Choose one of {keys:?}")
        })?;
    let source = format!("{}{key}", starters::SCHEME);
    let content = starters::document(key).ok_or("The starter could not be built")?;
    let id = doc
        .design
        .libraries
        .iter()
        .find(|(_, link)| link.source == source)
        .map_or_else(|| library::link_id(doc, starter.name), |(id, _)| id.clone());
    let made = library::plan(doc, &id, starter.name, &source, &content)?;
    let conflicts = made.review.iter();
    let conflicts: Vec<_> = conflicts
        .filter(|change| change.action == library::LibraryAction::Conflict)
        .map(|change| &change.id)
        .collect();
    if !conflicts.is_empty() {
        return Err(format!(
            "{conflicts:?} changed both here and in the library; decide with review_library and update_library"
        ));
    }
    let mut plan = Plan::from(made.commands);
    plan.page = Some(made.page);
    plan.report.insert(
        "library".into(),
        json!({ "id": id, "added": made.added, "updated": made.updated, "removed": made.removed }),
    );
    Ok(plan)
}

/// Pairs each layer with the shared pivot in its parent's coordinates.
fn pivots(
    scene: &Scene,
    ids: Vec<String>,
    pivot: Option<Point>,
) -> Result<Vec<(String, Point)>, String> {
    let item = |id: &str| {
        scene
            .get(id)
            .ok_or_else(|| format!("There is no layer {id}"))
    };
    let mut corners: Option<[f32; 4]> = None;
    for id in &ids {
        let b = item(id)?.bounds;
        let own = [b.x, b.y, b.x + b.width, b.y + b.height];
        corners = Some(corners.map_or(own, |c| {
            [
                c[0].min(own[0]),
                c[1].min(own[1]),
                c[2].max(own[2]),
                c[3].max(own[3]),
            ]
        }));
    }
    let [left, top, right, bottom] = corners.ok_or("Give at least one layer")?;
    let pivot = pivot.unwrap_or(Point {
        x: (left + right) / 2.,
        y: (top + bottom) / 2.,
    });
    ids.into_iter()
        .map(|id| {
            let parent = item(&id)?.parent.as_deref();
            let local = parent.map_or(Ok(pivot), |parent| Ok(item(parent)?.to_local(pivot)));
            local.map(|local| (id, local))
        })
        .collect()
}
