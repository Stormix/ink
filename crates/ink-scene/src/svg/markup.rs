//! Elements, attributes and numbers.

use crate::{Item, geometry, style, style::Shape};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{Blend, Rect, Stop};
use std::fmt::Write;
use tiny_skia::{FillRule, Path, PathSegment, Pixmap, Transform};

/// The area whole pixels cover, which can reach slightly past the one asked for.
pub fn covered(area: Rect, pixels: &Pixmap, scale: f32) -> Rect {
    Rect {
        width: pixels.width() as f32 / scale,
        height: pixels.height() as f32 / scale,
        ..area
    }
}

pub fn picture(pixels: &Pixmap, area: Rect, place: Transform, attributes: &str) -> Option<String> {
    let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(n);
    Some(format!(
        "<image x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" \
         preserveAspectRatio=\"none\"{}{attributes} xlink:href=\"{}\"/>",
        transform(place),
        png_source(pixels)?,
    ))
}

pub fn png_source(pixels: &Pixmap) -> Option<String> {
    let data = STANDARD.encode(pixels.encode_png().ok()?);
    Some(format!("data:image/png;base64,{data}"))
}

/// `traced` writes every shape as a path that starts where the painter starts it.
pub fn element(item: &Item, shape: Shape, attributes: &str, traced: bool) -> String {
    match shape {
        Shape::Box(rect, radii) if !traced => {
            if let Some(radius) = geometry::corner(rect, radii).uniform() {
                return rect_element(rect, radius, attributes);
            }
        }
        Shape::Ellipse(rect) if !traced => {
            let (rx, ry) = (rect.width / 2., rect.height / 2.);
            let [cx, cy, rx, ry] = [rect.x + rx, rect.y + ry, rx, ry].map(n);
            return format!(
                "<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" ry=\"{ry}\"{attributes}/>"
            );
        }
        _ => {}
    }
    style::outline(item, shape).map_or_else(String::new, |(path, rule)| {
        path_element(&path, rule, attributes, traced)
    })
}

pub fn rect_element(rect: Rect, radius: f32, attributes: &str) -> String {
    let [x, y, width, height] = [rect.x, rect.y, rect.width, rect.height].map(n);
    let mut out = format!("<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\"");
    if radius > 0. {
        let _ = write!(out, " rx=\"{}\"", n(radius));
    }
    out + attributes + "/>"
}

pub fn path_element(path: &Path, rule: FillRule, attributes: &str, line: bool) -> String {
    let rule = if rule == FillRule::EvenOdd && !line {
        " fill-rule=\"evenodd\""
    } else {
        ""
    };
    format!("<path d=\"{}\"{rule}{attributes}/>", path_data(path))
}

pub fn path_data(path: &Path) -> String {
    let mut out = String::new();
    let mut command = |letter: char, points: &[tiny_skia::Point]| {
        out.push(letter);
        for (index, point) in points.iter().enumerate() {
            let gap = if index == 0 { "" } else { " " };
            let _ = write!(out, "{gap}{} {}", n(point.x), n(point.y));
        }
    };
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(end) => command('M', &[end]),
            PathSegment::LineTo(end) => command('L', &[end]),
            PathSegment::QuadTo(a, end) => command('Q', &[a, end]),
            PathSegment::CubicTo(a, b, end) => command('C', &[a, b, end]),
            PathSegment::Close => command('Z', &[]),
        }
    }
    out
}

pub fn ramp(stops: &[Stop]) -> String {
    let mut out = String::new();
    for stop in stops {
        let (color, alpha) = split(&stop.color);
        let _ = write!(
            out,
            "<stop offset=\"{}\" stop-color=\"{color}\"",
            n(stop.offset)
        );
        if alpha < 1. {
            let _ = write!(out, " stop-opacity=\"{}\"", n(alpha));
        }
        out.push_str("/>");
    }
    out
}

pub fn gaussian(radius: f32, input: &str) -> String {
    format!(
        "<feGaussianBlur{input} stdDeviation=\"{}\"/>",
        n(radius / 2.)
    )
}

/// Puts markup inside a clip, if there is one.
pub fn clipped(piece: &str, clip: Option<&str>) -> String {
    match clip {
        Some(clip) if !piece.is_empty() => {
            format!("<g clip-path=\"url(#{clip})\">{piece}</g>")
        }
        _ => piece.to_owned(),
    }
}

pub fn opacity(value: f32) -> String {
    if value < 1. {
        format!(" opacity=\"{}\"", n(value))
    } else {
        String::new()
    }
}

pub fn blend(blend: Blend) -> String {
    match blend {
        Blend::Normal | Blend::LinearBurn | Blend::LinearDodge => String::new(),
        blend => format!(" style=\"mix-blend-mode:{}\"", blend.css()),
    }
}

/// Splits a color into the opaque part older SVG readers accept and its alpha.
pub fn split(value: &str) -> (String, f32) {
    let color = style::color(value);
    let bytes = color.to_color_u8();
    (
        format!(
            "#{:02X}{:02X}{:02X}",
            bytes.red(),
            bytes.green(),
            bytes.blue()
        ),
        color.alpha(),
    )
}

/// A transform attribute, or nothing when it would not move anything.
pub fn transform(t: Transform) -> String {
    if t.is_identity() {
        String::new()
    } else {
        format!(" transform=\"{}\"", matrix(t))
    }
}

pub fn matrix(t: Transform) -> String {
    let [a, b, c, d] = [t.sx, t.ky, t.kx, t.sy].map(|value| (value * 1e6).round() / 1e6 + 0.);
    if (a, b, c, d) == (1., 0., 0., 1.) {
        return format!("translate({} {})", n(t.tx), n(t.ty));
    }
    format!("matrix({a} {b} {c} {d} {} {})", n(t.tx), n(t.ty))
}

/// Shortens a number to four decimals. Adding zero turns -0 into 0.
pub fn n(value: f32) -> f64 {
    (f64::from(value) * 1e4).round() / 1e4 + 0.
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML has no way to write these, even escaped.
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            '\u{FFFE}' | '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}
