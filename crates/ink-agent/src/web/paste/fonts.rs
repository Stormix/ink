use std::collections::{BTreeMap, BTreeSet};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{Document, families};
use ink_scene::text::{FontSource, Fonts, MAX_FONT_BYTES};
use serde_json::{Value, json};

use super::{Page, Session, failed};
use crate::{web::snapshot::Snapshot, wire::Fault};

#[derive(Default)]
pub(in crate::web) struct Loaded {
    pub document: Document,
    faces: BTreeMap<String, Vec<FontSource>>,
    pub runs: Vec<Value>,
}

// Called only after render has installed the offline shell and rebuilt the static fragment.
pub(super) async fn load(
    session: &Session,
    page: &Page,
    destination: Option<&Document>,
    lists: &Value,
) -> Result<Loaded, Fault> {
    let mut loaded = Loaded::default();
    let wanted: BTreeSet<_> = lists
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .flat_map(families)
        .map(str::to_lowercase)
        .collect();
    let mut remaining = MAX_FONT_BYTES;
    if let Some(doc) = destination {
        for font in &doc.fonts {
            let key = font.family.to_lowercase();
            if !wanted.contains(&key) {
                continue;
            }
            let faces = loaded.faces.entry(key).or_default();
            let Some(asset) = doc.assets.get(&font.asset) else {
                continue;
            };
            if font.index != 0
                || font.validate(&doc.assets).is_err()
                || ink_model::font_mime(&asset.data) != Some(asset.mime.as_str())
            {
                continue;
            }
            remaining = remaining.checked_sub(asset.data.len()).ok_or_else(|| {
                failed("The fonts for this preview exceed 64 MiB. Paste a smaller section.")
            })?;
            let Some(source) = FontSource::single(&asset.data) else {
                continue;
            };
            let [low, high] = source.weights;
            let weight = if low == high {
                low.to_string()
            } else {
                format!("{low} {high}")
            };
            let style = if source.italic { "italic" } else { "normal" };
            let args = json!([font.family, weight, style]);
            session
                .run(page, &format!("inkFonts.start({})", asset.data.len()))
                .await?;
            const CHUNK: usize = 512 * 1024;
            for (index, bytes) in asset.data.chunks(CHUNK).enumerate() {
                let offset = index * CHUNK;
                let data = STANDARD.encode(bytes);
                session
                    .run(page, &format!("inkFonts.append({offset},'{data}')"))
                    .await?;
            }
            if session
                .run(page, &format!("inkFonts.load(...{args})"))
                .await?
                == true
            {
                faces.push(source);
                loaded
                    .document
                    .assets
                    .insert(font.asset.clone(), asset.clone());
                loaded.document.fonts.push(font.clone());
            }
        }
    }
    session.run(page, "inkFonts.ready()").await?;
    Ok(loaded)
}

impl Loaded {
    pub(in crate::web) async fn measure(
        &mut self,
        session: &Session,
        snapshot: &Snapshot,
        missing: &mut BTreeSet<String>,
        notes: &mut BTreeSet<String>,
    ) -> Result<(), Fault> {
        // A parent includes descendants, and another text with the same style may use
        // different fallback glyphs. Ask Chromium about each laid-out text node.
        let texts: Vec<_> = snapshot
            .boxes
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.text && item.lines.iter().any(|line| !line.text.trim().is_empty())
            })
            .map(|(index, _)| index)
            .collect();
        if texts.is_empty() {
            return Ok(());
        }
        session.send("DOM.enable", json!({})).await?;
        session.send("CSS.enable", json!({})).await?;
        session.send("DOM.getDocument", json!({"depth": 0})).await?;
        for chunk in texts.chunks(64) {
            let ids: Vec<_> = chunk.iter().map(|&at| snapshot.backend(at)).collect();
            let nodes = session
                .send(
                    "DOM.pushNodesByBackendIdsToFrontend",
                    json!({"backendNodeIds": ids}),
                )
                .await?;
            let replies: Vec<_> = chunk
                .iter()
                .enumerate()
                .map(|(index, &at)| {
                    let request = session.begin(
                        "CSS.getPlatformFontsForNode",
                        json!({"nodeId": nodes["nodeIds"][index]}),
                    );
                    (at, request)
                })
                .collect();
            for (at, reply) in replies {
                self.record(
                    snapshot,
                    at,
                    &reply.await.unwrap_or_default(),
                    missing,
                    notes,
                );
            }
        }
        let _ = session.send("CSS.disable", json!({})).await;
        let _ = session.send("DOM.disable", json!({})).await;
        Ok(())
    }

    fn record(
        &mut self,
        snapshot: &Snapshot,
        at: usize,
        used: &Value,
        missing: &mut BTreeSet<String>,
        notes: &mut BTreeSet<String>,
    ) {
        let list = snapshot.style(at, "font-family");
        let weight = snapshot
            .style(at, "font-weight")
            .parse::<f32>()
            .unwrap_or(400.)
            .round() as u16;
        let style = snapshot.style(at, "font-style");
        let lines = snapshot.boxes[at].lines.len();
        let Some(first) = families(list).next() else {
            return;
        };
        let measured = used["fonts"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let requested = self.faces.get(&first.to_lowercase());
        let italic = style != "normal";
        let installed = Fonts::system();
        let available = requested.is_some() || installed.has(first);
        let system = if requested.is_none() && available {
            installed.faces(first)
        } else {
            Vec::new()
        };
        let fits = |face: &FontSource| {
            face.italic == italic && (face.weights[0]..=face.weights[1]).contains(&weight)
        };
        let covered = match requested {
            Some(faces) => faces.iter().any(fits),
            // Generic CSS families have no face list of their own.
            None => {
                system.is_empty()
                    || system.iter().any(|face| {
                        face.italic == italic && (face.variable || face.weight == weight)
                    })
            }
        };
        let mut fallback = !available || !covered || measured.is_empty();
        if measured.is_empty() {
            notes.insert(format!(
                "Chromium couldn’t verify which font drew {first} {weight}."
            ));
        }
        if !covered {
            notes.insert(format!(
                "Add {first} {weight} {style} to the document and preview again."
            ));
        }
        for actual in measured {
            let name = actual["familyName"].as_str().unwrap_or_default();
            let matches = match requested {
                Some(faces) => {
                    actual["isCustomFont"] == true
                        && faces.iter().any(|face| {
                            face.family.eq_ignore_ascii_case(name)
                                && (!covered || fits(face))
                                && face
                                    .postscript
                                    .as_deref()
                                    .is_none_or(|ps| actual["postScriptName"] == ps)
                        })
                }
                None => available && (system.is_empty() || name.eq_ignore_ascii_case(first)),
            };
            if !matches {
                notes.insert(format!(
                    "Chromium used {name} for some characters in {first} {weight} {style}."
                ));
                fallback = true;
            }
        }
        if fallback {
            missing.insert(first.to_owned());
        }
        self.runs.push(json!({
            "family": first, "weight": weight, "style": style,
            "lines": lines, "fonts": measured, "fallback": fallback,
        }));
    }
}
