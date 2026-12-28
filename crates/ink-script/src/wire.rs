//! Sends a document to the worker without what it does not need: values that are the default
//! anyway, and the contents of images.

use std::collections::BTreeMap;
use std::sync::Arc;

use ink_model::{Asset, Document, Node};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Scripts can use images but not read them. Validation still needs the file signature.
const SIGNATURE: usize = 16;

pub fn serialize<S: Serializer>(document: &Arc<Document>, to: S) -> Result<S::Ok, S::Error> {
    let Document {
        version,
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
            let start = &asset.data[..asset.data.len().min(SIGNATURE)];
            let asset = Asset {
                mime: asset.mime.clone(),
                data: start.into(),
            };
            (id, asset)
        })
        .collect();
    let mut map = to.serialize_map(None)?;
    map.serialize_entry("version", version)?;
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
    Document::deserialize(from).map(Arc::new)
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
            script component master overrides
        );
        map.end()
    }
}
