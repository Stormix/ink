//! A selection preview keeps exact paint slots and can only be committed against its source.
use std::collections::{BTreeMap, BTreeSet};

use ink_model::{Command, Document, Patch, Term, Theme, VariableKind, set_layer};
use serde_json::{Value, json};

use crate::lint::tokens::{PaintUse, bind, paints, themes};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replacement {
    Literal(String),
    Variable(String),
}

impl Replacement {
    pub fn parse(doc: &Document, input: &str) -> Result<Self, String> {
        let input = input.trim();
        if input.starts_with('#')
            && let Some(code) = ink_model::parse_color(input)
        {
            return Ok(Self::Literal(code));
        }
        if doc
            .design
            .variables
            .get(input)
            .is_some_and(|v| v.kind == VariableKind::Color)
        {
            return Ok(Self::Variable(input.into()));
        }
        Err("Enter a hex color like #3366CC or choose a color variable.".into())
    }
}

pub struct Sample {
    pub theme: Theme,
    pub before: String,
    pub after: String,
    pub opacity: f32,
}

pub struct Change {
    pub paint: PaintUse,
    pub samples: Vec<Sample>,
}

pub struct Preview {
    document: String,
    revision: u64,
    roots: Vec<String>,
    target: Replacement,
    changes: Vec<Change>,
}

impl Preview {
    pub fn new(
        doc: &Document,
        roots: &[String],
        chosen: &[PaintUse],
        input: &str,
    ) -> Result<Self, String> {
        if roots.is_empty() || chosen.is_empty() {
            return Err("Select a fill or stroke to replace.".into());
        }
        let target = Replacement::parse(doc, input)?;
        let mut inventory = paints(doc, roots)
            .into_iter()
            .map(|p| ((p.id.clone(), p.property.clone()), p))
            .collect::<BTreeMap<_, _>>();
        let mut changes = Vec::new();
        for paint in chosen {
            let key = (paint.id.clone(), paint.property.clone());
            if !paint.editable || inventory.remove(&key).as_ref() != Some(paint) {
                return Err("The selection changed. Review the colors again.".into());
            }
            let unchanged = match &target {
                Replacement::Literal(code) => {
                    paint.binding.is_none() && paint.color.eq_ignore_ascii_case(code)
                }
                Replacement::Variable(name) => paint.binding.as_ref() == Some(name),
            };
            if unchanged {
                continue;
            }
            let samples = themes(doc, &paint.id)?
                .into_iter()
                .map(|theme| sample(doc, paint, &target, theme))
                .collect::<Result<Vec<_>, _>>()?;
            changes.push(Change {
                paint: paint.clone(),
                samples,
            });
        }
        if changes.is_empty() {
            return Err("Those paints already use this color.".into());
        }
        Ok(Self {
            document: doc.id.clone(),
            revision: doc.revision,
            roots: roots.to_vec(),
            target,
            changes,
        })
    }

    pub fn target(&self) -> &Replacement {
        &self.target
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn commands(&self, doc: &Document, roots: &[String]) -> Result<Vec<Command>, String> {
        if self.document != doc.id || self.revision != doc.revision || self.roots != roots {
            return Err("The selection or design changed. Preview the colors again.".into());
        }
        match &self.target {
            Replacement::Variable(name) => {
                let choices: Vec<_> = self
                    .changes
                    .iter()
                    .map(|change| {
                        let paint = &change.paint;
                        (paint.id.as_str(), paint.property.as_str(), name.as_str())
                    })
                    .collect();
                bind(doc, &choices)
            }
            Replacement::Literal(color) => {
                let mut layers = BTreeMap::<&str, BTreeSet<&str>>::new();
                for change in &self.changes {
                    let p = &change.paint;
                    layers.entry(&p.id).or_default().insert(&p.property);
                }
                layers
                    .into_iter()
                    .map(|(id, properties)| literal(doc, id, properties, color))
                    .collect()
            }
        }
    }
}

fn sample(
    doc: &Document,
    paint: &PaintUse,
    target: &Replacement,
    theme: Theme,
) -> Result<Sample, String> {
    let resolve = |name: &str| match doc.design.resolve(name, &theme)? {
        Term::Text(color) => Ok(color.clone()),
        _ => Err(format!("{name} is not a color variable.")),
    };
    let before = match &paint.binding {
        Some(name) => resolve(name)?,
        None => paint.color.clone(),
    };
    let after = match target {
        Replacement::Variable(name) => resolve(name)?,
        Replacement::Literal(code) => code.clone(),
    };
    let path = match paint.property.as_str() {
        "fill" => "appearance.fill.opacity".into(),
        "stroke.color" => "appearance.stroke.base.opacity".into(),
        path => path.replace(".source.color", ".opacity"),
    };
    let opacity = match doc.nodes[&paint.id].design.bindings.get(&path) {
        Some(name) => match doc.design.resolve(name, &theme)? {
            Term::Number(value) => *value,
            _ => return Err(format!("{name} is not an opacity variable.")),
        },
        None => paint.opacity,
    };
    Ok(Sample {
        theme,
        before,
        after,
        opacity,
    })
}

// The patch format replaces whole paint arrays and stroke records. Start with authored
// values, and explicitly retain sibling bindings that differ from their resolved values.
fn literal(
    doc: &Document,
    id: &str,
    properties: BTreeSet<&str>,
    color: &str,
) -> Result<Command, String> {
    let node = &doc.nodes[id];
    let mut fields = json!({});
    let mut bindings = Patch::new();
    for path in properties {
        let (part, pointer) = if path == "fill" {
            fields["fill"] = json!({"type":"solid","color":color});
            bindings.insert(path.into(), Value::Null);
            continue;
        } else if path == "stroke.color" {
            ("stroke", "/stroke/color".to_owned())
        } else if path.starts_with("appearance.stroke.paints.") {
            ("appearance.stroke", format!("/{}", path.replace('.', "/")))
        } else if path.starts_with("appearance.fills.") {
            ("appearance.fills", format!("/{}", path.replace('.', "/")))
        } else {
            return Err("This paint is no longer a solid color.".into());
        };
        let prefix = format!("{part}.");
        if fields
            .pointer(&format!("/{}", part.replace('.', "/")))
            .is_none()
        {
            match part {
                "stroke" => fields["stroke"] = json!(node.stroke),
                "appearance.stroke" => {
                    fields["appearance"]["stroke"] = json!(node.appearance.stroke)
                }
                _ => fields["appearance"]["fills"] = json!(node.appearance.fills),
            }
            for (key, name) in &node.design.bindings {
                if key.starts_with(&prefix) {
                    bindings.insert(key.clone(), json!(name));
                }
            }
        }
        let slot = fields
            .pointer_mut(&pointer)
            .ok_or("The paint changed. Preview the colors again.")?;
        *slot = json!(color);
        bindings.insert(path.into(), Value::Null);
    }
    fields["design"]["bindings"] = Value::Object(bindings);
    Ok(set_layer(id, fields))
}
