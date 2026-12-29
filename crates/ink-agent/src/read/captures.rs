use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use ink_model::{Document, Kind, Point, Rect};
use ink_owner::{Owner, Snapshot};
use ink_review::capture::{self, MAX_CAPTURES};
use ink_scene::Scene;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{View, capture as render};
use crate::wire::Fault;

/// One connection keeps only the view settings, never the pictures or scenes.
#[derive(Default)]
pub(crate) struct Captures(Mutex<VecDeque<Record>>);

#[derive(Clone)]
struct Record {
    id: String,
    live: Weak<Document>,
    proposal: Option<Uuid>,
    page: String,
    node: Option<String>,
    crop: Rect,
    scale: f32,
    at_ms: Option<f64>,
    reduced_motion: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Followup {
    query: Query,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Query {
    Pick {
        capture_id: String,
        x: f32,
        y: f32,
    },
    Measure {
        capture_id: String,
        first: String,
        second: String,
    },
}

pub(super) struct Request<'a> {
    snapshot: &'a Snapshot,
    live: Weak<Document>,
    proposal: Option<Uuid>,
    editable: Editable,
    records: Vec<Record>,
}

enum Editable {
    None,
    Document,
    Variation(HashSet<String>),
}

impl Editable {
    fn for_request(doc: &Document, owner: Option<&Owner>) -> Self {
        match owner.and_then(|owner| owner.request_edit_root(doc).ok()) {
            None => Self::None,
            Some(None) => Self::Document,
            Some(Some(root)) => {
                let mut ids = HashSet::new();
                let mut pending = vec![root];
                while let Some(id) = pending.pop() {
                    if let Some(node) = doc.nodes.get(&id)
                        && ids.insert(id)
                    {
                        pending.extend(node.children.iter().cloned());
                    }
                }
                Self::Variation(ids)
            }
        }
    }

    fn contains(&self, id: &str) -> bool {
        match self {
            Self::None => false,
            Self::Document => true,
            Self::Variation(ids) => ids.contains(id.split_once('/').map_or(id, |(root, _)| root)),
        }
    }
}

pub(crate) fn stale() -> Fault {
    Fault::new(
        "stale_capture",
        "This capture has expired. Capture the layer again with numbered set to true.",
    )
}

impl Captures {
    pub(crate) fn run(
        &self,
        snapshot: &Snapshot,
        params: Value,
        live: &Arc<Document>,
        proposal: Option<Uuid>,
        editor: Option<&Owner>,
    ) -> Result<Value, Fault> {
        let mut request = Request {
            snapshot,
            live: Arc::downgrade(live),
            proposal,
            editable: Editable::for_request(&snapshot.document, editor),
            records: Vec::new(),
        };
        let recent = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if params.get("query").is_some() {
            let Followup { query } = serde_json::from_value(params).map_err(Fault::invalid)?;
            let id = match &query {
                Query::Pick { capture_id, .. } | Query::Measure { capture_id, .. } => capture_id,
            };
            let record = recent()
                .iter()
                .find(|r| &r.id == id && r.proposal == proposal && r.live.ptr_eq(&request.live))
                .cloned()
                .ok_or_else(stale)?;
            return request.query(record, query);
        }
        let params = if params.is_null() { json!({}) } else { params };
        let result = render(
            snapshot,
            serde_json::from_value(params).map_err(Fault::invalid)?,
            &mut request,
        )?;
        if !request.records.is_empty() {
            let mut records = recent();
            records.extend(request.records);
            while records.len() > MAX_CAPTURES {
                records.pop_front();
            }
        }
        Ok(result)
    }
}

impl Request<'_> {
    fn address(&self, value: &mut Value, id: &str, locked: bool) {
        let document = &self.snapshot.document;
        let mut read_only = locked || !self.editable.contains(id);
        if let Some((root, path)) = id.split_once('/') {
            if let Some(instance) = document.nodes.get(root)
                && instance.kind == Kind::Instance
                && document.trace(instance, path).is_some()
            {
                value["instance_id"] = json!(root);
                value["override_path"] = json!(path);
            } else {
                read_only = true;
            }
        } else if let Some(node) = document.nodes.get(id) {
            value["kind"] = json!(node.kind);
        } else {
            read_only = true;
        }
        value["read_only"] = json!(read_only);
    }

    pub(super) fn annotate(
        &mut self,
        picture: &mut Value,
        png: &[u8],
        scene: &Scene,
        view: &View<'_>,
        crop: Rect,
        scale: f32,
        at_ms: Option<f64>,
        reduced_motion: bool,
    ) -> Result<Vec<u8>, Fault> {
        let legend = capture::marks(scene, view.id, crop, scale);
        let marked = crate::numbered::overlay(png, &legend.marks)
            .map_err(|error| Fault::new("rejected", error))?;
        let id = Uuid::new_v4().to_string();
        picture["capture_id"] = json!(id);
        picture["revision"] = json!(self.snapshot.document.revision);
        picture["at_ms"] = json!(at_ms);
        picture["legend"] = Value::Array(
            legend
                .marks
                .iter()
                .map(|mark| {
                    let mut target = json!(mark);
                    self.address(&mut target, &mark.id, mark.locked);
                    target
                })
                .collect(),
        );
        picture["omitted"] = json!(legend.omitted);
        self.records.push(Record {
            id,
            live: self.live.clone(),
            proposal: self.proposal,
            page: view.page.clone(),
            node: view.id.map(str::to_owned),
            crop,
            scale,
            at_ms,
            reduced_motion,
        });
        Ok(marked)
    }

    fn query(&self, record: Record, query: Query) -> Result<Value, Fault> {
        let root = record.node.as_deref();
        let view = View::new(self.snapshot, Some(&record.page), root)?;
        let mut scene = view.snapshot.scene.clone();
        if record.reduced_motion {
            scene = Arc::new(scene.with_reduced_motion());
        }
        if let Some(ms) = record.at_ms {
            scene = Arc::new(scene.at(ms));
        }
        let mut result = json!({
            "capture_id": record.id,
            "document_id": self.snapshot.document.id,
            "revision": self.snapshot.document.revision,
            "page_id": record.page,
            "node_id": root,
            "at_ms": record.at_ms,
            "bounds": record.crop,
            "scale": record.scale,
        });
        match query {
            Query::Pick { x, y, .. } => {
                let hits = capture::pick(&scene, root, record.crop, record.scale, Point { x, y })
                    .ok_or_else(|| {
                    Fault::invalid("Choose a pixel inside the captured image.")
                })?;
                let mut hits = hits.map(|item| {
                    let mut target = json!({
                        "id": item.node.id, "kind": item.node.kind, "name": item.node.name,
                    });
                    self.address(&mut target, &item.node.id, item.locked);
                    target
                });
                result["hits"] = Value::Array(hits.by_ref().take(100).collect());
                result["truncated"] = json!(hits.next().is_some());
            }
            Query::Measure { first, second, .. } => {
                let pair = capture::measure(&scene, root, record.crop, &first, &second)
                    .ok_or_else(|| Fault::invalid("Give two layer IDs visible in this capture."))?;
                result["first"] = json!(first);
                result["second"] = json!(second);
                result["measurement"] = json!(pair);
            }
        }
        Ok(result)
    }
}
