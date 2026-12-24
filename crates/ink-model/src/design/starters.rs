//! Original design systems that come with Ink. Each is an ordinary design, used as a library.

use super::*;

mod almanac;
mod harbor;
mod signal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Starter {
    pub key: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
}

pub const ALL: [Starter; 3] = [
    Starter {
        key: "harbor",
        name: "Harbor",
        summary: "Forms, lists and cards for product screens. Light and dark, roomy or compact.",
    },
    Starter {
        key: "almanac",
        name: "Almanac",
        summary: "Serif headlines, rules and story layouts for reading. Light and dark.",
    },
    Starter {
        key: "signal",
        name: "Signal",
        summary: "Metrics, toggles and controls for dashboards, on a phone or a desktop.",
    },
];

/// The frame that shows a starter's components together. It is not part of the library.
pub const OVERVIEW: &str = "overview";

/// Marks where a linked library came from.
pub const SCHEME: &str = "starter:";

/// Builds a starter. The result is the same every time, so refreshing one finds no changes.
pub fn document(key: &str) -> Option<Document> {
    let sheet = match key {
        "harbor" => harbor::build(),
        "almanac" => almanac::build(),
        "signal" => signal::build(),
        _ => return None,
    };
    let starter = ALL.iter().find(|starter| starter.key == key)?;
    Some(Document {
        id: format!("starter-{key}"),
        name: starter.name.into(),
        revision: 1,
        ..sheet.doc
    })
}

/// A starter's overview on its own, in the given theme.
pub fn overview(key: &str, theme: &Theme) -> Option<Document> {
    let mut doc = document(key)?;
    doc.design.theme.extend(theme.clone());
    Some(doc)
}

struct Sheet {
    doc: Document,
}

/// A layer under construction.
struct Layer(Node);

fn literal(kind: VariableKind, value: &str) -> Term {
    if let Some(name) = value.strip_prefix('=') {
        return Term::alias(name);
    }
    match kind {
        VariableKind::Number => Term::Number(value.parse().unwrap_or_default()),
        VariableKind::Boolean => Term::Boolean(value == "true"),
        VariableKind::Color | VariableKind::Text => Term::Text(value.into()),
    }
}

impl Sheet {
    fn new(axes: &[(&str, &[&str])]) -> Self {
        let mut doc = Document::default();
        for (axis, values) in axes {
            let values = values.iter().map(|value| (*value).to_owned()).collect();
            doc.design.themes.insert((*axis).into(), values);
        }
        Self { doc }
    }

    /// Defines variables. A value starting with `=` refers to another variable.
    fn define(&mut self, kind: VariableKind, values: &[(&str, &str)]) {
        for (name, value) in values {
            let variable = Variable::new(kind, literal(kind, value));
            self.doc.design.variables.insert((*name).into(), variable);
        }
    }

    /// Adds the values variables have in one theme.
    fn themed(&mut self, axis: &str, choice: &str, values: &[(&str, &str)]) {
        for (name, value) in values {
            if let Some(variable) = self.doc.design.variables.get_mut(*name) {
                variable.values.push(ThemedValue {
                    value: literal(variable.kind, value),
                    theme: Theme::from([(axis.into(), choice.into())]),
                });
            }
        }
    }

    fn add(&mut self, parent: &str, layer: Layer) {
        let id = layer.0.id.clone();
        self.doc.nodes.insert(id.clone(), layer.0);
        match self.doc.nodes.get_mut(parent) {
            Some(parent) => parent.children.push(id),
            None => self.doc.roots.push(id),
        }
    }

    /// Adds a component with its content.
    fn component(&mut self, layer: Layer, content: Vec<Layer>) {
        let id = layer.0.id.clone();
        self.add(
            "",
            Layer(Node {
                component: true,
                ..layer.0
            }),
        );
        for child in content {
            self.add(&id, child);
        }
    }

    /// Adds an instance, with text for some of its layers.
    fn place(&mut self, parent: &str, id: &str, master: &str, texts: &[(&str, &str)]) {
        let Some(source) = self.doc.nodes.get(master) else {
            return;
        };
        let mut node = Node {
            id: id.into(),
            name: source.name.clone(),
            kind: Kind::Instance,
            master: Some(master.into()),
            width: source.width,
            height: source.height,
            width_mode: source.width_mode,
            height_mode: source.height_mode,
            ..Node::default()
        };
        for (target, text) in texts {
            let mut patch = Patch::new();
            patch.insert("text".into(), Value::String((*text).into()));
            node.overrides.insert((*target).into(), patch);
        }
        self.add(parent, Layer(node));
    }

