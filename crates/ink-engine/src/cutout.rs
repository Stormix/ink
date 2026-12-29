//! Background removal leaves the original paint on its layer. Submit each returned command
//! list as one batch at exactly the snapshot revision, without rebasing.

use std::sync::Arc;

use ink_model::{
    Appearance, Asset, Command, Document, ImageCrop, ImageFit, Kind, MAX_ASSET_BYTES, MaskMode,
    Mix, Node, Paint, Patch, Sizing, Source, fresh_id,
};
use serde_json::{Value, json};

use crate::record::parents;

const GROUP: &str = "cutout-group-";
const MASK: &str = "cutout-mask-";
const PNG: &str = "cutout-png-";
const STACK: &str = "Select an image outside an existing mask stack";
const STILL: &str =
    "Select a still image. A single mask can’t follow movement in a video or animation";
const SINGLE: &str = "Select a layer with one visible image fill";
const LOCKED: &str = "Unlock the image and its parent layers first";
const STALE: &str = "The design changed. Preview the cutout again";

#[derive(Clone, PartialEq)]
pub struct Snapshot {
    pub revision: u64,
    pub image: String,
    pub asset: String,
    pub visible: Option<bool>,
    document: String,
    page: String,
    parent: Option<String>,
    index: usize,
    original: Arc<Node>,
    source: Asset,
    existing: Option<Arc<Cutout>>,
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("revision", &self.revision)
            .field("image", &self.image)
            .field("asset", &self.asset)
            .field("visible", &self.visible)
            .finish_non_exhaustive()
    }
}

#[derive(PartialEq)]
struct Cutout {
    group: Node,
    mask: Node,
}

impl Snapshot {
    /// Accept the original layer or either of its two generated layers after reopening.
    pub fn new(doc: &Document, id: &str) -> Result<Self, String> {
        let selected = doc.nodes.get(id).ok_or(SINGLE)?;
        if !id.starts_with(GROUP) && selected.images().next().is_none() {
            return Err(SINGLE.into());
        }
        let parents = parents(doc);
        let parent = |id: &str| {
            parents
                .get(id)
                .copied()
                .flatten()
                .and_then(|id| doc.nodes.get(id))
        };
        let group = if id.starts_with(GROUP) {
            Some(selected)
        } else {
            parent(id).filter(|n| n.id.starts_with(GROUP))
        };
        let (image, existing) = if let Some(group) = group {
            let (mask, image) = intact(doc, group).ok_or(STACK)?;
            if mask.locked {
                return Err(LOCKED.into());
            }
            (
                image,
                Some(Arc::new(Cutout {
                    group: group.clone(),
                    mask: mask.clone(),
                })),
            )
        } else {
            (selected, None)
        };
        if image.locked {
            return Err(LOCKED.into());
        }
        if image.is_mask() || image.id.starts_with(MASK) {
            return Err(STACK.into());
        }
        if image.component || image.script.is_some() {
            return Err("Select an image outside a component or script".into());
        }
        if !matches!(
            image.kind,
            Kind::Rectangle | Kind::Ellipse | Kind::Path | Kind::Frame
        ) || !image.children.is_empty()
            || !image.visible
        {
            return Err(SINGLE.into());
        }
        if !image.design.motion.is_empty() || image.changes().next().is_some() {
            return Err("Select an image without animation or state changes".into());
        }
        if image.design.bindings.keys().any(|key| {
            matches!(key.as_str(), "width" | "height" | "rotation" | "visible")
                || key.starts_with("flow.")
        }) {
            return Err(
                "Select an image without variables controlling its size, rotation or visibility"
                    .into(),
            );
        }
        let (asset, ..) = picture(image)?;
        let source = doc.assets.get(&asset).ok_or(SINGLE)?;
        if !still(source) {
            return Err(STILL.into());
        }
        let outer = group.unwrap_or(image);
        let mut current = outer;
        loop {
            if current.locked {
                return Err(LOCKED.into());
            }
            if current.component
                || current.script.is_some()
                || current.is_boolean()
                || current.kind == Kind::Instance
            {
                return Err("Select an image outside a component, script or boolean group".into());
            }
            if current.is_mask() {
                return Err(STACK.into());
            }
            let Some(above) = parent(&current.id) else {
                break;
            };
            if above
                .children
                .iter()
                .take_while(|id| **id != current.id)
                .any(|id| doc.nodes.get(id).is_some_and(Node::is_mask))
            {
                return Err(STACK.into());
            }
            current = above;
        }
        let page = current.page_id.clone();
        let (parent, index) = if let Some(above) = parent(&outer.id) {
            (
                Some(above.id.clone()),
                above.children.iter().position(|id| *id == outer.id),
            )
        } else {
            (
                None,
                doc.roots
                    .iter()
                    .filter(|id| doc.nodes[*id].page_id == page)
                    .position(|id| *id == outer.id),
            )
        };
        Ok(Self {
            revision: doc.revision,
            image: image.id.clone(),
            asset,
            visible: existing.as_ref().map(|c| c.mask.visible),
            document: doc.id.clone(),
            page,
            parent,
            index: index.ok_or(SINGLE)?,
            original: Arc::new(image.clone()),
            source: source.clone(),
            existing,
        })
    }

