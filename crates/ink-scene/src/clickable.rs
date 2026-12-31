//! A prototype as one HTML file that works in a browser.
//!
//! Layout happens here and never in the browser. Whatever can look different, such as an instance
//! with variants or a layer with states, is written once for every look, in the same place, and
//! `player.js` shows one of them.

mod found;
mod page;

use crate::{Scene, play, text::Fonts};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use found::Found;
use ink_model::{Action, Document, Node, Sizing};
use page::Pages;
use serde_json::{Value, json};
use std::fmt::Write;

const MOST_SCREENS: usize = 200;
const MOST_BYTES: usize = 100 * 1024 * 1024;

const PLAYER: &str = include_str!("clickable/player.js");
/// Nothing in the file may load anything, whatever the design holds.
const POLICY: &str = "default-src 'none'; img-src data: blob:; font-src data:; \
                      style-src 'unsafe-inline'; script-src 'unsafe-inline'";
/// Chrome drops a CSS variable that holds more than 2 MB, so each one gets a short address instead.
const PICTURES: &str = "\
{
  const list = document.getElementById('ink-pictures');
  for (const [name, source] of Object.entries(JSON.parse(list.textContent))) {
    const [type, data] = source.slice(5).split(';base64,');
    const bytes = Uint8Array.from(atob(data), (letter) => letter.charCodeAt(0));
    const address = URL.createObjectURL(new Blob([bytes], { type }));
    document.documentElement.style.setProperty(name, `url(\"${address}\")`);
  }
  list.remove();
}
";
const STYLE: &str = "html,body{margin:0}[hidden]{display:none!important}";

pub struct Clickable {
    pub html: String,
    /// What works differently in the file, or not at all.
    pub warnings: Vec<String>,
}

/// Writes a frame and every screen it can lead to.
pub fn clickable(document: &Document, scene: &Scene, start: &str) -> Result<Clickable, String> {
    // Looks sit in looks, so the depth of the scene says little.
    crate::with_stack(usize::MAX, || write(document, scene, start))
}

fn write(document: &Document, scene: &Scene, start: &str) -> Result<Clickable, String> {
    if !play::shows(scene, start) {
        return Err(format!("{start} is not a frame that can be played"));
    }
    let mut warnings = vec![];
    let screens = collect(document, scene, start, &mut warnings)?;
    let mut pages = Pages::new(document, scene, warnings);
    let mut body = String::new();
    let mut list = vec![];
    for (id, found) in screens {
        let (section, size, scroll) = pages.screen(&id, found)?;
        body.push_str(&section);
        if body.len() > MOST_BYTES {
            return Err(too_large());
        }
        let node = document.nodes.get(&id);
        list.push(json!({
            "id": id,
            "width": size[0],
            "height": size[1],
            "name": node.map(|node| node.name.as_str()),
            "scroll": scroll,
            "fold": node.and_then(|node| node.design.fold()),
        }));
    }
    // Layers that never show stay out of the file, also by name.
    let Pages {
        written, layers, ..
    } = &mut pages;
    layers.retain(|id, _| written.contains(id));
    let (values, roots) = values(document, &mut pages);
    let data = json!({
        "start": start,
        "screens": list,
        "layers": pages.layers,
        "values": values,
        "roots": roots,
    });
    let fonts = fonts(document, &mut pages);
    let title = document.nodes.get(start).map_or("", |node| &node.name);
    let html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <base target=\"_blank\">\n<title>{}</title>\n<style>{STYLE}{fonts}</style>\n\
         </head>\n<body>\n{body}\n{}\
         <script type=\"application/json\" id=\"ink-data\">{}</script>\n\
         <script>\n{PLAYER}</script>\n</body>\n</html>\n",
        crate::svg::escape(title),
        pictures(document, scene, &body),
        script(&data),
    );
    if html.len() > MOST_BYTES {
        return Err(too_large());
    }
    Ok(Clickable {
        html,
        warnings: pages.warnings,
    })
}

fn too_large() -> String {
    format!(
        "The file would be larger than {} MB. Use smaller images or start from a frame that leads \
         to fewer screens",
        MOST_BYTES / 1024 / 1024
    )
}

/// Visits known actions on layers that can appear on one screen. Includes both branches of
/// conditions and every reachable variant. An action can occur in more than one look.
pub fn visit_prototype_actions(
    document: &Document,
    screen: &str,
    visit: impl FnMut(&Node, &str, &Action),
) -> Result<(), String> {
    Found::on(document, screen, visit).map(drop)
}

#[derive(PartialEq)]
struct Lead {
    to: String,
    from: String,
    on_top: bool,
}

