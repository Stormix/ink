//! Recognizes the filters that design tools write for shadows and blurs.

use ink_model::{Blend, BlurEffect, Effect, EffectKind, ShadowEffect};
use usvg::filtra_types::{ColorMatrix, CompositeOperator, Input, Primitive};

#[derive(Clone, Debug)]
enum Part {
    Source,
    Shadow(ShadowEffect),
    Inner(ShadowEffect),
}

/// What one step of a filter produces, as far as Ink can draw it.
#[derive(Clone, Debug)]
enum Image {
    /// The layer and shadows around it, bottom first.
    Stack(Vec<Part>),
    /// The layer, blurred.
    Blurred(f32),
    /// The layer's shape in one color.
    Shape(Silhouette),
    Flood([f32; 4]),
}

#[derive(Clone, Copy, Debug)]
struct Silhouette {
    x: f32,
    y: f32,
    deviation: f32,
    color: [f32; 4],
    /// Covers what the moved shape leaves open inside the layer.
    inner: bool,
}

/// Reads a filter as effects in order. `None` when it does something else.
pub fn effects(filter: &usvg::filter::Filter) -> Option<Vec<Effect>> {
    let mut done: Vec<Image> = Vec::new();
    for node in filter.nodes() {
        let input = |index: usize| -> Option<Image> {
            Some(match node.inputs.get(index)? {
                Input::SourceGraphic => Image::Stack(vec![Part::Source]),
                Input::SourceAlpha => Image::Shape(Silhouette {
                    x: 0.,
                    y: 0.,
                    deviation: 0.,
                    color: [0., 0., 0., 1.],
                    inner: false,
                }),
                Input::Result(index) => done.get(*index)?.clone(),
            })
        };
        let result = match &node.primitive {
            Primitive::Flood(flood) => {
                let color = flood.color;
                Image::Flood([color.r, color.g, color.b, color.a * flood.opacity])
            }
            Primitive::Offset(offset) => match input(0)? {
                Image::Shape(shape) => Image::Shape(Silhouette {
                    x: shape.x + offset.dx,
                    y: shape.y + offset.dy,
                    ..shape
                }),
                _ => return None,
            },
            Primitive::GaussianBlur(blur) => {
                let deviation = (blur.std_dev_x + blur.std_dev_y) / 2.;
                match input(0)? {
                    Image::Shape(shape) => Image::Shape(Silhouette {
                        deviation: shape.deviation.hypot(deviation),
                        ..shape
                    }),
                    Image::Stack(parts) if matches!(parts[..], [Part::Source]) => {
                        Image::Blurred(deviation)
                    }
                    _ => return None,
                }
            }
            Primitive::DropShadow(shadow) => {
                let color = shadow.color;
                let shape = Silhouette {
                    x: shadow.dx,
                    y: shadow.dy,
                    deviation: (shadow.std_dev_x + shadow.std_dev_y) / 2.,
                    color: [color.r, color.g, color.b, color.a * shadow.opacity],
                    inner: false,
                };
                stack(Image::Shape(shape), input(0)?, Blend::Normal)?
            }
            Primitive::ColorMatrix(ColorMatrix::Matrix(m)) => match input(0)? {
                Image::Shape(shape) => {
                    let flat = |row: usize| m[row * 5..row * 5 + 3].iter().all(|k| *k == 0.);
                    if !(flat(0) && flat(1) && flat(2)) {
                        return None;
                    }
                    let alpha = (m[18] * shape.color[3]).clamp(0., 1.);
                    let channel = |row: usize| {
                        (m[row * 5 + 3] * shape.color[3] + m[row * 5 + 4]).clamp(0., 1.)
                    };
                    Image::Shape(Silhouette {
                        color: [channel(0), channel(1), channel(2), alpha],
                        ..shape
                    })
                }
                _ => return None,
            },
            Primitive::Composite(composite) => match (composite.operator, input(0)?, input(1)?) {
                (CompositeOperator::Over, top, bottom) => stack(bottom, top, Blend::Normal)?,
                (CompositeOperator::In, Image::Flood(color), Image::Shape(shape)) => {
                    Image::Shape(Silhouette {
                        color: [color[0], color[1], color[2], color[3] * shape.color[3]],
                        ..shape
                    })
                }
                // Hides the shadow behind the layer, which paints over it anyway.
                (CompositeOperator::Out, Image::Shape(shape), Image::Shape(_)) => {
                    Image::Shape(shape)
                }
                (
                    CompositeOperator::Arithmetic { k1, k2, k3, k4 },
                    Image::Shape(shape),
                    Image::Shape(_),
                ) if [k1, k2, k3, k4] == [0., -1., 1., 0.] => Image::Shape(Silhouette {
                    inner: true,
                    ..shape
                }),
                _ => return None,
            },
            Primitive::Blend(mix) => {
                let blend = crate::stack::blend(mix.mode.keyword())?;
                stack(input(1)?, input(0)?, blend)?
            }
            Primitive::Merge(_) => {
                let mut whole = Image::Stack(vec![]);
                for index in 0..node.inputs.len() {
                    whole = stack(whole, input(index)?, Blend::Normal)?;
                }
                whole
            }
            _ => return None,
        };
        done.push(result);
    }
    match done.pop()? {
        Image::Blurred(deviation) => Some(vec![Effect {
            visible: true,
            kind: EffectKind::LayerBlur(BlurEffect {
                radius: deviation * 2.,
            }),
        }]),
        Image::Stack(parts) => {
            let source = parts.iter().position(|part| matches!(part, Part::Source))?;
            let mut out = Vec::new();
            for (index, part) in parts.into_iter().enumerate() {
                let kind = match part {
                    Part::Source => continue,
                    Part::Shadow(shadow) if index < source => EffectKind::DropShadow(shadow),
                    Part::Inner(shadow) if index > source => EffectKind::InnerShadow(shadow),
                    _ => return None,
                };
                out.push(Effect {
                    visible: true,
                    kind,
                });
            }
            Some(out)
        }
        _ => None,
    }
}

fn parts(image: Image, blend: Blend) -> Option<Vec<Part>> {
    match image {
        Image::Stack(parts) if blend == Blend::Normal => Some(parts),
        Image::Stack(parts) if matches!(parts[..], [Part::Source]) => Some(parts),
        // A clear flood stands in for the background in exported filters.
        Image::Flood(color) if color[3] == 0. => Some(vec![]),
        Image::Shape(shape) => {
            let shadow = ShadowEffect {
                x: shape.x,
                y: shape.y,
                blur: shape.deviation * 2.,
                spread: 0.,
                color: crate::paint::hex(shape.color.map(|channel| channel * 255.)),
                opacity: 1.,
                blend,
            };
            Some(vec![if shape.inner {
                Part::Inner(shadow)
            } else {
                Part::Shadow(shadow)
            }])
        }
        _ => None,
    }
}

fn stack(bottom: Image, top: Image, blend: Blend) -> Option<Image> {
    let mut all = parts(bottom, Blend::Normal)?;
    all.extend(parts(top, blend)?);
    Some(Image::Stack(all))
}
