//! `.check`: contrast, flashing and reduced motion of layers over time.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::commands::Words;
use crate::film::Timing;
use crate::session::Session;

const CHECKS: [(&str, &str); 3] = [
    ("contrast", "contrast"),
    ("flashing", "flashing"),
    ("motion", "reduced_motion"),
];

pub fn run(session: &Session, words: &mut Words) -> Result<()> {
    let is_json = words.flag("--json");
    let mut request = json!({ "page_id": session.page });
    if let Some(only) = words.option("--only")? {
        let named = only.split(',').map(|name| -> Result<&str> {
            let known = CHECKS.iter().find(|(short, _)| *short == name.trim());
            let (_, check) = known
                .with_context(|| format!("“{name}” is not one of contrast, flashing and motion"))?;
            Ok(*check)
        });
        request["checks"] = json!(named.collect::<Result<Vec<_>>>()?);
    }
    if let Some(level) = words.option("--level")? {
        request["level"] = json!(level.to_lowercase());
    }
    if let Some(moments) = words.option("--at")? {
        let moments = moments.split(',').map(|ms| {
            let ms = ms.trim().parse::<f64>().ok().filter(|ms| ms.is_finite());
            ms.context("--at needs milliseconds with commas between them, such as 0,500,1200")
        });
        request["at_ms"] = json!(moments.collect::<Result<Vec<_>>>()?);
    }
    if let Some(color) = words.option("--background")? {
        request["background"] = json!(color);
    }
    Timing::read(words)?.write(&mut request);
    let mut ids = Vec::new();
    while let Some(id) = words.next() {
        if id.starts_with("--") {
            bail!("There is no option {id}. Type .help for the usage");
        }
        ids.push(id);
    }
    if !ids.is_empty() {
        request["node_ids"] = json!(ids);
    }
    let output = session.call("check_motion", request)?;
    if is_json {
        println!("{output:#}");
    } else {
        tell(&output);
    }
    Ok(())
}

fn tell(output: &Value) {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let seconds = |value: &Value| value.as_f64().unwrap_or_default() / 1000.;
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let findings = list(&output["findings"]);
    if findings.is_empty() {
        println!("Nothing found in the moments Ink looked at");
    }
    for found in &findings {
        let mark = if found["severity"] == "warning" {
            "!"
        } else {
            "-"
        };
        println!(
            "{mark} {:>7.2} s  {}",
            seconds(&found["worst_ms"]),
            text(&found["title"])
        );
        println!("             {}", text(&found["detail"]));
        println!("             {}", text(&found["advice"]));
        let layers: Vec<_> = list(&found["layers"])
            .iter()
            .map(|layer| format!("{} ({})", text(&layer["name"]), text(&layer["id"])))
            .collect();
        if !layers.is_empty() {
            println!("             Layers: {}", layers.join(", "));
        }
    }
    let looked = &output["looked_at"];
    println!(
        "Looked from {:.2} to {:.2} s: {} texts at {} moments, and {} pictures for flashing",
        seconds(&looked["start_ms"]),
        seconds(&looked["end_ms"]),
        looked["texts"],
        list(&looked["contrast_at_ms"]).len(),
        looked["flash_frames"],
    );
    let skipped = list(&output["not_checked"]);
    if !skipped.is_empty() {
        println!("Not checked:");
        for what in &skipped {
            println!("  {}", text(what));
        }
    }
    println!("{}", text(&output["about"]));
}
