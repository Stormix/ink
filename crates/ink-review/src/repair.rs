//! A contrast proposal owns no live edit. Only the exact snapshot it measured can accept it.

use std::{
    sync::{Arc, Weak},
    time::Instant,
};

use ink_model::{Command, Document, Fill, Flow, Kind, MODEL_MIME, Node, Rect, Theme};
use ink_scene::{
    Item, Scene,
    film::{
        Cancel,
        checks::{self, CheckLimits, CheckOptions, ContrastSample, Level, Report},
    },
};

use crate::{
    capture::{MAX_CAPTURES, MAX_PIXELS, MAX_SIDE},
    layout, responsive,
};

const GAP: &str = "Ink couldn’t measure every text run. Check for hidden or missing text.";
const UNSAFE: &str = "A backing could move, cover a control or change the layout. Adjust the text or background instead.";
const STALE: &str = "The design changed. Run the check again.";

pub struct Request<'a> {
    pub target: &'a str,
    /// Extra sizes in addition to the actual page.
    pub widths: &'a [f32],
    pub themes: &'a [Theme],
    pub level: Level,
    /// Include a moment reported by a separate check, even between default samples.
    pub worst_ms: Option<f64>,
}

pub struct Proposal {
    source: Weak<Document>,
    verification: Verification,
    parent: String,
    index: usize,
    node: Node,
    pub target: String,
    pub view: String,
    pub ms: f64,
    pub before: f32,
    pub after: f32,
    pub needed: f32,
    pub views: usize,
    pub black: bool,
    pub percent: u8,
    /// The proposed design at the worst original moment.
    pub picture: Picture,
}

#[derive(Clone)]
pub struct Verification {
    frame: String,
    target: String,
    backing: String,
    level: Level,
    views: Vec<(Theme, Option<f32>, Vec<f64>)>,
}

impl Verification {
    pub fn target(&self) -> &str {
        &self.target
    }

    /// Repeat the preview's exact sample against the committed layers.
    pub fn check(&self, source: &Document, cancel: &Cancel) -> Result<(), String> {
        let scan = Scan {
            frame: &self.frame,
            target: &self.target,
            level: self.level,
            cancel,
            deadline: Instant::now() + CheckLimits::default().time,
        };
        let mut doc = source.page_view(source.page_of(&self.target).ok_or(STALE)?)?;
        for (theme, width, times) in &self.views {
            doc.design.theme.clone_from(theme);
            let scene = scan.resolve(&doc, *width)?;
            let report = scan.measure(&doc, &scene, times.clone())?;
            for &ms in times {
                let now = scene.at(ms);
                if now.get(&self.target).ok_or(GAP)?.corners()
                    != now.get(&self.backing).ok_or(GAP)?.corners()
                {
                    return Err(UNSAFE.into());
                }
            }
            if let Some(sample) = report
                .contrast
                .iter()
                .find(|s| s.id == self.target && s.reading.is_some_and(|r| r.ratio < r.needed))
            {
                let view = responsive::label(scene.get(&self.frame).ok_or(GAP)?.local.width, theme);
                return Err(format!(
                    "Contrast is still low at {view} · {:.2} s. Adjust the backing.",
                    sample.ms / 1000.
                ));
            }
        }
        Ok(())
    }
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Proposal {
    pub fn verification(&self) -> Verification {
        self.verification.clone()
    }

    pub fn command(&self, doc: &Arc<Document>) -> Result<Command, String> {
        if !self.source.ptr_eq(&Arc::downgrade(doc))
            || doc.nodes.contains_key(&self.node.id)
            || doc
                .nodes
                .get(&self.parent)
                .and_then(|n| n.children.get(self.index))
                != Some(&self.target)
        {
            return Err(STALE.into());
        }
        Ok(Command::Create {
            node: self.node.clone(),
            parent: Some(self.parent.clone()),
            index: Some(self.index),
        })
    }
}

struct View {
    theme: Theme,
    width: Option<f32>,
    scene: Scene,
    report: Report,
}

struct Scan<'a> {
    frame: &'a str,
    target: &'a str,
    level: Level,
    cancel: &'a Cancel,
    deadline: Instant,
}

