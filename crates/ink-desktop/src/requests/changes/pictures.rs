use super::Token;
use crate::geometry::union;
use anyhow::{Result, anyhow};
use ink_model::Rect;
use ink_scene::Scene;
use rune::{Image, ImageCache};
use std::{collections::BTreeMap, sync::Arc};

type Png = Arc<[u8]>;
pub(super) type Thumbnails = BTreeMap<String, [Option<Image>; 2]>;

pub(super) struct Pictures {
    pub area: Rect,
    pub before: Image,
    pub after: Image,
    pub marks: Vec<(String, Rect)>,
}

pub(super) struct Rendered {
    area: Rect,
    before: Png,
    after: Png,
    marks: Vec<(String, Rect)>,
    layers: BTreeMap<String, [Option<Png>; 2]>,
}

impl Rendered {
    pub fn load(self, cache: &ImageCache) -> (Pictures, Thumbnails) {
        let pictures = Pictures {
            area: self.area,
            before: cache.load(self.before),
            after: cache.load(self.after),
            marks: self.marks,
        };
        let images = self
            .layers
            .into_iter()
            .map(|(id, pair)| (id, pair.map(|png| png.map(|bytes| cache.load(bytes)))))
            .collect();
        (pictures, images)
    }
}

fn thumb(scene: &Scene, id: &str, area: Rect) -> Option<Png> {
    scene.get(id)?;
    let scale = (200. / area.width.max(area.height)).min(2.);
    ink_scene::png_of(scene, None, area, scale)
        .ok()
        .map(Into::into)
}

pub(super) fn render(token: &Token, page: &str, zoom: f32) -> Result<Rendered> {
    let preview = token.preview();
    let scene = |doc: &ink_model::Document| {
        doc.page_view(page)
            .map(|page| ink_scene::resolve(&page))
            .map_err(anyhow::Error::msg)
    };
    let a = scene(preview.before())?;
    let b = scene(preview.after())?;
    let ids = preview.selected();
    let bounds = |scene: &Scene, id: &str| scene.get(id).map(|item| item.reach);
    let context = |scene: &Scene, id: &str| {
        let item = scene.get(id)?;
        Some(
            item.parent
                .as_deref()
                .and_then(|id| bounds(scene, id))
                .unwrap_or(item.reach),
        )
    };
    let area = match token {
        Token::Draft(draft) => draft.area,
        Token::Undo(_) => union(
            ids.iter()
                .flat_map(|id| [context(&a, id), context(&b, id)])
                .flatten(),
        )
        .ok_or_else(|| anyhow!("Open the page with these layers and try again."))?,
    };
    let marks = ids
        .iter()
        .filter_map(|id| {
            let rect = bounds(&b, id).or_else(|| bounds(&a, id))?;
            Some((id.clone(), rect))
        })
        .collect();
    let mut layers = BTreeMap::new();
    if ids.len() <= 8 {
        for id in ids {
            let Some(crop) = union([bounds(&a, id), bounds(&b, id)].into_iter().flatten()) else {
                continue;
            };
            let mut pair = [thumb(&a, id, crop), thumb(&b, id, crop)];
            if matches!(token, Token::Undo(_)) {
                pair.reverse();
            }
            layers.insert(id.clone(), pair);
        }
    }
    let scale = zoom.clamp(2., 4.).min(4096. / area.width.max(area.height));
    let draw = |scene| {
        ink_scene::png_of(scene, None, area, scale)
            .map(Into::into)
            .map_err(anyhow::Error::msg)
    };
    let (before, after) = match token {
        Token::Draft(draft) if area.width.max(area.height) * scale <= 768. => {
            (draft.original.clone(), draft.proposed.clone())
        }
        _ => (draw(&a)?, draw(&b)?),
    };
    Ok(Rendered {
        area,
        before,
        after,
        marks,
        layers,
    })
}
