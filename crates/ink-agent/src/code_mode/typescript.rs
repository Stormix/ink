//! Writes the JSON Schemas of tools and commands as TypeScript, which is shorter to read.

use serde_json::Value;

/// Schemas that have a name of their own. Where one turns up inside another, only the name does.
pub struct Types(Vec<(&'static str, Value)>);

impl Types {
    pub fn new(named: Vec<(&'static str, Value)>) -> Self {
        let bare = |(name, schema)| (name, without_description(schema));
        Self(named.into_iter().map(bare).collect())
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.0.iter().map(|(name, _)| *name)
    }

    /// `type Name = …;`
    pub fn declare(&self, name: &str) -> Option<String> {
        let (name, schema) = self.0.iter().find(|(known, _)| *known == name)?;
        Some(format!("type {name} = {};", self.write(schema, 0, true)))
    }

    pub fn of(&self, schema: &Value) -> String {
        self.write(schema, 0, false)
    }

    fn write(&self, schema: &Value, depth: usize, declaring: bool) -> String {
        if !declaring {
            let bare = without_description(schema.clone());
            if let Some((name, _)) = self.0.iter().find(|(_, known)| *known == bare) {
                return (*name).into();
            }
        }
        if let Some(name) = schema["ts"].as_str() {
            return name.into();
        }
        if let Some(value) = schema.get("const") {
            return value.to_string();
        }
        if let Some(values) = schema["enum"].as_array() {
            return union(values.iter().map(Value::to_string));
        }
        if let Some(options) = schema["anyOf"].as_array() {
            let lines: Vec<_> = options
                .iter()
                .map(|option| {
                    let written = self.write(option, depth + 1, false);
                    (written, summary(option))
                })
                .collect();
            if lines.iter().map(|(line, _)| line.len()).sum::<usize>() < 90 {
                return union(lines.into_iter().map(|(line, _)| line));
            }
            let pad = "  ".repeat(depth + 1);
            return lines
                .into_iter()
                .map(|(line, note)| {
                    // An option that was written as a name explains itself elsewhere.
                    let note = note.filter(|_| line.starts_with('{'));
                    let note = note.map(|note| format!("{pad}// {note}\n"));
                    format!("\n{}{pad}| {line}", note.unwrap_or_default())
                })
                .collect();
        }
        match &schema["type"] {
            Value::Array(kinds) => union(kinds.iter().map(|kind| {
                let mut one = schema.clone();
                one["type"] = kind.clone();
                self.write(&one, depth, false)
            })),
            Value::String(kind) => match kind.as_str() {
                "number" | "integer" => "number".into(),
                "string" => "string".into(),
                "boolean" => "boolean".into(),
                "null" => "null".into(),
                "array" => {
                    let item = self.write(&schema["items"], depth, false);
                    match (schema["minItems"].as_u64(), schema["maxItems"].as_u64()) {
                        (Some(least), Some(most)) if least == most => {
                            format!("[{}]", vec![item; most as usize].join(", "))
                        }
                        _ if item.contains(['|', '\n']) && !item.starts_with('{') => {
                            format!("Array<{item}>")
                        }
                        _ => format!("{item}[]"),
                    }
                }
                _ => self.object(schema, depth),
            },
            _ => "unknown".into(),
        }
    }

    fn object(&self, schema: &Value, depth: usize) -> String {
        let Some(fields) = schema["properties"]
            .as_object()
            .filter(|fields| !fields.is_empty())
        else {
            return match &schema["additionalProperties"] {
                more @ Value::Object(_) => {
                    format!("Record<string, {}>", self.write(more, depth, false))
                }
                Value::Bool(false) => "{}".into(),
                _ => "Record<string, unknown>".into(),
            };
        };
        let required: Vec<_> = schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        // Required fields first, starting with the tag that tells variants apart.
        let mut order: Vec<_> = fields.iter().collect();
        order.sort_by_key(|(name, _)| {
            let place = required.iter().position(|other| other == name);
            place.unwrap_or(usize::MAX)
        });
        let written: Vec<_> = order
            .into_iter()
            .map(|(name, field)| {
                let mark = if required.contains(&name.as_str()) {
                    ""
                } else {
                    "?"
                };
                let kind = self.write(field, depth + 1, false);
                (format!("{name}{mark}: {kind}"), note(field))
            })
            .collect();
        let mut written = written;
        if let more @ Value::Object(_) = &schema["additionalProperties"] {
            let kind = self.write(more, depth + 1, false);
            written.push((format!("[other: string]: {kind}"), note(more)));
        }
        let short = written
            .iter()
            .map(|(field, _)| field.len() + 2)
            .sum::<usize>()
            < 90;
        if short
            && written
                .iter()
                .all(|(field, note)| note.is_none() && !field.contains('\n'))
        {
            let fields: Vec<_> = written.into_iter().map(|(field, _)| field).collect();
            return format!("{{ {} }}", fields.join("; "));
        }
        let pad = "  ".repeat(depth + 1);
        let mut text = String::from("{\n");
        for (field, note) in written {
            text += &match note {
                Some(note) => format!("{pad}{field}; // {note}\n"),
                None => format!("{pad}{field};\n"),
            };
        }
        text + &"  ".repeat(depth) + "}"
    }
}

fn union(options: impl Iterator<Item = String>) -> String {
    options.collect::<Vec<_>>().join(" | ")
}

fn summary(schema: &Value) -> Option<String> {
    let text = schema["description"].as_str()?;
    (!text.is_empty()).then(|| text.to_owned())
}

/// The description and the limits that TypeScript has no way to say.
fn note(schema: &Value) -> Option<String> {
    let limit = |key: &str| schema.get(key).filter(|value| value.is_number());
    let range = match (limit("minimum"), limit("maximum")) {
        (Some(least), Some(most)) => Some(format!("{least} to {most}.")),
        (Some(least), None) if least.as_f64() != Some(0.) => Some(format!("At least {least}.")),
        (None, Some(most)) => Some(format!("At most {most}.")),
        _ => limit("exclusiveMinimum").map(|least| format!("Above {least}.")),
    };
    let whole = (schema["type"] == "integer" && range.is_none()).then(|| "Integer.".to_owned());
    let parts: Vec<_> = [summary(schema), range, whole]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn without_description(mut schema: Value) -> Value {
    if let Some(fields) = schema.as_object_mut() {
        fields.remove("description");
    }
    schema
}