impl Scan<'_> {
    fn measure(&self, doc: &Document, scene: &Scene, at_ms: Vec<f64>) -> Result<Report, String> {
        let time = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or("The contrast check timed out.")?;
        if self.cancel.is_cancelled() || !scene.videos().is_empty() {
            return Err(GAP.into());
        }
        if scene
            .items
            .iter()
            .filter(|item| item.visible)
            .flat_map(|item| item.node.images())
            // `raster` fails by itself when a 3D model can't be drawn.
            .any(|id| {
                doc.assets
                    .get(id)
                    .is_none_or(|a| a.mime != MODEL_MIME && !ink_scene::is_picture(a))
            })
        {
            return Err(
                "An image couldn’t be rendered. Check the image before adding a backing.".into(),
            );
        }
        let report = checks::check_motion(
            doc,
            scene,
            &[self.frame],
            &CheckOptions {
                contrast: true,
                flashing: false,
                reduced_motion: false,
                level: self.level,
                at_ms,
                ..Default::default()
            },
            &CheckLimits {
                time,
                ..Default::default()
            },
            self.cancel,
            &|_, _| {},
        )
        .map_err(|error| error.to_string())?;
        if !report.skipped.is_empty()
            || report.contrast_at.is_empty()
            || report
                .contrast
                .iter()
                .any(|sample| sample.reading.is_none())
            || report.contrast_at.iter().any(|ms| {
                !report
                    .contrast
                    .iter()
                    .any(|sample| sample.id == self.target && sample.ms == *ms)
            })
        {
            return Err(GAP.into());
        }
        Ok(report)
    }

    fn resolve(&self, doc: &Document, width: Option<f32>) -> Result<Scene, String> {
        if self.cancel.is_cancelled() {
            return Err(GAP.into());
        }
        let expanded = doc.expanded()?;
        let Some(width) = width else {
            return Ok(ink_scene::resolve_isolated(&expanded, doc));
        };
        let height = expanded.nodes.get(self.frame).ok_or(STALE)?.height;
        let mut copy = responsive::isolate(&expanded, self.frame, height)?;
        copy.nodes.get_mut(self.frame).ok_or(STALE)?.width = width;
        Ok(ink_scene::resolve_isolated(&copy, doc))
    }

    fn views(
        &self,
        doc: &mut Document,
        request: &Request,
        authored: f32,
    ) -> Result<Vec<View>, String> {
        let base = doc.design.base_theme();
        let mut views = vec![];
        let mut pixels = 0;
        let mut choices = vec![(base.clone(), None)];
        for theme in request.themes {
            let mut selected = base.clone();
            for (key, value) in theme {
                if !doc
                    .design
                    .themes
                    .get(key)
                    .is_some_and(|values| values.contains(value))
                {
                    return Err("Choose a theme from this design.".into());
                }
                selected.insert(key.clone(), value.clone());
            }
            if selected != base {
                choices.push((selected.clone(), None));
            }
            for &width in request.widths {
                if !width.is_finite() || width <= 0. {
                    return Err("Choose a positive width.".into());
                }
                if width != authored || selected != base {
                    choices.push((selected.clone(), Some(width)));
                }
            }
        }
        if choices.len() > MAX_CAPTURES {
            return Err("Choose fewer sizes or themes.".into());
        }
        for (theme, width) in choices {
            doc.design.theme.clone_from(&theme);
            let scene = self.resolve(doc, width)?;
            let frame = scene.get(self.frame).ok_or(GAP)?;
            if width.is_some_and(|width| (frame.local.width - width).abs() > 0.01) {
                return Err(GAP.into());
            }
            let (w, h) = ink_scene::png_size(frame.bounds, 1.)?;
            pixels += u64::from(w) * u64::from(h);
            if w.max(h) > MAX_SIDE || pixels > MAX_PIXELS {
                return Err("Choose fewer sizes or a smaller frame.".into());
            }
            let mut report = self.measure(doc, &scene, vec![])?;
            if let Some(ms) = request.worst_ms
                && !report.contrast_at.contains(&ms)
            {
                let mut moments = report.contrast_at;
                moments.push(ms);
                report = self.measure(doc, &scene, moments)?;
            }
            views.push(View {
                theme,
                width,
                scene,
                report,
            });
        }
        Ok(views)
    }
}

