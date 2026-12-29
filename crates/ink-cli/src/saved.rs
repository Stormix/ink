//! Read-only commands. Git supplies its own temporary file name for each blob.

use std::{ffi::OsString, path::Path};

use anyhow::{Result, bail};
use ink_model::{Document, Node};
use serde::Serialize;
use serde_json::{Value, json, to_value};
use sha2::{Digest, Sha256};

pub fn output(command: &str, args: impl Iterator<Item = OsString>) -> Result<Vec<u8>> {
    let args: Vec<_> = args.collect();
    let path = match (command, args.as_slice()) {
        ("inspect", [path, flag]) if flag == "--json" => path,
        ("textconv", [path]) => path,
        ("inspect", _) => bail!("Usage: ink-cli inspect FILE --json"),
        _ => bail!("Usage: ink-cli textconv FILE"),
    };
    let document = ink_owner::read_saved(Path::new(path)).map_err(anyhow::Error::msg)?;
    if command == "textconv" {
        return textconv(&document);
    }
    let mut bytes = serde_json::to_vec(&json!({
        "id": document.id,
        "name": document.name,
        "version": document.version,
        "revision": document.revision,
        "pages": document.pages,
        "counts": {
            "pages": document.pages.len(),
            "slides": document.slides.len(),
            "roots": document.roots.len(),
            "nodes": document.nodes.len(),
            "assets": document.assets.len(),
            "fonts": document.fonts.len(),
        }
    }))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn record(out: &mut Vec<u8>, kind: &str, key: impl Serialize, value: impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *out, &(kind, key, value))?;
    out.push(b'\n');
    Ok(())
}

fn textconv(doc: &Document) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    record(&mut out, "document", &doc.id, &doc.name)?;
    let mut pages: Vec<_> = doc.pages.iter().collect();
    let order: Vec<_> = pages.iter().map(|page| &page.id).collect();
    record(&mut out, "pages", &doc.id, order)?;
    record(&mut out, "slides", &doc.id, &doc.slides)?;
    record(&mut out, "roots", &doc.id, &doc.roots)?;
    pages.sort_by_key(|page| &page.id);
    for page in pages {
        record(&mut out, "page", &page.id, &page.name)?;
    }

    let defaults = to_value(Node::default())?;
    for (id, node) in &doc.nodes {
        let mut fields = to_value(node)?;
        // Keep the layer easy to scan, even for files saved with every default present.
        fields.as_object_mut().unwrap().retain(|key, value| {
            key == "kind" || (key != "id" && key != "children" && defaults[key] != *value)
        });
        fields.sort_all_objects();
        protect_sources(&mut fields)?;
        record(&mut out, "node", id, fields)?;
        if !node.children.is_empty() {
            record(&mut out, "children", id, &node.children)?;
        }
    }

    let mut design = to_value(&doc.design)?;
    design.sort_all_objects();
    for (section, values) in design.as_object_mut().unwrap() {
        if section == "light" {
            record(&mut out, section, &doc.id, values)?;
            continue;
        }
        for (id, value) in values.as_object_mut().unwrap() {
            if section == "libraries" {
                let library = value.as_object_mut().unwrap();
                library.remove("source");
                library.remove("revision");
            }
            if section == "motion_styles" && doc.design.motion_styles[id].known().is_none() {
                *value = digest(value)?;
            } else {
                protect_sources(value)?;
            }
            record(&mut out, section, id, value)?;
        }
    }
    let mut fonts: Vec<_> = doc.fonts.iter().collect();
    fonts.sort_by_key(|face| (&face.asset, face.index));
    for face in fonts {
        let mut fields = to_value(face)?;
        fields.as_object_mut().unwrap().remove("file");
        record(&mut out, "font", (&face.asset, face.index), fields)?;
    }
    for (id, asset) in &doc.assets {
        let digest = format!("{:x}", Sha256::digest(&asset.data));
        record(
            &mut out,
            "asset",
            id,
            json!({"mime": asset.mime, "sha256": digest}),
        )?;
    }
    Ok(out)
}

fn digest(value: &Value) -> Result<Value> {
    let hash = Sha256::digest(serde_json::to_vec(value)?);
    Ok(json!({"sha256": format!("{hash:x}")}))
}

// Overrides, replacement trees and styles can all contain links or opaque imported data.
// A digest shows changes to code and open-ended payloads without printing paths or embedded images.
fn protect_sources(value: &mut Value) -> Result<()> {
    match value {
        Value::Array(values) => {
            for item in values {
                protect_sources(item)?;
            }
        }
        Value::Object(fields) => {
            if fields.get("type").and_then(Value::as_str) == Some("file") {
                fields.remove("path");
            }
            for (key, item) in fields {
                match (key.as_str(), item) {
                    // A layer ID or variable named "script" is still an ordinary key.
                    (
                        "overrides" | "nodes" | "replacements" | "bindings",
                        Value::Object(entries),
                    ) => {
                        for entry in entries.values_mut() {
                            protect_sources(entry)?;
                        }
                    }
                    (
                        "script" | "pen" | "linked_code" | "prototype" | "interactions" | "motion",
                        source,
                    ) if !source.is_null() => {
                        *source = digest(source)?;
                    }
                    (_, value) => protect_sources(value)?,
                }
            }
        }
        _ => {}
    }
    Ok(())
}
