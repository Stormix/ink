use super::*;
use std::collections::HashSet;

fn identifier(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.contains('/') && !id.contains(char::is_control)
}
fn color(s: &str) -> bool {
    s.starts_with('#') && matches!(s.len(), 7 | 9) && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
}
fn coord(v: f32) -> bool {
    v.abs() <= 10_000_000.0
}
fn length(v: f32) -> bool {
    coord(v) && v >= 0.
}
impl Point {
    pub fn is_valid(self) -> bool {
        coord(self.x) && coord(self.y)
    }
}
fn gradient(stops: &[Stop]) -> bool {
    (2..=1024).contains(&stops.len())
        && stops
            .iter()
            .all(|s| color(&s.color) && (0.0..=1.0).contains(&s.offset))
        && stops.windows(2).all(|p| p[0].offset <= p[1].offset)
}

impl Node {
    pub fn patched(&self, patch: &Patch) -> Result<Self, String> {
        let mut value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let object = value.as_object_mut().ok_or("invalid node")?;
        for key in patch.keys() {
            if matches!(
                key.as_str(),
                "id" | "page_id" | "children" | "master" | "component" | "overrides" | "kind"
            ) || (key != "export_settings" && !object.contains_key(key))
            {
                return Err(format!("cannot update property {key}"));
            }
        }
        let design = patch
            .get("design")
            .map(|v| design::merge_design(&object["design"], v))
            .transpose()?;
        merge_patch(object, patch);
        if let Some(merged) = design {
            object.insert("design".into(), merged);
        }
        let mut node: Node = serde_json::from_value(value)
            .map_err(|e| format!("invalid patch on {}: {e}", self.id))?;
        if node.text != self.text {
            let said = |key| patch.get("typography").is_some_and(|kind| kind.get(key).is_some());
            let mut kind = self.typography.clone();
            kind.follow(&self.text, &node.text);
            if !said("spans") {
                node.typography.spans = kind.spans;
            }
            if !said("lists") {
                node.typography.lists = kind.lists;
            }
        }
        node.normalize_colors();
        Ok(node)
    }

    pub(crate) fn check(&self, doc: &Document) -> Result<(), String> {
        for id in self.images() {
            if doc.assets.get(id).is_none_or(|a| is_font_mime(&a.mime)) {
                return Err(format!("invalid image {id} on {}", self.id));
            }
            let is_model = doc.assets.get(id).is_some_and(|a| a.mime == MODEL_MIME);
            if is_model != self.appearance.models().any(|model| model.asset == *id) {
                return Err(format!(
                    "{id} on {} has to be a GLB model in a model paint, and nowhere else",
                    self.id
                ));
            }
        }
        for id in self.appearance.stills() {
            if doc.assets.get(id).is_some_and(|a| is_video_mime(&a.mime)) {
                return Err(format!(
                    "{id} on {} is a video where only a still image works",
                    self.id
                ));
            }
        }
        self.check_values()
    }

    /// `check` for everything but whether the document has the images.
    pub(crate) fn check_values(&self) -> Result<(), String> {
        self.design.validate()?;
        self.appearance.validate()?;
        self.flow.validate()?;
        if self.export_settings.len() > MAX_EXPORT_SETTINGS {
            return Err(format!(
                "A layer can have up to {MAX_EXPORT_SETTINGS} export settings"
            ));
        }
        for setting in &self.export_settings {
            setting.validate()?;
        }
        self.layout.validate()?;
        if self.layout.tracks.is_some() && self.design.bindings.contains_key("layout.min_column") {
            return Err("custom columns cannot have a minimum column width binding".into());
        }
        self.shape.validate()?;
        self.typography.validate()?;
        if let Some(script) = &self.script {
            script.validate()?;
        }
        if self.view_box.is_some_and(|r| {
            !coord(r.x)
                || !coord(r.y)
                || !length(r.width)
                || !length(r.height)
                || r.width == 0.
                || r.height == 0.
        }) {
            return Err(format!("invalid viewBox on {}", self.id));
        }
        if ![self.width, self.height, self.radius]
            .into_iter()
            .all(length)
            || ![self.x, self.y, self.rotation, self.layout.gap]
                .into_iter()
                .all(coord)
            || !self.layout.padding.into_iter().all(length)
            || !(0.0..=1.0).contains(&self.opacity)
            || !(0.1..=4096.).contains(&self.font_size)
            || !(1..=1000).contains(&self.font_weight)
        {
            return Err(format!("invalid dimensions, layout or type on {}", self.id));
        }
        let fill_ok = match &self.fill {
            None => true,
            Some(Fill::Solid { color: c }) => color(c),
            Some(Fill::Linear { angle, stops }) => coord(*angle) && gradient(stops),
            Some(Fill::Radial {
                center,
                radius,
                stops,
            }) => center.is_valid() && length(*radius) && *radius > 0. && gradient(stops),
            Some(Fill::Image { .. }) => true,
        };
        if !fill_ok
            || self
                .stroke
                .as_ref()
                .is_some_and(|s| !color(&s.color) || !length(s.width))
            || self.shadow.as_ref().is_some_and(|s| {
                !color(&s.color)
                    || !coord(s.x)
                    || !coord(s.y)
                    || !length(s.blur)
                    || !coord(s.spread)
            })
        {
            return Err(format!("invalid paint on {}", self.id));
        }
        for a in self.path.contours.iter().flat_map(|c| &c.anchors) {
            if !a.position.is_valid()
                || !a.incoming.is_none_or(Point::is_valid)
                || !a.outgoing.is_none_or(Point::is_valid)
            {
                return Err(format!("invalid path coordinate on {}", self.id));
            }
        }
        Ok(())
    }
}