/// Test both polarities at each opacity. Blends and masks need not be monotonic.
pub fn preview(
    source: &Arc<Document>,
    request: &Request,
    cancel: &Cancel,
) -> Result<Proposal, String> {
    let target = request.target;
    if request.themes.is_empty()
        || request
            .themes
            .len()
            .saturating_mul(request.widths.len().max(1))
            > responsive::MAX_COMBINATIONS
    {
        return Err("Choose a smaller set of widths and themes.".into());
    }
    let mut doc = source.page_view(source.page_of(target).ok_or(STALE)?)?;
    let scene = ink_scene::resolve(&doc);
    let text = scene.get(target).ok_or(STALE)?;
    if text.locked
        || !text.visible
        || text.node.kind != Kind::Text
        || !doc.nodes.contains_key(target)
    {
        return Err("Choose editable text outside a component instance.".into());
    }
    let mut root = text;
    loop {
        if root.node.component
            || root.node.master.is_some()
            || root.node.script.is_some()
            || root.node.appearance.mask.is_some()
        {
            return Err(UNSAFE.into());
        }
        let Some(parent) = &root.parent else { break };
        root = scene.get(parent).ok_or(STALE)?;
    }
    if root.node.kind != Kind::Frame {
        return Err("Choose text inside a frame.".into());
    }
    let parent = text.parent.clone().ok_or(UNSAFE)?;
    let index = doc
        .nodes
        .get(&parent)
        .and_then(|node| node.children.iter().position(|id| id == target))
        .ok_or(STALE)?;
    let scan = Scan {
        frame: &root.node.id,
        target,
        level: request.level,
        cancel,
        deadline: Instant::now() + CheckLimits::default().time,
    };
    let views = scan.views(&mut doc, request, root.local.width)?;
    let (worst, sample) = views
        .iter()
        .flat_map(|view| {
            view.report
                .contrast
                .iter()
                .map(move |sample| (view, sample))
        })
        .filter(|(_, s)| s.id == target && s.reading.is_some_and(|reading| reading.is_low()))
        .min_by(|(_, a), (_, b)| severity(a).total_cmp(&severity(b)))
        .ok_or("This text already meets the contrast target.")?;
    let reading = sample.reading.ok_or(GAP)?;
    let area = text.local;
    let id = (1..)
        .map(|n| format!("contrast-backing-{n}"))
        .find(|id| !source.nodes.contains_key(id))
        .ok_or(STALE)?;
    doc.nodes
        .get_mut(&parent)
        .ok_or(STALE)?
        .children
        .insert(index, id.clone());
    for percent in (10..=90).step_by(10).chain([95u8]) {
        'candidate: for black in [true, false] {
            let node = Node {
                id: id.clone(),
                name: "Contrast backing".into(),
                page_id: root.node.page_id.clone(),
                x: area.x,
                y: area.y,
                width: area.width,
                height: area.height,
                rotation: text.node.rotation,
                fill: Some(Fill::Solid {
                    color: if black { "#000000" } else { "#FFFFFF" }.into(),
                }),
                opacity: f32::from(percent) / 100.,
                flow: Flow {
                    absolute: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            doc.nodes.insert(id.clone(), node.clone());
            doc.design.theme.clone_from(&worst.theme);
            let proposed = scan.resolve(&doc, worst.width)?;
            let spot = scan.measure(&doc, &proposed, vec![sample.ms])?;
            if spot
                .contrast
                .iter()
                .any(|s| s.id == target && s.reading.is_none_or(|r| r.ratio < r.needed))
            {
                continue;
            }
            let after = spot
                .contrast
                .iter()
                .find(|s| s.id == target && s.run == sample.run)
                .and_then(|s| s.reading)
                .ok_or(GAP)?;
            for view in &views {
                doc.design.theme.clone_from(&view.theme);
                let trial = scan.resolve(&doc, view.width)?;
                let report = scan.measure(&doc, &trial, view.report.contrast_at.clone())?;
                if !passes(target, &view.report, &report) {
                    continue 'candidate;
                }
                for &ms in &report.contrast_at {
                    if !safe(&view.scene.at(ms), &trial.at(ms), scan.frame, target, &id) {
                        return Err(UNSAFE.into());
                    }
                }
            }
            let now = proposed.at(sample.ms);
            let width = now.get(scan.frame).ok_or(GAP)?.local.width;
            let picture = picture(&doc, &now, now.get(target).ok_or(GAP)?.bounds)?;
            let verification = Verification {
                frame: scan.frame.into(),
                target: target.into(),
                backing: id.clone(),
                level: scan.level,
                views: views
                    .iter()
                    .map(|view| {
                        (
                            view.theme.clone(),
                            view.width,
                            view.report.contrast_at.clone(),
                        )
                    })
                    .collect(),
            };
            return Ok(Proposal {
                verification,
                source: Arc::downgrade(source),
                parent,
                index,
                node,
                target: target.into(),
                view: responsive::label(width, &worst.theme),
                ms: sample.ms,
                before: reading.ratio,
                after: after.ratio,
                needed: reading.needed,
                views: views.len(),
                black,
                percent,
                picture,
            });
        }
    }
    Err("No translucent backing passed every check. Try a different text color.".into())
}

fn severity(sample: &ContrastSample) -> f32 {
    sample.reading.map_or(f32::INFINITY, |r| r.ratio / r.needed)
}

fn passes(target: &str, before: &Report, after: &Report) -> bool {
    before.contrast_at == after.contrast_at
        && before.contrast.len() == after.contrast.len()
        && before.contrast.iter().zip(&after.contrast).all(|(a, b)| {
            let (Some(old), Some(new)) = (a.reading, b.reading) else {
                return false;
            };
            a.id == b.id
                && a.ms == b.ms
                && a.run == b.run
                && old.needed == new.needed
                && if a.id == target {
                    new.ratio >= new.needed
                } else {
                    new.ratio >= old.ratio.min(old.needed)
                }
        })
}

fn safe(before: &Scene, after: &Scene, frame: &str, target: &str, backing: &str) -> bool {
    let (Some(text), Some(layer)) = (after.get(target), after.get(backing)) else {
        return false;
    };
    if !layer.visible
        || layer.parent != text.parent
        || layer.corners() != text.corners()
        || layer.is_tilted()
        || text.is_tilted()
        || !after
            .items
            .windows(2)
            .any(|pair| pair[0].node.id == backing && pair[1].node.id == target)
        || !layout::added(before, after).is_empty()
        || after.mask_windows().contains_key(target)
    {
        return false;
    }
    let unchanged = before
        .items
        .iter()
        .zip(after.items.iter().filter(|item| item.node.id != backing))
        .all(|(a, b)| {
            a.node.id == b.node.id
                && a.local == b.local
                && a.corners() == b.corners()
                && lines(a).eq(lines(b))
        });
    let touches = |a: Rect| {
        let b = layer.bounds;
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    };
    let blocked = after.items.iter().any(|item| {
        let node = &item.node;
        item.visible
            && touches(item.bounds)
            && node.id != target
            && (!node.design.interactions.is_empty()
                || !node.design.prototype.is_empty()
                || node.typography.link.is_some())
    });
    // A neighbouring top-level layer might move into this view after the
    // motion check picked its render roots.
    let outside = after.items.iter().any(|item| {
        item.visible && item.parent.is_none() && item.node.id != frame && touches(item.reach)
    });
    unchanged && !blocked && !outside && before.items.len() + 1 == after.items.len()
}

fn lines(item: &Item) -> impl Iterator<Item = (&str, f32, f32)> {
    item.text.iter().flat_map(|text| {
        text.lines
            .iter()
            .map(|line| (line.text.as_str(), line.x, line.baseline))
    })
}

fn picture(doc: &Document, scene: &Scene, bounds: Rect) -> Result<Picture, String> {
    let margin = bounds.height * 0.4;
    let area = Rect {
        x: bounds.x - margin,
        y: bounds.y - margin,
        width: bounds.width + margin * 2.,
        height: bounds.height + margin * 2.,
    };
    let scale = (640. / area.width).min(320. / area.height);
    let rgba = ink_scene::raster(doc, scene, area, scale)?;
    let side = |length| (f64::from(length) * f64::from(scale)).round() as u32;
    Ok(Picture {
        width: side(area.width),
        height: side(area.height),
        rgba,
    })
}
