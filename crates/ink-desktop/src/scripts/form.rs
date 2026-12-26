//! A script with the values its inputs have on screen.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ink_model::Generated;
use ink_script::{Header, Input, InputKind, ScriptError};
use rune::TextEdit;
use rune_kit::Hsv;
use serde_json::{Value, json};

use crate::overlay::number;

#[derive(Clone)]
pub struct Form {
    pub run_id: Option<uuid::Uuid>,
    pub name: String,
    pub source: String,
    pub header: Header,
    /// Read again before each run, so edits in another program are picked up.
    pub path: Option<PathBuf>,
    /// The frame a run replaces the content of, and what it stored when the form was made.
    pub target: Option<(String, Generated)>,
    pub values: BTreeMap<String, Value>,
    pub edits: BTreeMap<String, TextEdit>,
    /// Why the text in a field can't be used.
    pub wrong: BTreeMap<String, String>,
    /// The colour input whose picker is open.
    pub picking: Option<(String, Hsv)>,
    pub source_open: bool,
    pub logs: Vec<String>,
    pub error: Option<String>,
    pub result_frame: Option<String>,
}

impl Form {
    pub fn new(name: String, source: String, path: Option<PathBuf>) -> Result<Self, ScriptError> {
        let header = Header::parse(&source)?;
        let mut form = Self {
            run_id: None,
            result_frame: None,
            name: header.name.clone().unwrap_or(name),
            source,
            header,
            path,
            target: None,
            values: BTreeMap::new(),
            edits: BTreeMap::new(),
            wrong: BTreeMap::new(),
            picking: None,
            source_open: false,
            logs: vec![],
            error: None,
        };
        form.fill();
        Ok(form)
    }

    /// The form for a generated frame. Keeps what the last run said when it was for the same one.
    pub fn behind(id: String, generated: Generated, before: Option<Self>) -> Self {
        let mut form = Self::new(generated.name.clone(), generated.source.clone(), None)
            .unwrap_or_else(|error| Self {
                run_id: None,
                result_frame: None,
                name: generated.name.clone(),
                source: generated.source.clone(),
                header: Header::default(),
                path: None,
                target: None,
                values: BTreeMap::new(),
                edits: BTreeMap::new(),
                wrong: BTreeMap::new(),
                picking: None,
                source_open: false,
                logs: vec![],
                error: Some(error.to_string()),
            });
        form.values.extend(
            generated
                .inputs
                .iter()
                .filter(|(name, _)| form.header.inputs.iter().any(|input| input.name == **name))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect::<Vec<_>>(),
        );
        form.edits.clear();
        form.fill();
        let same = |form: &Self| form.target.as_ref().is_some_and(|(other, _)| *other == id);
        if let Some(before) = before.filter(same) {
            form.run_id = before.run_id;
            form.logs = before.logs;
            form.error = form.error.or(before.error);
            form.source_open = before.source_open;
        }
        form.target = Some((id, generated));
        form
    }

    pub fn is_for(&self, id: &str, generated: &Generated) -> bool {
        self.target
            .as_ref()
            .is_some_and(|(target, stored)| target == id && stored == generated)
    }

    pub fn same_inputs(&self, submitted: &Self) -> bool {
        self.values == submitted.values
            && self.edits.iter().all(|(name, edit)| {
                submitted
                    .edits
                    .get(name)
                    .is_some_and(|sent| edit.text == sent.text)
            })
    }

    /// Takes a newer version of the script, keeping the values that still fit.
    pub fn renew(&mut self, source: String, header: Header) {
        if let Some(name) = &header.name {
            self.name.clone_from(name);
        }
        self.source = source;
        self.header = header;
        self.values = self.inputs();
        self.edits.clear();
        self.wrong.clear();
        self.fill();
    }

    /// Values for the declared inputs only.
    pub fn inputs(&self) -> BTreeMap<String, Value> {
        accepted(&self.header, &self.values)
    }

    fn fill(&mut self) {
        for input in &self.header.inputs {
            let value = self
                .values
                .entry(input.name.clone())
                .or_insert_with(|| input.default.clone());
            if is_typed(&input.kind) {
                self.edits
                    .entry(input.name.clone())
                    .or_insert_with(|| TextEdit::new(shown(value)));
            }
        }
    }

    pub fn input(&self, name: &str) -> Option<&Input> {
        self.header.inputs.iter().find(|input| input.name == name)
    }

    pub fn set(&mut self, name: &str, value: Value) {
        if let Some(edit) = self.edits.get_mut(name) {
            edit.replace_text(shown(&value));
        }
        self.wrong.remove(name);
        self.values.insert(name.into(), value);
    }

    /// Takes what is typed in a field.
    pub fn commit(&mut self, name: &str) {
        let (Some(input), Some(edit)) = (self.input(name), self.edits.get(name)) else {
            return;
        };
        let text = edit.text.trim();
        if self.values.get(name).map(shown).as_deref() == Some(edit.text.as_str()) {
            self.wrong.remove(name);
            return;
        }
        let value = match input.kind {
            InputKind::Number { .. } => text
                .parse::<f64>()
                .map_or_else(|_| json!(text), |number| json!(number)),
            InputKind::String => json!(edit.text.as_str()),
            _ => json!(text),
        };
        match input.kind.accept(&value) {
            Ok(value) => self.set(name, value),
            Err(message) => {
                self.wrong.insert(name.into(), message);
            }
        }
    }

    /// Takes every field. False when one of them can't be used.
    pub fn commit_all(&mut self) -> bool {
        for name in self.edits.keys().cloned().collect::<Vec<_>>() {
            self.commit(&name);
        }
        self.wrong.is_empty()
    }
}

/// The values that fit a script's inputs.
pub fn accepted(header: &Header, values: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    header
        .inputs
        .iter()
        .filter_map(|input| {
            let value = input.kind.accept(values.get(&input.name)?).ok()?;
            Some((input.name.clone(), value))
        })
        .collect()
}

pub fn is_typed(kind: &InputKind) -> bool {
    matches!(
        kind,
        InputKind::Number { .. } | InputKind::String | InputKind::Color
    )
}

fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(value) => number(value.as_f64().unwrap_or_default() as f32),
        value => value.to_string(),
    }
}
