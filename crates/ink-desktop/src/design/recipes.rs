//! Effect recipes in the inspector: saving a look, putting it on layers and keeping them in step.

use ink_model::{Command, Node, Recipe, RecipeChoice, RecipePart, RecipeState};
use rune::{El, col, row};

use super::{What, button, editable, item, menu, note, run, start, value};
use crate::{
    icons,
    settings::{t, tf, tn},
    state::Ink,
    widgets::{folded_section, mini, section, word_pair},
};

/// A question about layers that have something of their own where a recipe would go.
struct Ask {
    recipe: String,
    /// The layers to put it on. Without any, every layer that uses it gets refreshed.
    layers: Option<Vec<String>>,
    /// What was selected when it came up.
    selection: Vec<String>,
    revision: u64,
    message: String,
}

#[derive(Default)]
pub struct State {
    ask: Option<Ask>,
}

fn part_label(key: &str) -> String {
    match key {
        "fills" => t("Fills").into(),
        "stroke" => t("Stroke").into(),
        "effects" => t("Effects").into(),
        "finish" => t("Finish").into(),
        "motion" => t("Motion").into(),
        _ => match key.strip_prefix("motion.") {
            Some(name) => tf("{0} animation", &[name]),
            None => key.into(),
        },
    }
}

fn part_names<'a>(keys: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<_> = keys.into_iter().map(part_label).collect();
    names.join(", ")
}

/// The Recipe section, for looks saved together.
pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    // A state keeps only what differs from rest, so it can't use a recipe of its own.
    if s.selection.is_empty() || crate::prototype::posing::current(s).is_some() {
        return None;
    }
    let body = vec![body(s, layer)];
    Some(if s.full().design.recipes.is_empty() {
        folded_section("recipe", "Recipe", body)
    } else {
        section("Recipe", vec![], body)
    })
}

/// The recipe a layer used last, if it is still there.
fn used<'a>(s: &'a Ink, node: &Node) -> Option<(&'a str, &'a Recipe)> {
    let id = &node.design.recipe.as_ref()?.id;
    let recipes = &s.full().design.recipes;
    let (id, recipe) = recipes.get_key_value(id)?;
    Some((id.as_str(), recipe))
}

fn body(s: &Ink, layer: &mut Vec<El>) -> El {
    let nodes = s.selection.iter().filter_map(|id| s.shown().node(id));
    let all: Vec<_> = nodes.map(|node| used(s, node).map(|(id, _)| id)).collect();
    let first = all.first().copied().flatten();
    let mixed = all.iter().any(|id| *id != first);
    let shared = first.filter(|_| !mixed);
    let typing = s.ext.design.editing.as_ref().map(|editing| &editing.what);
    if typing == Some(&What::NewRecipe) {
        return editable(s, What::NewRecipe, "", t("Recipe name"));
    }
    let recipe = shared.and_then(|id| s.full().design.recipes.get(id));
    let name = recipe.map_or("", |recipe| recipe.name.as_str());
    if let Some(id) = shared {
        let naming = What::Recipe(id.to_owned());
        if typing == Some(&naming) {
            return editable(s, naming, name, t("Recipe name"));
        }
    }
    let shown = match (mixed, recipe) {
        (true, _) => t("Mixed"),
        (_, Some(_)) => name,
        _ => t("None"),
    };
    let choose = picker(s, layer, shown, shared, name);
    let out = col().gap(8.).child(choose);
    if let Some(ask) = &s.ext.design.recipe.ask
        && ask.selection == s.selection
        && ask.revision == s.revision()
    {
        return out.child(note(ask.message.clone())).child(word_pair(
            button("recipe-keep", t("Keep changes"), |s, _| {
                answer(s, RecipeChoice::Keep);
            }),
            button("recipe-use", t("Use recipe"), |s, _| {
                answer(s, RecipeChoice::Replace);
            }),
        ));
    }
    match shared.zip(s.single()) {
        Some((id, single)) => out.children(standing(s, id, single)),
        None => out,
    }
}

/// How the one selected layer compares with its recipe, with what to do about it.
fn standing(s: &Ink, recipe: &str, id: &str) -> Vec<El> {
    let status = s.shown().node(id);
    let Some(status) = status.and_then(|node| s.full().recipe_status(node)) else {
        return vec![];
    };
    let state = status.state();
    let parts = part_names(status.having(state));
    let (recipe, layers) = (recipe.to_owned(), Some(vec![id.to_owned()]));
    match state {
        RecipeState::Current => vec![],
        RecipeState::Changed => vec![
            row()
                .gap(4.)
                .items_center()
                .child(
                    note(tf("Changed on this layer: {0}", &[&parts]))
                        .grow(1.)
                        .min_w(0.),
                )
                .child(mini(
                    "recipe-reset".into(),
                    &icons::UNDO,
                    "Go back to the recipe",
                    move |s, _| put(s, &recipe, layers.clone(), Some(RecipeChoice::Replace)),
                )),
        ],
        RecipeState::Outdated => vec![
            note(tf("The recipe changed: {0}", &[&parts])),
            // Parts that only this layer changed are not part of the update.
            button("recipe-update", t("Update this layer"), move |s, _| {
                put(s, &recipe, layers.clone(), Some(RecipeChoice::Keep));
            })
            .w_full(),
        ],
        RecipeState::Conflict => {
            let (kept, own) = (recipe.clone(), layers.clone());
            let message = tf("The recipe and this layer both changed: {0}", &[&parts]);
            vec![
                note(message),
                word_pair(
                    button("recipe-keep", t("Keep changes"), move |s, _| {
                        put(s, &kept, own.clone(), Some(RecipeChoice::Keep));
                    }),
                    button("recipe-use", t("Use recipe"), move |s, _| {
                        put(s, &recipe, layers.clone(), Some(RecipeChoice::Replace));
                    }),
                ),
            ]
        }
    }
}

