//! The hover card and the visible thumbnails share a single background job.

use std::collections::HashMap;

use rune::{Color, El, Pixels, col, el, row, text};
use rune_kit::{HoverCard, Placement};

use super::{Entry, State};
use crate::{
    settings::t,
    state::Ink,
    theme::{ink, kit},
};

const LARGE: [f32; 2] = [232., 301.];
const TILE_BUDGET: u64 = 12 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Cache {
    revision: u64,
    display: f32,
    busy: bool,
    tiles: HashMap<String, Option<Image>>,
    large: Option<(String, Option<Image>)>,
}

struct Image {
    pixels: Pixels,
    size: [f32; 2],
    original: [f32; 2],
    light_backdrop: Option<bool>,
}

impl Image {
    fn draw(scene: &ink_scene::Scene, id: &str, room: [f32; 2], display: f32) -> Option<Self> {
        let local = scene.get(id)?.local;
        let picture = ink_scene::thumbnail(scene, id, room, display).ok()?;
        // Transparent text and icons can have the same color as the editor behind them.
        let mut ink = 0;
        let mut dark = 0;
        for pixel in picture.rgba.chunks_exact(4).filter(|p| p[3] >= 128) {
            ink += 1;
            let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(u32::from);
            if 3 * r + 6 * g + b < 1280 {
                dark += 1;
            }
        }
        let light_backdrop =
            (ink > 0 && ink * 2 < picture.width * picture.height).then_some(dark * 2 > ink);
        Some(Self {
            size: [
                picture.width as f32 / display,
                picture.height as f32 / display,
            ],
            original: [local.width, local.height],
            pixels: Pixels::from_shared(picture.width, picture.height, picture.rgba),
            light_backdrop,
        })
    }
}

fn visible(state: &State) -> impl Iterator<Item = &ink_model::ComponentHit> {
    state
        .rows
        .iter()
        .skip(state.seen.start)
        .take(state.seen.len())
        .filter_map(|entry| match entry {
            Entry::Master(hit, _) => Some(hit),
            Entry::Group(_) => None,
        })
}

impl Cache {
    fn large(&self, id: &str) -> Option<&Option<Image>> {
        self.large
            .as_ref()
            .filter(|(key, _)| key == id)
            .map(|(_, image)| image)
    }
}

pub(super) fn request(s: &mut Ink, display: f32) {
    let revision = s.full().revision;
    let state = &mut s.ext.design.components;
    if let Some(id) = &state.active
        && !visible(state).any(|hit| &hit.id == id)
    {
        state.dismiss();
    }
    let cache = &mut state.pictures;
    if cache.revision != revision || cache.display != display {
        cache.tiles.clear();
        cache.large = None;
        cache.revision = revision;
        cache.display = display;
    }
    if cache.busy {
        return;
    }
    let gallery = state.gallery();
    if !gallery && state.active.is_none() {
        return;
    }
    let hover = state
        .active
        .iter()
        .filter(|id| state.pictures.large(id).is_none())
        .map(|id| (id.clone(), true));
    let tiles = visible(state)
        .filter(|hit| gallery && !state.pictures.tiles.contains_key(&hit.id))
        .map(|hit| (hit.id.clone(), false));
    let jobs: Vec<_> = hover.chain(tiles).take(6).collect();
    if jobs.is_empty() {
        return;
    }
    let snapshot = s.owner.snapshot();
    if snapshot.document.revision != revision {
        return;
    }
    let tab = s.tab_id;
    state.pictures.busy = true;
    let scene = snapshot.scene;
    s.link.run(
        move || {
            jobs.into_iter()
                .map(|(id, large)| {
                    let room = if large { LARGE } else { [384., 50.] };
                    let image = Image::draw(&scene, &id, room, display);
                    (id, large, image)
                })
                .collect::<Vec<_>>()
        },
        move |s, results, _| {
            if s.tab_id != tab {
                return;
            }
            let current = s.full().revision;
            let state = &mut s.ext.design.components;
            state.pictures.busy = false;
            if revision != current || state.pictures.display != display {
                return;
            }
            for (id, large, image) in results {
                if large {
                    state.pictures.large = Some((id, image));
                } else {
                    state.pictures.tiles.insert(id, image);
                }
            }
            let bytes = state
                .pictures
                .tiles
                .values()
                .flatten()
                .map(|image| {
                    let (w, h) = image.pixels.size();
                    u64::from(w) * u64::from(h) * 4
                })
                .sum::<u64>();
            if bytes > TILE_BUDGET || state.pictures.tiles.len() > 64 {
                let keep: Vec<_> = visible(state).map(|hit| hit.id.clone()).collect();
                state.pictures.tiles.retain(|id, _| keep.contains(id));
            }
        },
    );
}

