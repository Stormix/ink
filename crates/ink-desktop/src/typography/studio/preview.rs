use super::matching::Role;
use ink_engine::Engine;
use ink_model::{Batch, Command, Document, Kind, Node, Patch, Rect, StyleKind, families};
use ink_scene::{Scene, deck::Picture, resolve, thumbnail};
use serde_json::json;
use std::{collections::HashSet, ops::Range, sync::Arc};

#[derive(Clone)]
pub struct Target {
    pub id: String,
    pub role: Role,
    pub family: String,
    pub words: Option<Range<usize>>,
}

pub fn targets(scene: &Scene, roots: &[String], words: Option<Range<usize>>) -> Vec<Target> {
    let mut selected: HashSet<_> = roots.iter().map(String::as_str).collect();
    let mut texts = Vec::new();
    for item in &scene.items {
        let node = &item.node;
        if item
            .parent
            .as_deref()
            .is_some_and(|id| selected.contains(id))
        {
            selected.insert(node.id.as_str());
        }
        if selected.contains(node.id.as_str())
            && item.visible
            && !item.locked
            && node.kind == Kind::Text
            && !node.text.is_empty()
        {
            texts.push(node);
        }
    }
    let largest = texts.iter().map(|n| n.font_size).fold(0., f32::max);
    let mixed = texts.iter().any(|n| n.font_size < largest);
    texts
        .into_iter()
        .map(|node| {
            let heading = if mixed {
                node.font_size == largest
            } else {
                node.font_size >= 20.
            };
            let family = words
                .as_ref()
                .and_then(|range| {
                    let styles = node.styles_in(range);
                    let family = families(styles.first()?.family).next()?;
                    Some(family.to_owned())
                })
                .unwrap_or_else(|| node.family().unwrap_or_default().into());
            Target {
                id: node.id.clone(),
                role: if heading { Role::Heading } else { Role::Body },
                family,
                words: words.clone(),
            }
        })
        .collect()
}

#[derive(Default)]
pub struct Changes {
    pub commands: Vec<Command>,
    pub shared: usize,
    pub bound: usize,
}

pub fn changes(
    scene: &Scene,
    targets: &[Target],
    family: impl Fn(Role) -> Option<String>,
    set: impl Fn(&str, Patch) -> Vec<Command>,
) -> Changes {
    let mut changes = Changes::default();
    for target in targets {
        let Some(next) = family(target.role) else {
            continue;
        };
        let Some(item) = scene.get(&target.id) else {
            continue;
        };
        let node = &item.node;
        let design = &node.design;
        let property = if target.words.is_some() {
            "typography.spans"
        } else {
            "font_family"
        };
        if design.bindings.contains_key(property) {
            changes.bound += 1;
            continue;
        }
        if target.words.is_none()
            && design.styles.contains_key(&StyleKind::Text)
            && design.local.get(property) != Some(&true)
        {
            changes.shared += 1;
            continue;
        }
        if let Some(fields) = replace(node, target.words.as_ref(), &next) {
            changes.commands.extend(set(&target.id, fields));
        }
    }
    changes
}

fn replace(node: &Node, words: Option<&Range<usize>>, family: &str) -> Option<Patch> {
    let value = if let Some(part) = words {
        let spans = node.restyled(part, |span| {
            let list = span.font_family.as_deref().unwrap_or(&node.font_family);
            span.font_family = Some(super::matching::with_family(list, family));
        });
        if spans == node.typography.spans {
            return None;
        }
        json!({"typography":{"spans":spans}})
    } else {
        let list = super::matching::with_family(&node.font_family, family);
        if list == node.font_family {
            return None;
        }
        json!({"font_family":list})
    };
    value.as_object().cloned()
}

pub struct Preview {
    pub picture: Picture,
    pub light_backdrop: Option<bool>,
    pub missing: usize,
    pub rewrapped: usize,
    pub overflow: usize,
}

pub fn render(
    document: Arc<Document>,
    page: &str,
    before: &Scene,
    roots: &[String],
    targets: &[Target],
    batch: Batch,
) -> Result<Preview, String> {
    let mut engine = Engine::resume(document);
    if !batch.commands.is_empty() {
        engine
            .apply_on(page, batch)
            .map_err(|error| error.message)?;
    }
    let page = engine.document().page_view(page)?;
    let scene = resolve(&page);
    let mut missing = 0;
    let mut rewrapped = 0;
    for target in targets {
        let block = |scene: &Scene| scene.get(&target.id)?.text.clone();
        let (Some(old), Some(new)) = (block(before), block(&scene)) else {
            continue;
        };
        missing += new.missing + new.unpainted;
        if old
            .lines
            .iter()
            .map(|line| &line.range)
            .ne(new.lines.iter().map(|line| &line.range))
        {
            rewrapped += 1;
        }
    }
    let selected: HashSet<_> = roots.iter().map(String::as_str).collect();
    let overflow =
        ink_review::layout::check(&scene, |item| selected.contains(item.node.id.as_str()))
            .into_iter()
            .map(|issue| issue.id)
            .collect::<HashSet<_>>()
            .len();
    let picture = match roots {
        [id] => thumbnail(&scene, id, [320., 148.], 2.)?,
        _ => {
            let area = roots
                .iter()
                .filter_map(|id| scene.get(id).map(|item| item.reach))
                .reduce(|a, b| {
                    let x = a.x.min(b.x);
                    let y = a.y.min(b.y);
                    Rect {
                        x,
                        y,
                        width: (a.x + a.width).max(b.x + b.width) - x,
                        height: (a.y + a.height).max(b.y + b.height) - y,
                    }
                })
                .ok_or("Select a frame or text layer.")?;
            let scale = (320. / area.width).min(148. / area.height).min(1.) * 2.;
            let rgba = ink_scene::raster(&page, &scene, area, scale)?;
            let side = |n: f32| (f64::from(n) * f64::from(scale)).round() as u32;
            Picture {
                width: side(area.width),
                height: side(area.height),
                rgba: rgba.into(),
            }
        }
    };
    // Text on its own has no frame fill to separate it from the editor theme.
    let (mut ink, mut dark) = (0u32, 0u32);
    for pixel in picture.rgba.chunks_exact(4).filter(|p| p[3] >= 128) {
        ink += 1;
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(u32::from);
        dark += u32::from(3 * r + 6 * g + b < 1280);
    }
    let light_backdrop =
        (ink > 0 && ink * 2 < picture.width * picture.height).then_some(dark * 2 > ink);
    Ok(Preview {
        picture,
        light_backdrop,
        missing,
        rewrapped,
        overflow,
    })
}
