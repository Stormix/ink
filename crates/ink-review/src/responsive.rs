//! Compare a frame on private, theme-resolved copies of one document revision.

pub mod vision;

use ink_model::{Document, Kind, Rect, Sizing, Theme};
use ink_scene::Scene;
use serde::Serialize;

use crate::{
    capture::{MAX_CAPTURES, MAX_PIXELS, MAX_SIDE},
    lint,
};

/// Also bound the number of skipped cells a caller can request.
pub const MAX_COMBINATIONS: usize = 64;

pub struct Cell<T> {
    pub width: f32,
    pub theme: Theme,
    pub result: Result<Rendered<T>, String>,
}

pub struct Rendered<T> {
    pub image: T,
    pub bounds: Rect,
    pub scale: f32,
    pub frame_theme: Theme,
    pub overrides: Vec<Override>,
    pub report: lint::Report,
}

#[derive(Serialize)]
pub struct Override {
    pub id: String,
    pub name: String,
    pub theme: Theme,
}

pub fn label(width: f32, theme: &Theme) -> String {
    std::iter::once(format!("{width} px"))
        .chain(theme.iter().map(|(axis, value)| format!("{axis} {value}")))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The surrounding layout determines a filling frame's height before isolation.
/// Keep the bindings for lint and avoid resolving them a second time on resize.
pub fn isolate(expanded: &Document, frame: &str, height: f32) -> Result<Document, String> {
    let mut copy = expanded.clone_without_nodes();
    copy.roots = vec![frame.to_owned()];
    let mut stack = vec![frame];
    while let Some(id) = stack.pop() {
        let node = expanded
            .nodes
            .get(id)
            .ok_or_else(|| format!("Missing layer {id}"))?;
        stack.extend(node.children.iter().map(String::as_str));
        copy.nodes.insert(id.to_owned(), node.clone());
    }
    let root = copy.nodes.get_mut(frame).unwrap();
    if root.kind != Kind::Frame {
        return Err("Select a frame first".into());
    }
    root.design.theme = expanded.theme_at(frame);
    (root.x, root.y, root.rotation) = (0., 0., 0.);
    (root.flip_x, root.flip_y) = (false, false);
    root.visible = true;
    root.width_mode = Sizing::Fixed;
    root.flow.min_width = None;
    root.flow.max_width = None;
    if root.height_mode == Sizing::Fill {
        root.height_mode = Sizing::Fixed;
        root.height = height;
    }
    Ok(copy)
}

fn prepare(source: &Document, frame: &str, theme: &Theme) -> Result<Document, String> {
    for (axis, value) in theme {
        if !source
            .design
            .themes
            .get(axis)
            .is_some_and(|values| values.contains(value))
        {
            return Err(format!("Unknown theme choice {axis} = {value}"));
        }
    }
    let expanded = source.expanded()?;
    let node = expanded
        .nodes
        .get(frame)
        .ok_or_else(|| format!("Missing frame {frame}"))?;
    let height = if node.height_mode == Sizing::Fill {
        ink_scene::resolve_isolated(&expanded, source)
            .get(frame)
            .ok_or("Couldn’t measure the frame")?
            .local
            .height
    } else {
        node.height
    };
    isolate(&expanded, frame, height)
}

#[derive(Default)]
struct Budget {
    images: usize,
    pixels: u64,
}

impl Budget {
    fn charge(&mut self, area: Rect, scale: f32) -> Result<(), String> {
        let (w, h) = ink_scene::png_size(area, scale)?;
        let pixels = u64::from(w) * u64::from(h);
        if w.max(h) > MAX_SIDE || self.pixels + pixels > MAX_PIXELS {
            return Err("Pixel limit reached. Choose fewer sizes or a smaller scale.".into());
        }
        self.images += 1;
        self.pixels += pixels;
        Ok(())
    }
}

/// Theme-major order. The caller chooses its image format, never the scene or crop.
pub fn compare<T>(
    document: &Document,
    frame: &str,
    widths: &[f32],
    themes: &[Theme],
    scale: impl Fn(Rect) -> f32,
    render: impl Fn(&Document, &Scene, Rect, f32) -> Result<T, String>,
) -> Result<Vec<Cell<T>>, String> {
    if widths.is_empty() || themes.is_empty() {
        return Err("Choose at least one width and a value for each theme axis.".into());
    }
    let count = widths.len().saturating_mul(themes.len());
    if count > MAX_COMBINATIONS {
        return Err(format!(
            "Choose at most {MAX_COMBINATIONS} combinations of widths and themes."
        ));
    }
    if widths.iter().any(|w| !w.is_finite() || *w <= 0.) {
        return Err("Widths must be positive numbers.".into());
    }
    let mut cells = Vec::with_capacity(count);
    let roots = [frame.to_owned()];
    let mut source = document.clone();
    let mut budget = Budget::default();
    for choices in themes {
        let mut theme = document.design.base_theme();
        theme.extend(choices.clone());
        source.design.theme.clone_from(&theme);
        let mut prepared = None;
        for &width in widths {
            let result = (|| {
                if budget.images >= MAX_CAPTURES {
                    return Err("Image limit reached. Choose fewer widths or themes.".into());
                }
                let copy = prepared
                    .get_or_insert_with(|| prepare(&source, frame, &theme))
                    .as_mut()
                    .map_err(|error| error.clone())?;
                copy.nodes.get_mut(frame).unwrap().width = width;
                let scene = ink_scene::resolve_isolated(copy, &source);
                let bounds = scene.get(frame).ok_or("Couldn’t lay out the frame")?.bounds;
                let scale = scale(bounds);
                budget.charge(bounds, scale)?;
                let image = render(copy, &scene, bounds, scale)?;
                let frame_theme = copy.nodes[frame].design.theme.clone();
                let overrides = scene
                    .items
                    .iter()
                    .filter_map(|item| {
                        let node = &item.node;
                        let own = &node.design.theme;
                        if own.is_empty() || (node.id == frame && own == &theme) {
                            return None;
                        }
                        Some(Override {
                            id: node.id.clone(),
                            name: node.name.clone(),
                            theme: own.clone(),
                        })
                    })
                    .collect();
                let report = lint::scene(&source, &scene, &roots);
                Ok(Rendered {
                    image,
                    bounds,
                    scale,
                    frame_theme,
                    overrides,
                    report,
                })
            })();
            cells.push(Cell {
                width,
                theme: theme.clone(),
                result,
            });
        }
    }
    Ok(cells)
}
