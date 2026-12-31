use crate::settings::tf;
use ink_engine::{ChangePreview, ChangeSet, LayerKind};
use ink_model::{Point, Rect};
use ink_review::lint::{self, Report, Status};
use ink_scene::{Item, Scene};
use std::sync::Arc;

pub(super) struct Warning {
    pub message: String,
    pub shortcut: Option<Shortcut>,
}

pub(super) struct Shortcut {
    pub id: String,
    pub label: String,
}

fn glyphs(item: &Item) -> Option<Rect> {
    if !item.visible
        || item.node.opacity <= 0.
        || !item.node.has_fill()
        || item.angle().abs() > 0.001
    {
        return None;
    }
    let bounds = item.text.as_ref()?.outline.as_ref()?.bounds();
    let a = item.to_world(Point {
        x: bounds.left(),
        y: bounds.top(),
    });
    let b = item.to_world(Point {
        x: bounds.right(),
        y: bounds.bottom(),
    });
    Some(Rect {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
        width: (a.x - b.x).abs(),
        height: (a.y - b.y).abs(),
    })
}

pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    (a.x + a.width).min(b.x + b.width) - a.x.max(b.x) > 3.
        && (a.y + a.height).min(b.y + b.height) - a.y.max(b.y) > 2.
}

fn collision(scene: &Scene, id: &str, other: &str) -> bool {
    let Some(a) = scene.get(id).and_then(glyphs) else {
        return false;
    };
    scene
        .get(other)
        .and_then(glyphs)
        .is_some_and(|b| overlaps(a, b))
}

fn clash<'a>(before: &Scene, after: &'a Scene, ids: &[String]) -> Option<(&'a Item, &'a Item)> {
    let words: Vec<_> = after
        .items
        .iter()
        .filter_map(|item| Some((item, glyphs(item)?)))
        .collect();
    for id in ids {
        let Some(item) = after.get(id) else { continue };
        let Some(area) = glyphs(item) else { continue };
        for &(other, rect) in &words {
            if other.node.id != *id
                && item.parent == other.parent
                && overlaps(area, rect)
                && !collision(before, id, &other.node.id)
            {
                return Some((item, other));
            }
        }
    }
    None
}

pub(super) fn check(
    preview: &ChangePreview,
    set: &ChangeSet,
    report: &Report,
    [before, after]: [&Scene; 2],
    page: &str,
    mut try_selection: impl FnMut(&[String]) -> Option<ChangePreview>,
) -> Option<Warning> {
    let ids = preview.selected();
    let selected = |id: &str| ids.binary_search_by(|i| i.as_str().cmp(id)).is_ok();
    // Test the precise one-layer change on a scratch copy. Never suggest a
    // shortcut that also changes a dependency, or one checked against a newer file.
    let mut alternate = |id: &str| {
        let mut next = ids.to_vec();
        match next.binary_search_by(|i| i.as_str().cmp(id)) {
            Ok(at) => {
                next.remove(at);
            }
            Err(at) => next.insert(at, id.to_owned()),
        }
        if next.is_empty() {
            return None;
        }
        let other = try_selection(&next)?;
        (other.selected() == next && Arc::ptr_eq(preview.before(), other.before())).then_some(other)
    };
    if let Some(issue) = report.findings.iter().find(|f| {
        f.rule == "contrast.low"
            && matches!(f.status, Status::New | Status::Worsened)
            && after.get(&f.id).is_some()
    }) {
        let subject = after.get(&issue.id)?;
        let mut candidates = set.layers().filter(|l| {
            !selected(&l.id)
                && l.conflicts.is_empty()
                && l.properties
                    .iter()
                    .any(|p| matches!(p.field.as_str(), "fill" | "fills" | "opacity"))
                && after
                    .get(&l.id)
                    .is_some_and(|i| overlaps(i.bounds, subject.bounds))
        });
        let background = candidates.next();
        let keep = set
            .layers()
            .find(|l| l.id == issue.id && selected(&l.id) && l.kind == LayerKind::Changed);
        let shortcut = background.into_iter().chain(keep).find_map(|layer| {
            let other = alternate(&layer.id)?;
            let doc = other.after();
            if !doc.nodes.contains_key(&issue.id) {
                return None;
            }
            let check = lint::check(doc, std::slice::from_ref(&issue.id), &[]);
            if !check
                .coverage
                .iter()
                .any(|c| c.check == "contrast.low" && c.skipped.is_none())
                || check
                    .findings
                    .iter()
                    .any(|f| f.rule == "contrast.low" && f.id == issue.id)
            {
                return None;
            }
            let label = if selected(&layer.id) {
                tf("Keep my {0}", &[&layer.name])
            } else {
                tf("Take {0} too", &[&layer.name])
            };
            Some(Shortcut {
                id: layer.id.clone(),
                label,
            })
        });
        return Some(Warning {
            message: tf(
                "{0} has low contrast against the background.",
                &[&subject.node.name],
            ),
            shortcut,
        });
    }
    let (a, b) = clash(before, after, ids)?;
    let shortcut = [a, b].into_iter().find_map(|item| {
        let id = &item.node.id;
        if !selected(id) || !preview.before().nodes.contains_key(id) {
            return None;
        }
        let other = alternate(id)?;
        let view = other.after().page_view(page).ok()?;
        let scene = ink_scene::resolve(&view);
        (!collision(&scene, &a.node.id, &b.node.id)).then(|| Shortcut {
            id: id.clone(),
            label: tf("Keep my {0}", &[&item.node.name]),
        })
    });
    Some(Warning {
        message: tf("“{0}” overlaps “{1}”.", &[&a.node.name, &b.node.name]),
        shortcut,
    })
}