    pub fn validate(&self, doc: &Document) -> Result<(), String> {
        if self.revision != doc.revision
            || self.document != doc.id
            || Self::new(doc, &self.image).as_ref() != Ok(self)
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    /// The caller encodes the oriented source pixel grid as an 8-bit RGBA PNG.
    pub fn apply(&self, doc: &Document, png: Vec<u8>) -> Result<Vec<Command>, String> {
        self.validate(doc)?;
        if !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            || png.get(24..26) != Some(&[8, 6])
            || !still_png(&png)
            || !png.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
        {
            return Err("The mask needs an RGBA PNG. Preview the cutout again".into());
        }
        let old = self.existing.as_ref().and_then(|c| {
            let id = c.mask.images().next()?;
            (!used_elsewhere(doc, id, Some(&c.mask.id))).then_some(id)
        });
        let used: usize = doc
            .assets
            .iter()
            .filter(|(id, _)| Some(id.as_str()) != old)
            .map(|(_, asset)| asset.data.len())
            .sum();
        if png.len() > MAX_ASSET_BYTES.saturating_sub(used) {
            return Err(
                "The mask would exceed the 128 MiB asset limit. Try a smaller image".into(),
            );
        }
        let asset = format!("{PNG}{}", fresh_id());
        let put = Command::PutAsset {
            id: asset.clone(),
            asset: Asset {
                mime: "image/png".into(),
                data: png.into(),
            },
        };
        let image = &self.original;
        let (_, fit, crop) = picture(image)?;
        let paint = Paint::new(
            Source::Image {
                asset,
                fit,
                crop,
                link: None,
                poster: None,
            },
            Mix::default(),
        );
        if let Some(cutout) = &self.existing {
            let mut patch = Patch::new();
            patch.insert("visible".into(), json!(true));
            patch.insert("appearance".into(), json!({ "fills": [paint] }));
            return Ok(vec![put, update(&cutout.mask, patch)]);
        }
        let key = fresh_id();
        let mut group = wrapper(image);
        group.id = format!("{GROUP}{key}");
        group.name = "Cutout".into();
        let mask = mask_node(format!("{MASK}{key}"), image, paint);
        let inside = Some(group.id.clone());
        Ok(vec![
            put,
            Command::Create {
                node: group,
                parent: self.parent.clone(),
                index: Some(self.index),
            },
            Command::Create {
                node: mask,
                parent: inside.clone(),
                index: None,
            },
            Command::Reparent {
                id: self.image.clone(),
                parent: inside,
                index: None,
            },
            update(image, placement(&inner(image))),
        ])
    }

    pub fn set_visible(&self, doc: &Document, visible: bool) -> Result<Vec<Command>, String> {
        self.validate(doc)?;
        let cutout = self.existing.as_ref().ok_or("Select a cutout")?;
        let patch = Patch::from_iter([("visible".into(), json!(visible))]);
        Ok(vec![update(&cutout.mask, patch)])
    }

    pub fn discard(&self, doc: &Document) -> Result<Vec<Command>, String> {
        self.validate(doc)?;
        let cutout = self.existing.as_ref().ok_or("Select a cutout")?;
        Ok(vec![
            Command::Reparent {
                id: self.image.clone(),
                parent: self.parent.clone(),
                index: Some(self.index),
            },
            update(&self.original, placement(&cutout.group)),
            Command::Delete {
                id: cutout.group.id.clone(),
            },
        ])
    }
}

fn update(node: &Node, patch: Patch) -> Command {
    Command::Update {
        id: node.id.clone(),
        patch,
    }
}

fn picture(node: &Node) -> Result<(String, ImageFit, Option<ImageCrop>), String> {
    if usize::from(node.fill.is_some()) + node.appearance.fills.len() > 1
        || node.stroke.is_some()
        || !node.appearance.stroke.paints.is_empty()
    {
        return Err(
            "This layer has multiple paints. Select a layer with only an image fill".into(),
        );
    }
    let paint = node.fills(node.width, node.height).pop().ok_or(SINGLE)?;
    match paint.source {
        Source::Image {
            asset,
            fit,
            crop,
            poster: None,
            ..
        } if paint.pattern.is_none() => Ok((asset, fit, crop)),
        Source::Image {
            poster: Some(_), ..
        } => Err(STILL.into()),
        _ => Err(SINGLE.into()),
    }
}

fn still(asset: &Asset) -> bool {
    let bytes = &asset.data;
    match asset.mime.as_str() {
        "image/jpeg" => true,
        "image/png" => still_png(bytes),
        "image/webp" => {
            bytes.get(12..16) != Some(b"VP8X") || bytes.get(20).is_some_and(|flags| flags & 2 == 0)
        }
        _ => false,
    }
}

fn still_png(bytes: &[u8]) -> bool {
    // APNG's animation control chunk must precede the first image data.
    let mut chunks = bytes.get(8..).unwrap_or_default();
    while let Some(header) = chunks.first_chunk::<8>() {
        let [a, b, c, d, ..] = *header;
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        let Some(next) = chunks.get(12..).and_then(|rest| rest.get(length..)) else {
            return false;
        };
        match &header[4..] {
            b"acTL" | b"IEND" => return false,
            b"IDAT" => return true,
            _ => chunks = next,
        }
    }
    false
}

fn wrapper(image: &Node) -> Node {
    Node {
        kind: Kind::Group,
        x: image.x,
        y: image.y,
        width: image.width,
        height: image.height,
        width_mode: image.width_mode,
        height_mode: image.height_mode,
        rotation: image.rotation,
        flip_x: image.flip_x,
        flip_y: image.flip_y,
        flow: image.flow,
        ..Node::default()
    }
}

fn inner(image: &Node) -> Node {
    Node {
        width: image.width,
        height: image.height,
        width_mode: Sizing::Fill,
        height_mode: Sizing::Fill,
        ..Node::default()
    }
}

fn placement(node: &Node) -> Patch {
    Patch::from_iter([
        ("x".into(), json!(node.x)),
        ("y".into(), json!(node.y)),
        ("width".into(), json!(node.width)),
        ("height".into(), json!(node.height)),
        ("rotation".into(), json!(node.rotation)),
        ("flip_x".into(), json!(node.flip_x)),
        ("flip_y".into(), json!(node.flip_y)),
        ("width_mode".into(), json!(node.width_mode)),
        ("height_mode".into(), json!(node.height_mode)),
        ("flow".into(), json!(node.flow)),
    ])
}

fn mask_node(id: String, image: &Node, paint: Paint) -> Node {
    Node {
        id,
        name: "Background mask".into(),
        appearance: Appearance {
            fills: vec![paint],
            mask: Some(MaskMode::Transparency),
            ..Appearance::default()
        },
        ..inner(image)
    }
}

// Never unwrap a hand-built mask stack, or delete edits made to the generated group.
fn intact<'a>(doc: &'a Document, group: &Node) -> Option<(&'a Node, &'a Node)> {
    let key = group.id.strip_prefix(GROUP)?;
    let [mask, image] = group.children.as_slice() else {
        return None;
    };
    let mask = doc.nodes.get(mask)?;
    let image = doc.nodes.get(image)?;
    let [paint] = mask.appearance.fills.as_slice() else {
        return None;
    };
    let Source::Image {
        asset,
        link: None,
        poster: None,
        ..
    } = &paint.source
    else {
        return None;
    };
    if mask.id.strip_prefix(MASK) != Some(key)
        || !asset.starts_with(PNG)
        || doc.assets.get(asset)?.mime != "image/png"
        || paint.pattern.is_some()
        || paint.mix() != Mix::default()
    {
        return None;
    }
    let outer = Node {
        id: group.id.clone(),
        name: group.name.clone(),
        locked: group.locked,
        page_id: group.page_id.clone(),
        children: group.children.clone(),
        ..wrapper(group)
    };
    let alpha = Node {
        name: mask.name.clone(),
        visible: mask.visible,
        locked: mask.locked,
        ..mask_node(mask.id.clone(), image, paint.clone())
    };
    (*group == outer && *mask == alpha && wrapper(image) == wrapper(&inner(image)))
        .then_some((mask, image))
}

