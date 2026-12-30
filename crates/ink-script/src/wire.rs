//! Sends a document to the worker without what it does not need: values that are the default
//! anyway, and the contents of images.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread;

use crate::{Request, ScriptError};

use ink_model::{Asset, Document, MODEL_MIME, Node};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Scripts can use images but not read them. Validation still needs the file signature.
const SIGNATURE: usize = 16;
/// What a 3D model says about its materials goes along up to this many bytes.
const LONGEST_OUTLINE: usize = 4 << 20;

pub fn serialize<S: Serializer>(document: &Arc<Document>, to: S) -> Result<S::Ok, S::Error> {
    let Document {
        version: _,
        id,
        name,
        revision,
        pages,
        slides,
        comments,
        design,
        fonts,
        roots,
        nodes,
        assets,
    } = &**document;
    let assets: BTreeMap<_, _> = assets
        .iter()
        .map(|(id, asset)| {
            let outline = (asset.mime == MODEL_MIME)
                .then(|| ink_scene::model_outline(&asset.data, LONGEST_OUTLINE))
                .flatten();
            let start = match &outline {
                Some(outline) => outline,
                None => &asset.data[..asset.data.len().min(SIGNATURE)],
            };
            let asset = Asset {
                mime: asset.mime.clone(),
                data: start.into(),
            };
            (id, asset)
        })
        .collect();
    let mut map = to.serialize_map(None)?;
    map.serialize_entry("version", &document.file_version())?;
    map.serialize_entry("id", id)?;
    map.serialize_entry("name", name)?;
    map.serialize_entry("revision", revision)?;
    map.serialize_entry("pages", pages)?;
    map.serialize_entry("slides", slides)?;
    map.serialize_entry("comments", comments)?;
    map.serialize_entry("design", design)?;
    map.serialize_entry("fonts", fonts)?;
    map.serialize_entry("roots", roots)?;
    map.serialize_entry("nodes", &Nodes(nodes))?;
    map.serialize_entry("assets", &assets)?;
    map.end()
}

pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<Document>, D::Error> {
    <Document as Deserialize>::deserialize(from).map(Arc::new)
}

struct Nodes<'a>(&'a BTreeMap<String, Node>);

impl Serialize for Nodes<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let plain = &Node::default();
        let nodes = self.0.iter();
        to.collect_map(nodes.map(move |(id, node)| (id, Sparse { node, plain })))
    }
}

struct Sparse<'a> {
    node: &'a Node,
    plain: &'a Node,
}

/// Taking the layer apart makes a new field fail to compile until it is listed.
macro_rules! write_changed {
    ($map:ident, $sparse:expr, $($field:ident)*) => {
        let Node { $($field),* } = $sparse.node;
        $(if *$field != $sparse.plain.$field {
            $map.serialize_entry(stringify!($field), $field)?;
        })*
    };
}

impl Serialize for Sparse<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut map = to.serialize_map(None)?;
        write_changed!(map, self,
            id page_id name kind children x y width height rotation flip_x flip_y opacity visible
            locked clip radius fill stroke shadow text font_size font_family font_weight layout
            width_mode height_mode path even_odd view_box design appearance flow shape typography
            export_settings script component master overrides
        );
        map.end()
    }
}

const MAX_PARTS: usize = 6;
const PER_PART: usize = 1024;

fn failed(e: impl std::fmt::Display) -> ScriptError {
    ScriptError::new(e.to_string())
}

/// A large request is a header and independent groups of layers. Compact JSON escapes newlines
/// in strings, so each group fits on one line even with embedded scripts or shader sources.
pub(crate) fn encode(mut request: Request) -> Result<Vec<Vec<u8>>, ScriptError> {
    let count = request.document.nodes.len();
    let parts = (count / PER_PART)
        .min(MAX_PARTS)
        .min(thread::available_parallelism().map_or(1, usize::from));
    if parts < 2 {
        return Ok(vec![serde_json::to_vec(&request).map_err(failed)?]);
    }
    let header = Arc::new(request.document.clone_without_nodes());
    let document = std::mem::replace(&mut request.document, header);
    let nodes: Vec<_> = document.nodes.values().collect();
    thread::scope(|scope| {
        let mut jobs = Vec::new();
        for group in nodes.chunks(count.div_ceil(parts)) {
            let job = thread::Builder::new()
                .stack_size(8 * 1024 * 1024)
                .spawn_scoped(scope, move || {
                    let plain = &Node::default();
                    let rows: Vec<_> = group.iter().map(|&node| Sparse { node, plain }).collect();
                    let mut frame = vec![b'\n'];
                    serde_json::to_writer(&mut frame, &rows).map_err(failed)?;
                    Ok::<_, ScriptError>(frame)
                })
                .map_err(failed)?;
            jobs.push(job);
        }
        let mut frames = vec![serde_json::to_vec(&(jobs.len(), count, request)).map_err(failed)?];
        for job in jobs {
            frames.push(
                job.join()
                    .map_err(|_| ScriptError::new("Could not encode script layers"))??,
            );
        }
        Ok(frames)
    })
}

pub fn decode_worker_request(input: &[u8]) -> Result<Request, ScriptError> {
    if input.first() != Some(&b'[') {
        return serde_json::from_slice(input).map_err(failed);
    }
    let mut frames = input.splitn(MAX_PARTS + 2, |&byte| byte == b'\n');
    let header = frames.next().unwrap_or_default();
    let (parts, count, mut request): (usize, usize, Request) =
        serde_json::from_slice(header).map_err(failed)?;
    let frames: Vec<_> = frames.collect();
    if !(2..=MAX_PARTS).contains(&parts) || frames.len() != parts {
        return Err(ScriptError::new("Incomplete script request"));
    }
    let nodes = &mut Arc::make_mut(&mut request.document).nodes;
    thread::scope(|scope| {
        let mut jobs = Vec::new();
        for frame in frames {
            let job = thread::Builder::new()
                .stack_size(8 * 1024 * 1024)
                .spawn_scoped(scope, move || {
                    serde_json::from_slice::<Vec<Node>>(frame).map_err(failed)
                })
                .map_err(failed)?;
            jobs.push(job);
        }
        for job in jobs {
            let group = job
                .join()
                .map_err(|_| ScriptError::new("Could not read script layers"))??;
            nodes.extend(group.into_iter().map(|node| (node.id.clone(), node)));
        }
        Ok::<_, ScriptError>(())
    })?;
    if nodes.len() != count {
        return Err(ScriptError::new("Missing or repeated script layers"));
    }
    Ok(request)
}
