//! `.effect` writes a shader fill or effect as code.

use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::commands::Words;
use crate::session::{Session, write_file};

const USAGE: &str =
    "Use .effect FILE.zip ID, .effect FILE.zip --preset NAME, or --check without a file";

pub fn export(session: &Session, words: &mut Words) -> Result<()> {
    let check = words.flag("--check");
    let replace = words.flag("--force");
    let mut request = json!({});
    for list in ["fill", "stroke", "effect"] {
        if let Some(number) = words.option(&format!("--{list}"))? {
            let number: usize = number
                .parse()
                .with_context(|| format!("--{list} needs a number, such as 2"))?;
            if !request["place"].is_null() {
                bail!("Choose one of --fill, --stroke and --effect");
            }
            request["place"] = json!({ "list": list, "number": number });
        }
    }
    if let Some(targets) = words.option("--for")? {
        request["targets"] = targets.split(',').map(|id| json!(id.trim())).collect();
    }
    let preset = words.option("--preset")?;
    let file = if check {
        None
    } else {
        Some(words.next().context(USAGE)?)
    };
    match preset {
        Some(preset) => request["preset"] = json!(preset),
        None => {
            request["node_id"] = json!(words.next().context(USAGE)?);
            request["page_id"] = json!(session.page);
        }
    }
    let path = file.as_deref().map(Path::new);
    let zip = path
        .and_then(Path::extension)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("zip"));
    request["output"] = json!(match path {
        None => "check",
        Some(_) if zip => "zip",
        Some(_) => "files",
    });
    let output = session.call("export_effect", request)?;
    if output["ok"] != true {
        let problems = strings(&output["problems"]);
        bail!(
            "This effect can't be exported as code. {}",
            problems.join(" ")
        );
    }
    match path {
        None => println!(
            "{} can be exported for {}",
            name(&output),
            strings(&output["targets"]).join(", ")
        ),
        Some(path) if zip => {
            let data = output["data"].as_str().context("the export is empty")?;
            let bytes = STANDARD.decode(data).context("the export is unreadable")?;
            write_file(path, &bytes, replace)?;
            println!(
                "Wrote {} ({} KB)",
                path.display(),
                bytes.len().div_ceil(1024)
            );
        }
        Some(folder) => {
            if !replace && folder.exists() {
                bail!(
                    "{} already exists. Add --force to write into it",
                    folder.display()
                );
            }
            let files = output["files"].as_array().context("the export is empty")?;
            for file in files {
                let path = file["path"].as_str().context("a file has no name")?;
                let text = file["text"].as_str().context("a file is empty")?;
                let path = folder.join(path);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .with_context(|| format!("could not create {}", parent.display()))?;
                }
                write_file(&path, text.as_bytes(), replace)?;
            }
            println!("Wrote {} files to {}", files.len(), folder.display());
        }
    }
    for warning in strings(&output["warnings"]) {
        println!("  {warning}");
    }
    Ok(())
}

fn name(output: &Value) -> &str {
    output["name"].as_str().unwrap_or("The effect")
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}
