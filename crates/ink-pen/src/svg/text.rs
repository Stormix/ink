//! Keeps SVG text editable. Text on a path, turned glyphs and vertical text become outlines.

use super::{Finish, Layers};
use crate::{place, stack};
use ink_model::*;
use kurbo::Affine;
use usvg::{TextAnchor, TextFlow, TextSpan, WritingMode};

/// Text that starts at one point and has one style.
struct Run<'a> {
    x: f32,
    baseline: f32,
    anchor: TextAnchor,
    /// Continues right after the run before it.
    joined: bool,
    text: String,
    span: &'a TextSpan,
    line_height: Option<f32>,
}

fn same_style(a: &TextSpan, b: &TextSpan) -> bool {
    a.font() == b.font()
        && a.font_size() == b.font_size()
        && match (a.fill(), b.fill()) {
            (Some(a), Some(b)) => a.paint() == b.paint() && a.opacity() == b.opacity(),
            (a, b) => a.is_none() && b.is_none(),
        }
        && match (a.stroke(), b.stroke()) {
            (Some(a), Some(b)) => {
                a.paint() == b.paint() && a.opacity() == b.opacity() && a.width() == b.width()
            }
            (a, b) => a.is_none() && b.is_none(),
        }
        && a.is_visible() == b.is_visible()
        && a.letter_spacing() == b.letter_spacing()
        && a.decoration().underline().is_some() == b.decoration().underline().is_some()
        && a.decoration().line_through().is_some() == b.decoration().line_through().is_some()
}

/// Width, height and first baseline of a text layer as Ink sets it.
fn measure(node: &Node) -> [f32; 3] {
    let id = "text".to_owned();
    let mut document = Document::default();
    document.roots.push(id.clone());
    document.nodes.insert(
        id.clone(),
        Node {
            id: id.clone(),
            x: 0.,
            y: 0.,
            ..node.clone()
        },
    );
    let scene = ink_scene::resolve(&document);
    let Some(item) = scene.get(&id) else {
        return [0., node.font_size, node.font_size];
    };
    let baseline = item
        .text
        .as_ref()
        .and_then(|block| Some(block.lines.first()?.baseline));
    [
        item.local.width,
        item.local.height,
        baseline.unwrap_or(node.font_size),
    ]
}

impl Layers {
    pub(super) fn text(&mut self, text: &usvg::Text, to: Affine) -> Result<Vec<String>, String> {
        let name = self.name(text.id(), "Text");
        let bent = text
            .chunks()
            .iter()
            .any(|chunk| matches!(chunk.text_flow(), TextFlow::Path(_)));
        let turned = text.rotate().iter().any(|angle| *angle != 0.);
        if bent || turned || text.writing_mode() == WritingMode::TopToBottom {
            self.report.add(
                "Vertical, turned or path-following text became outlines",
                &name,
            );
            let children = self.group(text.flattened(), to)?;
            if children.is_empty() {
                return Ok(vec![]);
            }
            return self.collect(name, children, Finish::default());
        }

        let runs = self.merge(self.runs(text), &name);
        let link = self
            .element(text.id())
            .and_then(|element| element.link.clone());
        if let Some(link) = link.as_ref().filter(|link| !is_link(link)) {
            self.report
                .add(format!("The link {link} was left out"), &name);
        }
        let link = link.filter(|link| is_link(link));
        let single = runs.len() == 1;
        let mut out = Vec::new();
        let mut index = 0;
        while index < runs.len() {
            // Runs that follow one another are aligned as one line.
            let count = 1 + runs[index + 1..]
                .iter()
                .take_while(|run| run.joined)
                .count();
            let line = &runs[index..index + count];
            index += count;
            let nodes: Vec<Node> = line
                .iter()
                .map(|run| self.styled(run, link.clone()))
                .collect();
            let sizes: Vec<[f32; 3]> = nodes.iter().map(measure).collect();
            let width: f32 = sizes.iter().map(|size| size[0]).sum();
            let mut x = line[0].x
                - match line[0].anchor {
                    TextAnchor::Start => 0.,
                    TextAnchor::Middle => width / 2.,
                    TextAnchor::End => width,
                };
            for ((run, mut node), [width, height, baseline]) in line.iter().zip(nodes).zip(sizes) {
                let left = x + run.x - line[0].x;
                x += width;
                node.name = if single {
                    name.clone()
                } else {
                    node.text.chars().take(60).collect()
                };
                let top = run.baseline - baseline;
                let bounds = kurbo::Rect::new(
                    left as f64,
                    top as f64,
                    (left + width) as f64,
                    (top + height) as f64,
                );
                if !place::keeps_boxes(to) || !place::is_even(to) {
                    self.report
                        .add("Skewed or stretched text was straightened", &name);
                }
                place::place(&mut node, to, bounds);
                let scale = place::scale(to) as f32;
                node.font_size = (node.font_size * scale).clamp(0.1, 4096.);
                node.typography.letter_spacing *= scale;
                let map = place::fractions(bounds);
                if let Some(fill) = run.span.fill() {
                    let paint = self.paint(fill.paint(), fill.opacity().get(), map, &name)?;
                    stack::set_fills(&mut node, paint.into_iter().collect(), &mut self.report);
                }
                if let Some(stroke) = run.span.stroke() {
                    self.stroke(&mut node, stroke, to, map)?;
                }
                out.push(self.add(node)?);
            }
        }
        if out.len() > 1 {
            return self.collect(name, out, Finish::default());
        }
        Ok(out)
    }

