use std::sync::Arc;

use ink_model::{Fill, ImageFit, Node};
use rune::{El, ImageCache, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Placement, Popover};

use super::{Action, Ink, Open, PICTURE, Tool, button, icon, icons, kit, t};
use crate::{canvas, edit, state::new_id, wet::Pours};

pub(super) fn menu(s: &Ink, tile: El, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(PICTURE.0));
    let trigger = tile
        .child(crate::widgets::dot(k.c.icon_faint, 3.).absolute(26., 25.))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            let link = s.link.clone();
            s.ext
                .canvas_tools
                .pictures
                .get_or_insert_with(|| ImageCache::new(Arc::new(move || link.wake())));
            s.open = Some(Open::Select(PICTURE.0));
            if tx.by_keys() {
                tx.focus("pictures/from-disk", true);
            }
        });
    let mut popup = Popover::new("tools/related/place-image")
        .trigger(trigger)
        .label(t("Place image…"))
        .open(open)
        .focus_return_key(PICTURE.0)
        .placement(Placement::Right)
        .gutter(8.)
        .width(270.)
        .padding(0.)
        .surface_fill(k.c.layer_01)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        popup = popup.child(choices(s));
    }
    popup.pour_right(k, layer).wheel_passes_below()
}

fn choices(s: &Ink) -> El {
    let k = &*kit();
    let mut body = col().w_full().px(8.).py(8.).gap(2.).directional_focus();
    if let Some(cache) = &s.ext.canvas_tools.pictures {
        let assets = &s.shown().document.assets;
        let mut line = row().gap(2.);
        for (index, (id, asset)) in assets
            .iter()
            .filter(|(_, a)| a.mime.starts_with("image/"))
            .take(8)
            .enumerate()
        {
            if index != 0 && index % 4 == 0 {
                body = body.child(line);
                line = row().gap(2.);
            }
            let image = cache.load_scaled(asset.data.clone(), 58., 2.);
            let source = s
                .shown()
                .document
                .nodes
                .values()
                .find(|node| node.images().any(|key| key == id));
            let name = source.map_or_else(|| id.clone(), |node| node.name.clone());
            let size = source.map_or([160., 160.], |node| [node.width, node.height]);
            let id = id.clone();
            let item = button()
                .size(62., 68.)
                .center()
                .key(format!("pictures/pick/{index}"))
                .label(name.clone())
                .help(name.clone())
                .child(
                    el().size(52., 58.)
                        .pixels_fit(image.pixels(), SurfaceFit::Fill),
                )
                .on_press(move |s: &mut Ink| place(s, &id, &name, size));
            line = line.child(k.interactive(item));
        }
        if !line.children.is_empty() {
            body = body.child(line).child(el().h(2.));
        }
    }
    let choose = Action::find(PICTURE.0).unwrap();
    body.child(
        k.interactive(
            button()
                .key("pictures/from-disk")
                .w_full()
                .h(32.)
                .items_center()
                .gap(8.)
                .px(8.)
                .label(t(choose.title))
                .child(icon(&icons::IMAGE, 16.).color(k.c.icon_base))
                .child(text(t(choose.title)).font(k.ty.ui))
                .on_press(move |s: &mut Ink, tx: &mut Tx| choose.perform(s, tx)),
        ),
    )
}

fn place(s: &mut Ink, id: &str, name: &str, [width, height]: [f32; 2]) {
    s.open = None;
    if !s.shown().document.assets.contains_key(id) {
        return;
    }
    let [l, t, r, b] = s.insets();
    let [w, h] = s.view.size;
    let at = s.view.to_world([(w + l - r) / 2., (h + t - b) / 2.]);
    let node = Node {
        id: new_id("image"),
        name: name.into(),
        x: (at.x - width / 2.).round(),
        y: (at.y - height / 2.).round(),
        width,
        height,
        fill: Some(Fill::Image {
            asset: id.into(),
            fit: ImageFit::Cover,
        }),
        ..Default::default()
    };
    if edit::create(s, node, vec![]).is_some() {
        canvas::set_tool(s, Tool::Select);
    }
}
