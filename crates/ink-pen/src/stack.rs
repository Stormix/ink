//! Reads and writes a layer's paints, strokes and effects as whole lists, bottom first.
//!
//! Ink keeps the first entry of each list in the layer's own property when that can hold it.

use crate::report::Report;
use ink_model::{
    Blend, Effect, EffectKind, MAX_EFFECTS, MAX_PAINTS, Mix, Node, Paint, Shadow, ShadowEffect,
    Source, Stroke,
};

pub fn solid(color: impl Into<String>) -> Paint {
    Paint::new(
        Source::Solid {
            color: color.into(),
        },
        Mix::default(),
    )
}

fn limit<T>(list: &mut Vec<T>, most: usize, layer: &str, report: &mut Report) {
    if list.len() > most {
        list.truncate(most);
        report.add(format!("Only {most} entries of a paint stack fit"), layer);
    }
}

pub fn set_fills(node: &mut Node, mut paints: Vec<Paint>, report: &mut Report) {
    limit(&mut paints, MAX_PAINTS, &node.name, report);
    node.fill = paints.first().and_then(|paint| paint.source.plain());
    node.appearance.fill = Mix::default();
    if node.fill.is_some() {
        node.appearance.fill = paints.remove(0).mix();
    }
    node.appearance.fills = paints;
}

/// Every fill, hidden ones included. `width` and `height` are the size after layout.
pub fn fills(node: &Node, width: f32, height: f32) -> Vec<Paint> {
    let base = node
        .fill
        .as_ref()
        .map(|fill| Paint::new(Source::of(fill, width, height), node.appearance.fill));
    base.into_iter()
        .chain(node.appearance.fills.iter().cloned())
        .collect()
}

pub fn set_strokes(node: &mut Node, width: f32, mut paints: Vec<Paint>, report: &mut Report) {
    limit(&mut paints, MAX_PAINTS, &node.name, report);
    let style = &mut node.appearance.stroke;
    style.paints.clear();
    style.base = Mix::default();
    node.stroke = None;
    if paints.is_empty() || width <= 0. {
        return;
    }
    let color = match &paints[0].source {
        Source::Solid { color } => Some(color.clone()),
        _ => None,
    };
    if let Some(color) = color {
        style.base = paints.remove(0).mix();
        node.stroke = Some(Stroke { color, width });
    } else {
        style.base.visible = false;
        let color = paints[0]
            .source
            .stops()
            .and_then(|stops| stops.first())
            .map_or("#000000".into(), |stop| stop.color.clone());
        node.stroke = Some(Stroke { color, width });
    }
    style.paints = paints;
}

/// Every stroke paint. The bottom color is left out when it only stands in for other paints.
pub fn strokes(node: &Node) -> Vec<Paint> {
    let Some(stroke) = &node.stroke else {
        return vec![];
    };
    let style = &node.appearance.stroke;
    let mut out = style.paints.clone();
    if style.base.visible || out.is_empty() {
        let source = Source::Solid {
            color: stroke.color.clone(),
        };
        out.insert(0, Paint::new(source, style.base));
    }
    out
}

pub fn set_effects(node: &mut Node, mut effects: Vec<Effect>, report: &mut Report) {
    limit(&mut effects, MAX_EFFECTS, &node.name, report);
    node.shadow = None;
    node.appearance.shadow = Mix::default();
    if let Some(Effect {
        visible,
        kind: EffectKind::DropShadow(shadow),
    }) = effects.first().cloned()
    {
        effects.remove(0);
        node.appearance.shadow = Mix {
            visible,
            opacity: shadow.opacity,
            blend: shadow.blend,
        };
        node.shadow = Some(Shadow {
            x: shadow.x,
            y: shadow.y,
            blur: shadow.blur,
            spread: shadow.spread,
            color: shadow.color,
        });
    }
    node.appearance.effects = effects;
}

pub fn effects(node: &Node) -> Vec<Effect> {
    let mix = node.appearance.shadow;
    let base = node.shadow.as_ref().map(|shadow| Effect {
        visible: mix.visible,
        kind: EffectKind::DropShadow(ShadowEffect {
            x: shadow.x,
            y: shadow.y,
            blur: shadow.blur,
            spread: shadow.spread,
            color: shadow.color.clone(),
            opacity: mix.opacity,
            blend: mix.blend,
        }),
    });
    base.into_iter()
        .chain(node.appearance.effects.iter().cloned())
        .collect()
}

pub fn blend(keyword: &str) -> Option<Blend> {
    Blend::ALL.into_iter().find(|blend| blend.css() == keyword)
}