    /// Groups components into variants. Each choice lists a component and its property values.
    fn family(&mut self, name: &str, properties: &[(&str, &[&str])], variants: &[(&str, &[&str])]) {
        let family = VariantFamily {
            name: name.into(),
            properties: properties
                .iter()
                .map(|(name, values)| VariantProperty {
                    name: (*name).into(),
                    values: values.iter().map(|value| (*value).to_owned()).collect(),
                })
                .collect(),
            variants: variants
                .iter()
                .map(|(id, values)| {
                    let choice = properties
                        .iter()
                        .zip(*values)
                        .map(|((property, _), value)| ((*property).into(), (*value).into()))
                        .collect();
                    ((*id).to_owned(), choice)
                })
                .collect(),
        };
        self.doc
            .design
            .families
            .insert(name.to_lowercase(), family);
    }
}

/// A frame that fits its content in a row.
fn row(id: &str, name: &str) -> Layer {
    Layer(Node {
        id: id.into(),
        name: name.into(),
        kind: Kind::Frame,
        width_mode: Sizing::Fit,
        height_mode: Sizing::Fit,
        layout: Layout {
            direction: Direction::Row,
            align: Align::Center,
            ..Layout::default()
        },
        ..Node::default()
    })
}

fn column(id: &str, name: &str) -> Layer {
    let mut layer = row(id, name);
    layer.0.layout.direction = Direction::Column;
    layer.0.layout.align = Align::Start;
    layer
}

fn shape(id: &str, name: &str, kind: Kind, width: f32, height: f32) -> Layer {
    Layer(Node {
        id: id.into(),
        name: name.into(),
        kind,
        width,
        height,
        ..Node::default()
    })
}

/// Text in the given variables for color, font and size.
fn text(id: &str, content: &str, color: &str, font: &str, size: &str, weight: u16) -> Layer {
    Layer(Node {
        id: id.into(),
        name: content.chars().take(24).collect(),
        kind: Kind::Text,
        text: content.into(),
        width_mode: Sizing::Fit,
        height_mode: Sizing::Fit,
        font_weight: weight,
        ..Node::default()
    })
    .bind("fill", color)
    .bind("font_family", font)
    .bind("font_size", size)
}

impl Layer {
    fn bind(mut self, property: &str, variable: &str) -> Self {
        self.0.design.bindings.insert(property.into(), variable.into());
        self
    }

    fn fill(self, variable: &str) -> Self {
        self.bind("fill", variable)
    }

    fn radius(self, variable: &str) -> Self {
        self.bind("radius", variable)
    }

    fn line(mut self, variable: &str, width: f32) -> Self {
        self.0.stroke = Some(Stroke {
            color: "#000000".into(),
            width,
        });
        self.bind("stroke.color", variable)
    }

    fn gap(self, variable: &str) -> Self {
        self.bind("layout.gap", variable)
    }

    /// Binds padding above and below to one variable, and at the sides to another.
    fn pad(self, block: &str, inline: &str) -> Self {
        self.bind("layout.padding.0", block)
            .bind("layout.padding.2", block)
            .bind("layout.padding.1", inline)
            .bind("layout.padding.3", inline)
    }

    fn wide(mut self, width: f32) -> Self {
        self.0.width = width;
        self.0.width_mode = Sizing::Fixed;
        self
    }

    fn stretch(mut self) -> Self {
        self.0.width_mode = Sizing::Fill;
        self
    }

    fn at(mut self, x: f32, y: f32) -> Self {
        (self.0.x, self.0.y) = (x, y);
        self
    }

    fn spread(mut self) -> Self {
        self.0.layout.justify = Align::SpaceBetween;
        self
    }

    fn centered(mut self) -> Self {
        self.0.layout.justify = Align::Center;
        self.0.layout.align = Align::Center;
        self
    }

    fn leading(mut self, multiple: f32) -> Self {
        self.0.typography.line_height = Some(multiple);
        self
    }

    fn slot(mut self, name: &str, suggestions: &[&str]) -> Self {
        self.0.design.slot = Some(ComponentSlot {
            name: name.into(),
            suggestions: suggestions.iter().map(|id| (*id).to_owned()).collect(),
        });
        self
    }
}