impl Document {
    pub fn validate(&self) -> Result<(), String> {
        validate_comments(self)?;
        validate_fonts(&self.fonts, &self.assets)?;
        self.design.validate()?;
        self.check_recipes()?;
        if !matches!(self.version, 1 | 2) {
            return Err(format!("unsupported Ink version {}", self.version));
        }
        if !identifier(&self.id) || self.revision == u64::MAX {
            return Err("invalid document identity or revision".into());
        }
        let mut pages = HashSet::new();
        if self.pages.is_empty()
            || self.pages.len() > 4096
            || self.pages.iter().any(|page| {
                !identifier(&page.id)
                    || page.name.trim().is_empty()
                    || page.name.len() > 4096
                    || !pages.insert(page.id.as_str())
            })
        {
            return Err("a document needs 1–4096 named pages with unique IDs".into());
        }
        if self
            .roots
            .iter()
            .filter_map(|id| self.nodes.get(id))
            .any(|root| !pages.contains(root.page_id.as_str()))
        {
            return Err("root layer refers to an unknown page".into());
        }
        let mut slides = HashSet::new();
        if self.slides.iter().any(|id| {
            !slides.insert(id)
                || self
                    .nodes
                    .get(id)
                    .is_none_or(|node| node.kind != Kind::Frame)
        }) {
            return Err("slides must refer to distinct frames".into());
        }
        let mut bytes = 0;
        for (id, a) in &self.assets {
            bytes += a.data.len();
            if !identifier(id) || bytes > MAX_ASSET_BYTES {
                return Err("invalid asset ID or asset budget exceeded".into());
            }
            let raw = &a.data;
            let ok = match a.mime.as_str() {
                "image/png" => raw.starts_with(b"\x89PNG\r\n\x1a\n"),
                "image/jpeg" => raw.starts_with(&[255, 216, 255]),
                "image/webp" => raw.starts_with(b"RIFF") && raw.get(8..12) == Some(b"WEBP"),
                MODEL_MIME => raw.starts_with(b"glTF\x02\0\0\0"),
                mime if is_font_mime(mime) => font_mime(raw) == Some(mime),
                mime if is_video_mime(mime) => video_mime(raw) == Some(mime),
                _ => false,
            };
            if !ok {
                return Err(format!("unsupported or mismatched file format for {id}"));
            }
        }
        let mut seen = HashSet::new();
        let mut stack: Vec<_> = self.roots.iter().map(|id| (id, 0)).collect();
        let mut resolves = !self.design.variables.is_empty() || !self.design.styles.is_empty();
        while let Some((id, depth)) = stack.pop() {
            if depth > 96 || seen.len() >= 100_000 {
                return Err("document exceeds hierarchy limits".into());
            }
            if !seen.insert(id) {
                return Err(format!("cycle or multiple parents at {id}"));
            }
            let node = self
                .nodes
                .get(id)
                .ok_or_else(|| format!("missing layer {id}"))?;
            if !identifier(id) || id != &node.id {
                return Err(format!("invalid layer id {id}"));
            }
            if !node.children.is_empty() && !matches!(node.kind, Kind::Frame | Kind::Group) {
                return Err(format!("only frames and groups can have children: {id}"));
            }
            resolves |= !node.design.bindings.is_empty() || !node.design.styles.is_empty();
            resolves |= node.design.follows_motion_style();
            if node.kind == Kind::Instance {
                resolves = true;
                if !node.children.is_empty() || node.master.is_none() {
                    return Err(format!("invalid instance {id}"));
                }
            } else if node.master.is_some() || !node.overrides.is_empty() {
                return Err(format!(
                    "only instances may have a master or overrides: {id}"
                ));
            }
            self.check_boolean(node)?;
            node.check(self)?;
            stack.extend(node.children.iter().map(|id| (id, depth + 1)));
        }
        if seen.len() != self.nodes.len() {
            return Err("unreachable layers in document".into());
        }
        if resolves {
            self.expand_nodes()?;
        }
        Ok(())
    }
}