fn artwork(picture: Option<&Option<Image>>, width: f32, height: f32, back: Color) -> El {
    let k = &*kit();
    let mut surface = row()
        .w_full()
        .h(height)
        .center()
        .radius(k.radius.sm)
        .fill(back);
    let content = match picture {
        None => el(),
        Some(None) => text(t("Preview unavailable"))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate(),
        Some(Some(image)) => {
            if image.light_backdrop == Some(k.dark) {
                surface = surface.fill(k.c.text_base);
            }
            let [w, h] = image.size;
            let scale = (width / w).min(1.);
            el().size(w * scale, h * scale).pixels(&image.pixels)
        }
    };
    surface.child(content)
}

pub(super) fn tile(s: &Ink, id: &str) -> El {
    let picture = s.ext.design.components.pictures.tiles.get(id);
    if ink().wet.is_some() {
        artwork(picture, s.layers_width() - 32., 64., ink().canvas)
    } else {
        artwork(picture, s.layers_width() - 50., 66., ink().field)
    }
}

pub(super) fn drag(s: &Ink, id: &str, name: &str) -> El {
    let cache = &s.ext.design.components.pictures;
    let image = cache.large(id).or_else(|| cache.tiles.get(id));
    let Some(Some(image)) = image else {
        return text(name)
            .font(kit().ty.ui)
            .color(kit().c.text_base)
            .padding(8.)
            .fill(ink().field);
    };
    let [width, height] = image.original;
    let scale = s
        .view
        .camera
        .zoom
        .min(s.view.size[0] / width.max(1.))
        .min(s.view.size[1] / height.max(1.));
    el().size((width * scale).max(1.), (height * scale).max(1.))
        .pixels(&image.pixels)
        .opacity(0.9)
}

pub(super) fn overlay(s: &Ink, layer: &mut Vec<El>) {
    let state = &s.ext.design.components;
    let Some(id) = &state.active else { return };
    let Some(hit) = visible(state).find(|hit| &hit.id == id) else {
        return;
    };
    let k = &*kit();
    let picture = state.pictures.large(id);
    let mut details = row().gap(8.).items_center().child(
        text(
            hit.library
                .clone()
                .unwrap_or_else(|| t("This design").into()),
        )
        .font(k.ty.small)
        .color(k.c.text_muted)
        .truncate()
        .grow(1.)
        .min_w(0.),
    );
    if let Some(Some(image)) = picture {
        let [w, h] = image.original;
        details = details.child(
            text(format!("{w:.0} × {h:.0}"))
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }
    let height = picture.and_then(Option::as_ref).map_or(96., |image| {
        image.original[1].max(image.size[1]).clamp(80., LARGE[1]) + 16.
    });
    HoverCard::new("component-preview")
        .anchor_key(format!("component/{id}"))
        .open(true)
        .placement(Placement::Right)
        .gutter(16.)
        .width(272.)
        .on_hover(|s: &mut Ink, over| {
            let state = &mut s.ext.design.components;
            state.over_card = over;
            if !over {
                state.dismiss();
            }
        })
        .on_escape(|s: &mut Ink, _| s.ext.design.components.dismiss())
        .child(
            col()
                .padding(8.)
                .child(artwork(picture, LARGE[0], height, k.c.layer_02))
                .child(
                    text(hit.name.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap()
                        .mt(8.),
                )
                .child(details.mt(2.)),
        )
        .build_overlay(k, layer);
}