/// The screens that can show, from the start on, with what can look different on each.
fn collect(
    document: &Document,
    scene: &Scene,
    start: &str,
    warnings: &mut Vec<String>,
) -> Result<Vec<(String, Found)>, String> {
    let mut known = vec![start.to_owned()];
    let mut screens = vec![];
    while let Some(id) = known.get(screens.len()).cloned() {
        let mut leads = vec![];
        let found = Found::on(document, &id, |node, _, action| {
            if let Some(to) = action.to()
                && !matches!(action, Action::Change { .. })
            {
                let lead = Lead {
                    to: to.into(),
                    from: found::name(node).into(),
                    on_top: !matches!(action, Action::Go { .. }),
                };
                if !leads.contains(&lead) {
                    leads.push(lead);
                }
            }
        })?;
        for lead in &leads {
            if !play::shows(scene, &lead.to) {
                add(
                    warnings,
                    format!("{}: it leads to a screen that is gone or hidden", lead.from),
                );
                continue;
            }
            let fills = document.nodes.get(&lead.to).is_some_and(|node| {
                [node.width_mode, node.height_mode].contains(&Sizing::Fill) && lead.on_top
            });
            if fills {
                let name = &document.nodes[&lead.to].name;
                add(
                    warnings,
                    format!("{name}: it keeps its size instead of filling the screen"),
                );
            }
            if !known.contains(&lead.to) {
                known.push(lead.to.clone());
            }
        }
        if known.len() > MOST_SCREENS {
            return Err(format!(
                "This leads to more than {MOST_SCREENS} screens. Start from a frame that leads to \
                 fewer"
            ));
        }
        screens.push((id, found));
    }
    Ok(screens)
}

fn add(warnings: &mut Vec<String>, warning: String) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

/// JSON that can't end the script element it is in.
fn script(data: &Value) -> String {
    data.to_string().replace('<', "\\u003c")
}

/// What values are at first, and the layers whose values every screen can use, in the order they
/// are looked through. Those can be on screens that nothing leads to, which otherwise stay out of
/// the file.
fn values(document: &Document, pages: &mut Pages) -> (Value, Vec<String>) {
    pages.values.retain(|id, _| pages.written.contains(id));
    let mut roots = vec![];
    for id in &document.roots {
        let Some(node) = document.nodes.get(id).filter(|node| !node.component) else {
            continue;
        };
        let mut own = node.design.values();
        own.retain(|name, _| pages.used.contains(name));
        if !own.is_empty() {
            pages.values.entry(id.clone()).or_insert(own);
            roots.push(id.clone());
        }
    }
    (json!(pages.values), roots)
}

/// The images that the markup uses as backgrounds, each one once.
fn pictures(document: &Document, scene: &Scene, body: &str) -> String {
    let mut sources = serde_json::Map::new();
    for asset in document.assets.keys() {
        let Some(name) = page::image_name(document, asset) else {
            continue;
        };
        if body.contains(&format!("var({name})"))
            && let Some(source) = crate::svg::image_source(document, scene, asset)
        {
            sources.insert(name, source.into());
        }
    }
    if sources.is_empty() {
        return String::new();
    }
    format!(
        "<script type=\"application/json\" id=\"ink-pictures\">{}</script>\n\
         <script>\n{PICTURES}</script>\n",
        script(&sources.into()),
    )
}

/// The attached fonts that the text uses.
fn fonts(document: &Document, pages: &mut Pages) -> String {
    let mut css = String::new();
    let mut absent = vec![];
    let known = Fonts::of(document);
    for family in &pages.families {
        // One face of a collection can't be named in CSS.
        let is_single = |asset: &str| {
            let files = document.fonts.iter().filter(|font| font.asset == asset);
            files.count() == 1
        };
        let mut attached = false;
        for font in document.fonts.iter().filter(|font| font.family == *family) {
            let Some(asset) = document.assets.get(&font.asset) else {
                continue;
            };
            if !is_single(&font.asset) {
                continue;
            }
            attached = true;
            let faces = known.faces(family);
            let is_variable = faces.iter().any(|face| face.variable);
            let weight = if is_variable {
                "1 1000".into()
            } else {
                font.weight.to_string()
            };
            let style = if font.italic { "italic" } else { "normal" };
            let name: String = family
                .chars()
                .filter(|c| !matches!(c, '\\' | '\'' | '<') && !c.is_control())
                .collect();
            let _ = write!(
                css,
                "@font-face{{font-family:'{name}';font-weight:{weight};font-style:{style};\
                 src:url(\"data:{};base64,{}\")}}",
                crate::svg::escape(&asset.mime),
                STANDARD.encode(&asset.data),
            );
        }
        if !attached && !GENERIC.contains(&family.to_lowercase().as_str()) {
            absent.push(family.as_str());
        }
    }
    if !absent.is_empty() {
        let absent = absent.join(", ");
        pages.warnings.push(format!(
            "Text looks different on a computer without these fonts: {absent}"
        ));
    }
    css
}

/// Families that every browser has something for.
const GENERIC: &[&str] = &[
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "system-ui",
];
