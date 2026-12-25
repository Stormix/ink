//! A folder import keeps one recolorable outline per SVG, independent of the source files.

use std::{collections::BTreeMap, fs, path::Path};

use super::{affine, curves};
use kurbo::{Affine, BezPath, Shape};

pub struct IconFolder {
    pub name: String,
    pub paths: BTreeMap<String, String>,
    pub skipped: Vec<String>,
}

pub fn icon_folder(folder: &Path) -> Result<IconFolder, String> {
    let name = folder
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.trim().is_empty() && n.len() <= 250)
        .ok_or("Choose a named folder with a shorter name")?;
    let mut result = IconFolder {
        name: name.into(),
        paths: BTreeMap::new(),
        skipped: Vec::new(),
    };
    let mut bytes = 0;
    for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        if result.paths.len() + result.skipped.len() >= 10000 {
            return Err("Choose a folder with at most 10,000 SVGs".into());
        }
        let filename = entry.file_name().to_string_lossy().into_owned();
        let read = || -> Result<_, String> {
            let stem = path
                .file_stem()
                .and_then(|n| n.to_str())
                .filter(|n| !n.trim().is_empty() && n.len() <= 256)
                .ok_or("Invalid icon name")?;
            if entry.metadata().map_err(|e| e.to_string())?.len() > 1024 * 1024 {
                return Err("Larger than 1 MB".into());
            }
            let text = fs::read_to_string(&path).map_err(|_| "Could not read UTF-8 SVG")?;
            Ok((stem.to_owned(), outline(&text)?))
        };
        match read() {
            Ok((name, data)) => {
                bytes += data.len();
                if bytes > 64 * 1024 * 1024 {
                    return Err("The converted folder exceeds 64 MB".into());
                }
                if result.paths.insert(name.clone(), data).is_some() {
                    return Err(format!("More than one SVG is named “{name}”"));
                }
            }
            Err(reason) => result.skipped.push(format!("{filename} — {reason}")),
        }
    }
    result.skipped.sort();
    if result.paths.is_empty() {
        return Err(result.skipped.first().map_or_else(
            || "No SVG files in this folder".into(),
            |first| format!("No usable icons. {first}"),
        ));
    }
    Ok(result)
}

fn outline(text: &str) -> Result<String, String> {
    let xml = roxmltree::Document::parse(text).map_err(|_| "Invalid SVG")?;
    if xml.descendants().any(|el| {
        matches!(
            el.tag_name().name(),
            "text" | "image" | "foreignObject" | "script" | "filter" | "mask"
        )
    }) {
        return Err("Contains text, images or effects".into());
    }
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(text, &usvg::Options::default(), &resolvers)
        .map_err(|_| "Invalid SVG")?;
    let size = tree.size();
    let (w, h) = (f64::from(size.width()), f64::from(size.height()));
    let scale = 24. / w.max(h);
    let to =
        Affine::translate(((24. - scale * w) / 2., (24. - scale * h) / 2.)) * Affine::scale(scale);
    let mut drawing = Drawing::default();
    drawing.group(tree.root(), to)?;
    if drawing.parts.is_empty() {
        return Err("No visible paths".into());
    }
    let path = ink_paths::union_paths(drawing.parts)?;
    let bounds = path.bounding_box();
    if bounds.area() <= 0. || !bounds.is_finite() {
        return Err("Empty outline".into());
    }
    // A stroke on the viewport edge can extend the drawing beyond its nominal square.
    let extent = bounds.union(kurbo::Rect::new(0., 0., 24., 24.));
    let fit = Affine::translate((12., 12.))
        * Affine::scale(24. / extent.width().max(extent.height()))
        * Affine::translate(-extent.center().to_vec2());
    Ok(ink_paths::to_svg(&ink_paths::from_bez(&(fit * path))))
}

#[derive(Default)]
struct Drawing {
    color: Option<usvg::Color>,
    parts: Vec<(BezPath, bool)>,
    segments: usize,
}

impl Drawing {
    fn group(&mut self, group: &usvg::Group, to: Affine) -> Result<(), String> {
        if group.opacity().get() != 1.
            || group.mask().is_some()
            || !group.filters().is_empty()
            || group.clip_path().is_some()
        {
            return Err("Uses transparency, masking or clipping".into());
        }
        for child in group.children() {
            match child {
                usvg::Node::Group(child) => self.group(child, to)?,
                usvg::Node::Path(path) if path.is_visible() => {
                    let map = to * affine(path.abs_transform());
                    if let Some(fill) = path.fill() {
                        self.paint(fill.paint(), fill.opacity().get())?;
                        self.add(
                            map * curves(path.data()),
                            fill.rule() == usvg::FillRule::EvenOdd,
                        )?;
                    }
                    if let Some(stroke) = path.stroke() {
                        self.paint(stroke.paint(), stroke.opacity().get())?;
                        let outline = path
                            .data()
                            .stroke(&stroke.to_tiny_skia(), 4.)
                            .ok_or("Invalid stroke")?;
                        self.add(map * curves(&outline), false)?;
                    }
                }
                usvg::Node::Path(_) => {}
                _ => return Err("Contains non-vector artwork".into()),
            }
        }
        Ok(())
    }

    fn paint(&mut self, paint: &usvg::Paint, opacity: f32) -> Result<(), String> {
        let usvg::Paint::Color(color) = paint else {
            return Err("Uses a gradient or pattern".into());
        };
        if opacity != 1. || self.color.is_some_and(|first| first != *color) {
            return Err("Use a single opaque color".into());
        }
        self.color = Some(*color);
        Ok(())
    }

    fn add(&mut self, path: BezPath, even_odd: bool) -> Result<(), String> {
        self.segments += path.elements().len();
        if self.segments > 10000 || self.parts.len() >= 256 || !path.is_finite() {
            return Err("Outline is too complex".into());
        }
        if path.bounding_box().area() > 0. {
            self.parts.push((path, even_odd))
        }
        Ok(())
    }
}