    fn styled(&mut self, run: &Run<'_>, link: Option<String>) -> Node {
        let span = run.span;
        let font = span.font();
        let families: Vec<String> = font.families().iter().map(ToString::to_string).collect();
        let lost = [
            (span.small_caps(), "Small capitals became normal letters"),
            (
                span.word_spacing() != 0.,
                "Extra space between words was left out",
            ),
            (
                span.text_length().is_some(),
                "Text fitted to a length has its natural width",
            ),
            (
                !span.baseline_shift().is_empty(),
                "Raised and lowered text returned to the baseline",
            ),
            (
                span.decoration().overline().is_some(),
                "Lines above text were left out",
            ),
        ];
        for (_, message) in lost.into_iter().filter(|(lost, _)| *lost) {
            self.report.add(message, &run.text);
        }
        Node {
            kind: Kind::Text,
            text: run.text.clone(),
            font_family: match families.as_slice() {
                [one] => one.trim_matches('"').to_owned(),
                _ => families.join(", "),
            },
            font_size: span.font_size().get().clamp(0.1, 4096.),
            font_weight: font.weight().clamp(1, 1000),
            visible: span.is_visible(),
            width_mode: Sizing::Fit,
            height_mode: Sizing::Fit,
            typography: Typography {
                italic: font.style() != usvg::FontStyle::Normal,
                letter_spacing: span.letter_spacing(),
                line_height: run.line_height,
                underline: span.decoration().underline().is_some(),
                strikethrough: span.decoration().line_through().is_some(),
                align: match run.anchor {
                    _ if run.line_height.is_none() => TextAlign::Start,
                    TextAnchor::Start => TextAlign::Left,
                    TextAnchor::Middle => TextAlign::Center,
                    TextAnchor::End => TextAlign::Right,
                },
                link,
                ..Typography::default()
            },
            ..Node::default()
        }
    }

    fn runs<'a>(&self, text: &'a usvg::Text) -> Vec<Run<'a>> {
        let mut out: Vec<Run<'a>> = Vec::new();
        let (mut x, mut y) = (0., 0.);
        let mut offset = 0;
        for chunk in text.chunks() {
            x = chunk.x().unwrap_or(x);
            y = chunk.y().unwrap_or(y);
            let mut joined = false;
            for span in chunk.spans() {
                let content = chunk.text().get(span.start()..span.end()).unwrap_or("");
                let count = content.chars().count();
                let shift = |list: &[f32]| -> (f32, f32) {
                    let own = list.get(offset..offset + count).unwrap_or(&[]);
                    (own.first().copied().unwrap_or(0.), own.iter().sum())
                };
                let (first_x, _) = shift(text.dx());
                let (first_y, all_y) = shift(text.dy());
                if !joined {
                    x += first_x;
                }
                out.push(Run {
                    x,
                    baseline: y + first_y,
                    anchor: chunk.anchor(),
                    joined,
                    text: content.to_owned(),
                    span,
                    line_height: None,
                });
                y += all_y;
                offset += count;
                joined = true;
            }
        }
        out
    }

    /// Joins evenly spaced lines into paragraphs, and letters placed one by one into words.
    fn merge<'a>(&mut self, runs: Vec<Run<'a>>, name: &str) -> Vec<Run<'a>> {
        let mut words: Vec<Run<'a>> = Vec::new();
        for run in runs {
            if let Some(last) = words.last_mut()
                && same_style(last.span, run.span)
                && last.baseline == run.baseline
                && (run.joined || run.text.chars().count() == 1 && run.x > last.x)
            {
                if !run.joined {
                    self.report
                        .add("Letters placed one by one follow the font's spacing", name);
                }
                last.text.push_str(&run.text);
                continue;
            }
            words.push(run);
        }
        words.retain(|run| !run.text.trim().is_empty());

        let mut lines: Vec<Run<'a>> = Vec::new();
        let mut last_baseline = 0.;
        let followed: Vec<bool> = (0..words.len())
            .map(|index| words.get(index + 1).is_some_and(|next| next.joined))
            .collect();
        for (run, followed) in words.into_iter().zip(followed) {
            if let Some(last) = lines.last_mut() {
                let size = run.span.font_size().get();
                let step = (run.baseline - last_baseline) / size;
                let even = last
                    .line_height
                    .is_none_or(|height| (height - step).abs() < 0.01);
                if !run.joined
                    && !last.joined
                    && !followed
                    && run.x == last.x
                    && run.anchor == last.anchor
                    && even
                    && (0.5..=4.).contains(&step)
                    && same_style(last.span, run.span)
                {
                    let line = last.text.trim_end().len();
                    last.text.truncate(line);
                    last.text.push('\n');
                    last.text.push_str(run.text.trim());
                    last.line_height = Some(step);
                    last_baseline = run.baseline;
                    continue;
                }
            }
            last_baseline = run.baseline;
            lines.push(run);
        }
        lines
    }
}
