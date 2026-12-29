//! `.compare` checks a layer against a screenshot of a running app and can write the comparison to
//! a folder, which **Compare with build** in Ink opens too.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_review::handoff::report::{self, MAX_PICTURE_PIXELS, MAX_SCREENSHOT_BYTES, Report, Status};
use serde_json::{Value, json};

use crate::commands::Words;
use crate::session::{Session, write_file};

const NUMBERS: [(&str, &str); 5] = [
    ("--at", "at_ms"),
    ("--scale", "scale"),
    ("--left", "left"),
    ("--top", "top"),
    ("--tolerance", "tolerance"),
];
const ORIGINAL: &str = "screenshot.bin";
const REPORT: &str = "report.json";
/// Files of a comparison and the pictures in them.
const PICTURES: [(&str, &str); 4] = [
    ("design.png", "design"),
    ("app.png", "screenshot"),
    ("diff.png", "differences"),
    ("heatmap.png", "heatmap"),
];

pub fn run(session: Option<&Session>, words: &mut Words) -> Result<()> {
    let handoff = words.option("--handoff")?;
    let folder = words.option("--out")?;
    let folder = folder.as_deref().map(Path::new);
    let replace = words.flag("--force");
    if let Some(folder) = folder {
        if handoff.is_none() && folder.join(ORIGINAL).symlink_metadata().is_ok() {
            bail!("This folder contains the original screenshot from a handoff. Save the live comparison in another folder");
        }
        let names = PICTURES
            .iter()
            .map(|(name, _)| *name)
            .chain([REPORT])
            .chain(handoff.is_some().then_some(ORIGINAL));
        for name in names {
            let path = folder.join(name);
            if let Ok(meta) = path.symlink_metadata() {
                if !meta.is_file() {
                    bail!(
                        "Choose another folder. {} isn’t a regular file",
                        path.display()
                    );
                }
                if !replace {
                    bail!(
                        "{} already exists. Add --force to replace it",
                        path.display()
                    );
                }
            }
        }
    }

    let report = match handoff {
        Some(dir) => frozen(Path::new(&dir), words, folder, replace)?,
        None => live(
            session.context("Use .compare --handoff DIR SCREENSHOT")?,
            words,
            folder,
            replace,
        )?,
    };
    describe(&report);
    if let Some(folder) = folder {
        println!("Wrote {}", folder.join(REPORT).display());
    }
    Ok(())
}

fn frozen(dir: &Path, words: &mut Words, folder: Option<&Path>, replace: bool) -> Result<Report> {
    let file = words
        .next()
        .context("Use .compare --handoff DIR SCREENSHOT")?;
    words
        .finish()
        .context("A handoff uses the settings saved with the frame")?;
    let (target, png) = ink_owner::ready::read_folder(dir)?;
    let screenshot = read(Path::new(&file))?;
    let made = report::compare(&target, &png, &screenshot).map_err(anyhow::Error::msg)?;
    let report = Report::frozen(&target, &made);
    if let Some(folder) = folder {
        save(folder, &report, Some(&screenshot), replace, |name| {
            let heatmap;
            let rgba = match name {
                "design" => &made.design,
                "screenshot" => &made.app,
                "differences" => &made.heat,
                "heatmap" => {
                    heatmap = made.heatmap();
                    &heatmap
                }
                _ => bail!("Unknown comparison picture {name}"),
            };
            made.png(rgba).map_err(anyhow::Error::msg)
        })?;
    }
    Ok(report)
}

fn live(
    session: &Session,
    words: &mut Words,
    folder: Option<&Path>,
    replace: bool,
) -> Result<Report> {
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
    let file = words.next().context("Use .compare SCREENSHOT ID")?;
    let id = words.next().context("Use .compare SCREENSHOT ID")?;
    words.finish()?;
    request["node_id"] = json!(id);
    request["data"] = json!(STANDARD.encode(read(Path::new(&file))?));
    request["pictures"] = json!(folder.is_some());
    let mut output = session.call("compare_screenshot", request)?;
    let fields = output
        .as_object_mut()
        .context("Missing comparison report")?;
    let captures = fields.remove("captures").unwrap_or_default();
    for alias in ["document_id", "page_id", "node_id", "matches"] {
        fields.remove(alias);
    }
    let report: Report = serde_json::from_value(output).context(
        "Expected a version 1 comparison report. Check the version of Ink running the document",
    )?;
    if let Some(folder) = folder {
        save(folder, &report, None, replace, |name| {
            let data = captures
                .as_array()
                .into_iter()
                .flatten()
                .find(|capture| capture["name"] == name)
                .and_then(|capture| capture["png"].as_str())
                .with_context(|| format!("the comparison has no {name} picture"))?;
            STANDARD.decode(data).context("a picture is unreadable")
        })?;
    }
    Ok(report)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_SCREENSHOT_BYTES + 1).read_to_end(&mut bytes))
        .with_context(|| format!("could not read {}", path.display()))?;
    if bytes.len() as u64 > MAX_SCREENSHOT_BYTES {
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

fn describe(report: &Report) {
    let metrics = &report.metrics;
    let moment = report
        .at_ms
        .map_or_else(|| "at rest".into(), |ms| format!("{ms} ms"));
    println!(
        "{}  {} × {} px at {}×, {}",
        if report.status == Status::Pass {
            "Matches"
        } else {
            "Different"
        },
        report.width,
        report.height,
        report.scale,
        moment
    );
    println!(
        "  {} of {} pixels differ by more than {} ({:.4}%), {} differ at all, {} ignored",
        metrics.different_pixels,
        metrics.compared_pixels,
        report.tolerance,
        metrics.different_percent,
        metrics.inexact_pixels,
        metrics.ignored_pixels
    );
    println!(
        "  Largest difference {}, mean {:.4}, RMS {:.4}",
        metrics.largest, metrics.mean, metrics.rms
    );
    for difference in &report.differences {
        println!("  {}: {}", difference.label, difference.detail);
    }
    if report.regions_omitted > 0 {
        println!("  and {} more places", report.regions_omitted);
    }
    for warning in &report.warnings {
        println!("  {warning}");
    }
}

fn save(
    folder: &Path,
    report: &Report,
    original: Option<&[u8]>,
    replace: bool,
    picture: impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<()> {
    report.validate().map_err(anyhow::Error::msg)?;
    if u64::from(report.width) * u64::from(report.height) > MAX_PICTURE_PIXELS {
        bail!("To save pictures, use a smaller scale or compare a smaller frame");
    }
    let bytes = serde_json::to_vec_pretty(report)?;
    if bytes.len() > 1 << 20 {
        bail!("The comparison report exceeds 1 MiB. Compare a smaller frame");
    }
    fs::create_dir_all(folder)
        .with_context(|| format!("could not make the folder {}", folder.display()))?;
    for (file, name) in PICTURES {
        let png = picture(name)?;
        if png.len() > 32 << 20 {
            bail!("{file} exceeds 32 MiB. Compare a smaller frame");
        }
        write_file(&folder.join(file), &png, replace)?;
    }
    if let Some(original) = original {
        write_file(&folder.join(ORIGINAL), original, replace)?;
    }
    write_file(&folder.join(REPORT), &bytes, replace)
}