fn used_elsewhere(doc: &Document, asset: &str, except: Option<&str>) -> bool {
    fn mentions(v: &Value, id: &str) -> bool {
        match v {
            Value::String(value) => value == id,
            Value::Object(map) => map.values().any(|v| mentions(v, id)),
            Value::Array(values) => values.iter().any(|v| mentions(v, id)),
            _ => false,
        }
    }
    fn uses(node: &Node, id: &str) -> bool {
        node.images().any(|image| image == id)
            || node
                .changes()
                .any(|patch| patch.values().any(|v| mentions(v, id)))
            || node
                .design
                .replacements
                .values()
                .flat_map(|r| r.nodes.values())
                .any(|n| uses(n, id))
    }
    doc.nodes
        .values()
        .any(|n| Some(n.id.as_str()) != except && uses(n, asset))
        || doc
            .design
            .recipes
            .values()
            .any(|r| r.images().iter().any(|id| id == asset))
}

/// Release only generated PNGs replaced or discarded in this transaction. Record::between
/// includes this removal in the same undo step as the layer edits.
pub(crate) fn release_masks(before: &Document, after: &mut Document, commands: &[Command]) {
    for command in commands {
        let group = match command {
            Command::Update { id, patch } if patch.contains_key("appearance") => id
                .strip_prefix(MASK)
                .and_then(|key| before.nodes.get(&format!("{GROUP}{key}"))),
            Command::Delete { id } if id.starts_with(GROUP) => before.nodes.get(id),
            _ => None,
        };
        let Some((mask, _)) = group.and_then(|g| intact(before, g)) else {
            continue;
        };
        if let Some(id) = mask.images().next()
            && before.assets.get(id) == after.assets.get(id)
            && !used_elsewhere(after, id, None)
        {
            after.assets.remove(id);
        }
    }
}
