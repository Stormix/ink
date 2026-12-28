//! `.compare` checks a layer against a screenshot of a running app and can write the comparison to
//! a folder, which **Compare with build** in Ink opens too.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::commands::Words;
use crate::session::{Session, write_file};

/// Of a screenshot file, as in the tool.
const MAX_BYTES: u64 = 24 * 1024 * 1024;
const NUMBERS: [(&str, &str); 5] = [
    ("--at", "at_ms"),
    ("--scale", "scale"),
    ("--left", "left"),
    ("--top", "top"),
    ("--tolerance", "tolerance"),
];
const REPORT: &str = "report.json";
/// Files of a comparison and the pictures in them.
const PICTURES: [(&str, &str); 4] = [
    ("design.png", "design"),
    ("app.png", "screenshot"),
    ("diff.png", "differences"),
    ("heatmap.png", "heatmap"),
];

pub fn run(session: &Session, words: &mut Words) -> Result<()> {
    let mut request = json!({ "page_id": session.page });
    for (flag, field) in NUMBERS {
        if let Some(text) = words.option(flag)? {
            let number: Value = serde_json::from_str(&text)
                .ok()
                .filter(Value::is_number)
                .with_context(|| format!("{flag} needs a number"))?;
            request[field] = number;
        }
    }
    if let Some(color) = words.option("--background")? {
        request["background"] = json!(color);
    }
    let mut ignore = Vec::new();
    while let Some(area) = words.option("--ignore")? {
        ignore.push(patch(&area)?);
    }
    request["ignore"] = json!(ignore);
    let folder = words.option("--out")?;
    let replace = words.flag("--force");
    let file = words.next().context("Use .compare SCREENSHOT ID")?;
    let id = words.next().context("Use .compare SCREENSHOT ID")?;
    request["node_id"] = json!(id);
    request["data"] = json!(STANDARD.encode(read(Path::new(&file))?));
    request["pictures"] = json!(folder.is_some());
    if let Some(folder) = &folder
        && !replace
    {
        let names = PICTURES.iter().map(|(name, _)| *name).chain([REPORT]);
        if let Some(taken) = names
            .map(|name| Path::new(folder).join(name))
            .find(|path| path.exists())
        {
            bail!(
                "{} already exists. Add --force to replace it",
                taken.display()
            );
        }
    }
    let output = session.call("compare_screenshot", request)?;
    describe(&output);
    if let Some(folder) = folder {
        let folder = Path::new(&folder);
        save(folder, &output, replace)?;
        println!("Wrote {}", folder.join(REPORT).display());
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .with_context(|| format!("could not read {}", path.display()))?;
    if bytes.len() as u64 > MAX_BYTES {
        bail!("{} is larger than 24 MiB", path.display());
    }
    Ok(bytes)
}

fn patch(text: &str) -> Result<Value> {
    let numbers: Vec<u32> = text
        .split(',')
        .map(|number| number.trim().parse())
        .collect::<Result<_, _>>()
        .unwrap_or_default();
    match numbers[..] {
        [x, y, width, height] => Ok(json!({ "x": x, "y": y, "width": width, "height": height })),
        _ => bail!("Write --ignore as X,Y,WIDTH,HEIGHT in screenshot pixels"),
    }
}

fn moment(output: &Value) -> String {
    match output["at_ms"].as_f64() {
        Some(ms) => format!("{ms} ms"),
        None => "at rest".into(),
    }
}

/// Where a region is and how much of it differs.
fn place(region: &Value) -> String {
    let area = &region["area"];
    format!(
        "{} pixels in {} × {} px at {}, {}, off by up to {}",
        region["different_pixels"],
        area["width"],
        area["height"],
        area["x"],
        area["y"],
        region["largest"]
    )
}

fn describe(output: &Value) {
    let metrics = &output["metrics"];
    println!(
        "{}  {} × {} px at {}×, {}",
        if output["matches"] == true {
            "Matches"
        } else {
            "Different"
        },
        output["width"],
        output["height"],
        output["scale"],
        moment(output)
    );
    println!(
        "  {} of {} pixels differ by more than {} ({:.4}%), {} differ at all, {} ignored",
        metrics["different_pixels"],
        metrics["compared_pixels"],
        output["tolerance"],
        metrics["different_percent"].as_f64().unwrap_or_default(),
        metrics["inexact_pixels"],
        metrics["ignored_pixels"]
    );
    println!(
        "  Largest difference {}, mean {:.4}, RMS {:.4}",
        metrics["largest"],
        metrics["mean"].as_f64().unwrap_or_default(),
        metrics["rms"].as_f64().unwrap_or_default()
    );
    for region in output["regions"].as_array().into_iter().flatten() {
        let name = region["name"].as_str().unwrap_or_default();
        println!("  {name}: {}", place(region));
    }
    if let Some(count) = output["regions_omitted"]
        .as_u64()
        .filter(|count| *count > 0)
    {
        println!("  and {count} more places");
    }
    for warning in output["warnings"].as_array().into_iter().flatten() {
        println!("  {}", warning.as_str().unwrap_or_default());
    }
}

fn save(folder: &Path, output: &Value, replace: bool) -> Result<()> {
    fs::create_dir_all(folder)
        .with_context(|| format!("could not make the folder {}", folder.display()))?;
    let captures = output["captures"].as_array().map_or(&[][..], Vec::as_slice);
    for (file, name) in PICTURES {
        let data = captures
            .iter()
            .find(|capture| capture["name"] == name)
            .and_then(|capture| capture["png"].as_str())
            .with_context(|| format!("the comparison has no {name} picture"))?;
        let bytes = STANDARD.decode(data).context("a picture is unreadable")?;
        write_file(&folder.join(file), &bytes, replace)?;
    }
    let report = serde_json::to_vec_pretty(&report(output))?;
    write_file(&folder.join(REPORT), &report, replace)
}

/// The fields **Compare with build** reads, and everything the tool said about the pixels.
fn report(output: &Value) -> Value {
    let regions = output["regions"].as_array().into_iter().flatten();
    let differences: Vec<_> = regions
        .map(|region| {
            json!({ "node": region["node_id"], "label": region["name"], "detail": place(region) })
        })
        .collect();
    let mut report = json!({
        "document": output["document_id"],
        "page": output["page_id"],
        "frame": output["node_id"],
        "revision": output["revision"],
        "theme": moment(output),
        "status": if output["matches"] == true { "pass" } else { "fail" },
        "raw": output["metrics"]["inexact_pixels"],
        "differences": differences,
    });
    for field in [
        "at_ms",
        "width",
        "height",
        "scale",
        "left",
        "top",
        "tolerance",
        "metrics",
        "regions",
        "regions_omitted",
        "warnings",
    ] {
        report[field] = output[field].clone();
    }
    report
}