fn picker(s: &Ink, layer: &mut Vec<El>, shown: &str, shared: Option<&str>, name: &str) -> El {
    let trigger = value("", shown);
    menu(
        s,
        layer,
        "recipe".into(),
        t("Recipe"),
        trigger,
        |mut menu| {
            let mut recipes: Vec<_> = s.full().design.recipes.iter().collect();
            recipes.sort_by_cached_key(|(_, recipe)| recipe.name.to_lowercase());
            let any = !recipes.is_empty();
            for (id, recipe) in recipes {
                let chosen = id.clone();
                let press = move |s: &mut Ink, _: &mut rune::Tx| {
                    let ids = s.selection.clone();
                    put(s, &chosen, Some(ids), None);
                };
                let parts = part_names(recipe.parts.iter().map(|part: &RecipePart| part.key()));
                menu = menu.item(
                    item(recipe.name.clone(), press)
                        .description(parts)
                        .checked(shared == Some(id.as_str())),
                );
            }
            if any {
                menu = menu.separator();
            }
            let single = s.single().map(str::to_owned);
            if single.is_some() {
                menu = menu.item(item(t("Save as recipe…"), |s, tx| {
                    start(s, What::NewRecipe, String::new(), tx);
                }));
            }
            let Some(id) = shared.map(str::to_owned) else {
                return menu;
            };
            if let Some(from) = single {
                let id = id.clone();
                menu = menu.item(item(t("Update recipe from this layer"), move |s, _| {
                    update(s, &id, &from);
                }));
            }
            let (all, renamed, gone, before) = (id.clone(), id.clone(), id, name.to_owned());
            menu.item(item(t("Update every layer that uses it"), move |s, _| {
                put(s, &all, None, None);
            }))
            .item(item(t("Rename recipe…"), move |s, tx| {
                start(s, What::Recipe(renamed.clone()), before.clone(), tx);
            }))
            .item(item(t("Stop using, and keep the look"), |s, _| {
                let ids = s.selection.clone();
                run(s, "Stop using recipe", |doc| doc.detach_recipe(&ids));
            }))
            .separator()
            .item(
                item(t("Delete recipe"), move |s, _| {
                    run(s, "Delete recipe", |doc| doc.delete_recipe(&gone));
                })
                .danger(true),
            )
        },
    )
}

/// Gives a recipe the look of a layer, and says how many others can follow.
fn update(s: &mut Ink, id: &str, from: &str) {
    if !run(s, "Update recipe", |doc| doc.update_recipe(id, from, None)) {
        return;
    }
    let others = s.full().recipe_uses(id).unwrap_or_default();
    let others = others.iter().filter(|layer| *layer != from).count();
    if others > 0 {
        s.say(
            t("Recipe updated"),
            tn(
                others,
                "{0} other layer still has the earlier look.",
                "{0} other layers still have the earlier look.",
            ),
        );
    }
}

fn answer(s: &mut Ink, choice: RecipeChoice) {
    if let Some(ask) = s.ext.design.recipe.ask.take() {
        put(s, &ask.recipe, ask.layers, Some(choice));
    }
}

/// Puts a recipe on layers, or refreshes all that use it. Asks first when something of their own
/// would be lost.
fn put(s: &mut Ink, recipe: &str, layers: Option<Vec<String>>, choice: Option<RecipeChoice>) {
    s.ext.design.recipe.ask = None;
    if !s.finish_drafts() {
        return;
    }
    if choice.is_none() {
        let clashes = s.full().recipe_clashes(layers.as_deref(), recipe);
        match clashes {
            Ok(clashes) if clashes.is_empty() => {}
            Ok(clashes) => {
                let keys = clashes.iter().flat_map(|clash| &clash.parts);
                let keys: std::collections::BTreeSet<_> = keys.map(String::as_str).collect();
                let parts = part_names(keys);
                let message = match clashes.as_slice() {
                    [one] => tf(
                        "{0} already has something else here: {1}",
                        &[&one.name, &parts],
                    ),
                    many => tf(
                        "{0} layers already have something else here: {1}",
                        &[&many.len().to_string(), &parts],
                    ),
                };
                s.ext.design.recipe.ask = Some(Ask {
                    recipe: recipe.into(),
                    layers,
                    selection: s.selection.clone(),
                    revision: s.revision(),
                    message,
                });
                return;
            }
            Err(error) => return s.fail(t("The recipe couldn’t be used"), error),
        }
    }
    let mut same = false;
    let label = match &layers {
        Some(_) => "Use recipe",
        None => "Update layers from recipe",
    };
    run(s, label, |doc| {
        let commands = match &layers {
            Some(layers) => doc.apply_recipe(layers, recipe, choice),
            None => doc.refresh_recipe(recipe, choice),
        }?;
        same = commands.is_empty();
        Ok(commands)
    });
    if same {
        s.say(t("Already up to date with the recipe"), "");
    }
}

/// Commands for a name typed for a recipe.
pub fn typed(s: &Ink, what: &What, typed: &str) -> Result<Vec<Command>, String> {
    let doc = s.full();
    match what {
        What::NewRecipe => {
            let layer = s.single().ok_or("Select a layer first")?;
            doc.save_recipe(layer, typed, None)
                .map(|(_, commands)| commands)
        }
        What::Recipe(id) => doc.rename_recipe(id, typed),
        _ => Ok(vec![]),
    }
}
