//! Layers that cover the materials of a 3D model. The reference is **Artwork** in
//! `design/3D model.ink`.

use crate::wet::Pours;
use ink_model::ModelView;
use rune::{El, row, text};
use rune_kit::{Menu, MenuItem};

use super::{
    model::change_view,
    paints::note,
    patterns::{self, CLICK},
    stack::Spot,
};
use crate::{
    icons,
    settings::t,
    state::{Ink, Open},
    theme::{kit, menu_kit},
    widgets::{mini, select_trigger},
};

pub fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, view: &ModelView) -> Vec<El> {
    let Some(Ok(model)) = s.shown().scene.opened_model(&view.asset) else {
        return vec![];
    };
    let slots: Vec<_> = model.slots().collect();
    let covering = patterns::covering(s, spot);
    let is_covered = |id: &str| view.artwork.iter().any(|art| art.material == id);
    let mut covered: Vec<_> = view.artwork.iter().map(|art| &*art.material).collect();
    covered.extend(covering.filter(|id| !is_covered(id)));
    let free = slots.iter().filter(|slot| slot.is_mapped);
    let free: Vec<_> = free
        .filter(|slot| !covered.contains(&&*slot.id))
        .map(|slot| (slot.id.clone(), slot.name.clone()))
        .collect();

    let k = &*kit();
    let mut out = vec![text(t("Artwork")).font(k.ty.ui).color(k.c.text_muted)];
    for material in covered {
        let slot = slots.iter().find(|slot| slot.id == material);
        let art = view.artwork.iter().find(|art| art.material == material);
        let name = art.and_then(|art| patterns::name(s, &art.layer));
        let is_picking = covering == Some(material);
        let loops = |layer: &str| {
            let mut ids = s.selection.iter();
            ids.any(|id| s.shown().scene.shows_itself(id, layer))
        };
        let id = material.to_owned();
        let field = patterns::source(
            format!("artwork/{material}"),
            slot.map_or(material, |slot| &slot.name),
            is_picking,
            name.as_deref(),
            "Choose the layer for this material",
            move |s| patterns::choose(s, spot, Some(id.clone())),
        );
        let id = material.to_owned();
        let remove = mini(
            format!("artwork/{material}/remove"),
            &icons::MINUS,
            "Remove artwork",
            move |s, _| {
                patterns::stop(s);
                change_view(s, spot, |model| {
                    let before = model.artwork.len();
                    model.artwork.retain(|art| art.material != id);
                    model.artwork.len() < before
                });
            },
        );
        let line = row().gap(4.).items_center();
        out.push(line.child(field.grow(1.).min_w(0.)).child(remove));
        let message = if is_picking {
            Some(CLICK)
        } else if slot.is_none() {
            Some("The model no longer has this material.")
        } else if name.is_none() {
            Some("This layer was deleted. The material shows as it is in the file.")
        } else if art.is_some_and(|art| loops(&art.layer)) {
            Some("This layer contains the model. The material shows as it is in the file.")
        } else {
            None
        };
        out.extend(message.map(|message| note(t(message))));
    }
    if !free.is_empty() {
        let choose = move |s: &mut Ink, id: &str| patterns::choose(s, spot, Some(id.to_owned()));
        out.push(chooser(
            s,
            layer,
            "model-cover",
            "Cover a material",
            free,
            choose,
        ));
    } else if !slots.iter().any(|slot| slot.is_mapped) {
        out.push(note(t(
            "To put layers on this model, give it a UV map in Blender.",
        )));
    }
    out
}

/// A menu of names that starts something with the one that is chosen.
pub fn chooser(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &'static str,
    names: impl IntoIterator<Item = (String, String)>,
    choose: impl Fn(&mut Ink, &str) + Clone + 'static,
) -> El {
    let is_open = s.open == Some(Open::Select(key));
    let mut menu = Menu::new(key)
        .label(t(label))
        .open(is_open)
        .min_width(128.)
        .trigger(select_trigger("", t(label)).key(format!("{key}/value")))
        .on_toggle(move |s: &mut Ink| s.open = (!is_open).then_some(Open::Select(key)))
        .on_close(|s: &mut Ink| s.open = None);
    for (id, name) in names {
        let choose = choose.clone();
        menu = menu.item(MenuItem::new(name).on_select(move |s: &mut Ink| {
            s.open = None;
            choose(s, &id);
        }));
    }
    menu.pour(&menu_kit(), layer)
}
