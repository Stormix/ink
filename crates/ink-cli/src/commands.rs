use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_script::{Header, Input, InputKind, PRESETS, SKILLS};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::checks;
use crate::session::{Session, list_document, write_file};
use crate::{compare, effects, film};

pub const NAMES: &[&str] = &[
    ".call",
    ".changes",
    ".compare",
    ".check",
    ".documents",
    ".effect",
    ".exit",
    ".export",
    ".help",
    ".inputs",
    ".lint",
    ".page",
    ".pages",
    ".presets",
    ".redo",
    ".run",
    ".save",
    ".skills",
    ".tree",
    ".undo",
    ".use",
];

const HELP: &str = "\
JavaScript
  hero = Insert(ink.page, { kind: \"frame\", name: \"Hero\", width: 640, height: 360 })
  Update(hero, { fill: \"#101828\" })
  Find({ kind: \"text\" }).map(node => node.text)
  Visit(hero, { text(node) { Update(node.id, { font_size: node.font_size * 1.25 }) } })
  Each entry is one undo step. Variables stay for later lines.

Commands
  .tree [ID] [--depth N]          Layers on the page, or inside one
  .run SCRIPT [NAME=VALUE ...]    Run a .js file or a preset
       [--into ID] [--dry]        Replace a frame's content, or only try it
  .presets [ID]                   List presets, or show one's source
  .inputs SCRIPT                  What a script lets you set
  .export FILE [ID ...]           Write PNG, JPEG, WebP, SVG, HTML or PDF, by file extension,
                                  or motion as MP4, WebM, GIF or Lottie (.json)
       [--scale N] [--force]      Pixels per unit, and replace an existing file
       [--background COLOR]       Opaque background for images and SVG, e.g. #FFFFFF
       [--prototype]              Clickable HTML that starts at the frame ID
       [--css | --tailwind]       HTML laid out with flex and grid, as a stylesheet or Tailwind
       [--fragment] [--layer-ids] Only the part to paste, and layer IDs on the elements
       [--fixed-width]            A top-level frame keeps its width
       [--fps N] [--start MS]     For motion: frames per second, and where to begin
       [--duration MS]            For motion: how much to show (default: one loop)
  .compare SCREENSHOT ID          Compare a layer with a PNG, JPEG or WebP from a running app
       [--at MS] [--scale N]      The moment it shows, and its pixels per unit
       [--left N] [--top N]       Where the layer starts in a larger screenshot
       [--tolerance N]            How far a channel may be off, from 0 to 255 (default: 0)
       [--ignore X,Y,W,H]         Leave out an area in screenshot pixels. Can be repeated
       [--background COLOR]       Behind clear parts (default: #FFFFFF)
       [--out DIR] [--force]      Save both pictures, the differences and report.json
  .compare --handoff DIR SCREENSHOT  Use the exported reference and settings without opening Ink
       [--out DIR] [--force]      Save the proof, including the original screenshot
  .lint [ID ...] [--json]         Check the whole design or the layers you name
       [--start ID]               Start a prototype flow at this frame. Can be repeated
  .check [ID ...]                 Look for low contrast, flashing and lasting motion over time
       [--only LIST] [--level aaa]  Any of contrast,flashing,motion, and stricter contrast
       [--at MS,MS]               Moments to measure contrast at
       [--start MS] [--duration MS] [--fps N] [--background COLOR] [--json]
  .effect FILE.zip ID             Write a shader as code for the web, React Native, SwiftUI
                                  and Android. Without .zip, FILE is a folder
       [--fill|--stroke|--effect N]  Which one, counted from the back
       [--preset NAME]            One of Ink's presets, such as aurora, instead of ID
       [--for web,android]        Only these: web, react_native, swiftui, android
       [--check] [--force]        Only say whether it works, or replace files
  .undo, .redo                    Your own changes
  .changes [N]                    The latest changes by anyone
  .save [--upgrade]               Write the file. --upgrade allows custom columns to replace a v1 file.
                                  Older versions of Ink cannot open the resulting v2 file.
  .pages, .page ID                List pages, or work on another one
  .documents, .use ID             List open documents, or switch to one
  .skills [NAME [FILE]]           List built-in guides, read one or open a reference
  .call TOOL [JSON]               Call any agent tool on this document
  .exit";

pub enum Next {
    Continue,
    Exit,
}

/// A batch of handoff comparisons needs neither an owner nor a document.
pub fn offline(lines: &[String]) -> Result<bool> {
    let mut batch = Vec::new();
    for line in lines {
        let Some((".compare", rest)) = line.trim().split_once(char::is_whitespace) else {
            return Ok(false);
        };
        let words = Words::parse(rest)?;
        if !words.0.iter().any(|word| word == "--handoff") {
            return Ok(false);
        }
        batch.push(words);
    }
    for words in &mut batch {
        compare::run(None, words)?;
    }
    Ok(!batch.is_empty())
}

pub fn run(session: &mut Session, line: &str) -> Result<Next> {
    if line.is_empty() {
        return Ok(Next::Continue);
    }
    if !line.starts_with('.') {
        script(session, line)?;
        return Ok(Next::Continue);
    }
    let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    if name == ".call" {
        // JSON keeps its own quoting.
        let (tool, arguments) = rest.split_once(char::is_whitespace).unwrap_or((rest, "{}"));
        let arguments: Value =
            serde_json::from_str(arguments).context("the arguments must be a JSON object")?;
        if tool.is_empty() || !arguments.is_object() {
            bail!("Use .call TOOL {{\"argument\": value}}");
        }
        show(&session.call(tool, arguments)?);
        return Ok(Next::Continue);
    }
    let mut words = Words::parse(rest)?;
    match name {
        ".help" => println!("{HELP}"),
        ".exit" | ".quit" => return Ok(Next::Exit),
        ".documents" => {
            for document in session.documents()? {
                println!("{}", list_document(&document));
            }
        }
        ".use" => {
            let wanted = words.next().context("Use .use ID")?;
            session.choose(Some(&wanted), None)?;
            println!("{}", session.describe()?);
        }
        ".pages" => {
            for (id, name) in session.pages()? {
                let mark = if id == session.page { "*" } else { " " };
                println!("{mark} {id}  {name}");
            }
        }
        ".page" => {
            let wanted = words.next().context("Use .page ID")?;
            session.turn_to(&wanted)?;
        }
        ".tree" => tree(session, &mut words)?,
        ".run" => run_file(session, &mut words)?,
        ".presets" => presets(&mut words)?,
        ".inputs" => {
            let (_, source) = load(&words.next().context("Use .inputs SCRIPT")?)?;
            describe(&Header::parse(&source)?);
        }
        ".export" => export(session, &mut words)?,
        ".compare" => compare::run(Some(session), &mut words)?,
        ".check" => checks::run(session, &mut words)?,
        ".lint" => checks::lint(session, &mut words)?,
        ".effect" => effects::export(session, &mut words)?,
        ".undo" | ".redo" => {
            let request = json!({ "request_id": Uuid::new_v4().to_string() });
            let done = session.call(&name[1..], request)?;
            println!("{}", label(&done["change"]));
        }
        ".changes" => {
            let count: usize = words.next().map_or(Ok(10), |n| n.parse())?;
            let info = session.call("get_document", json!({}))?;
            let revision = info["revision"].as_u64().unwrap_or_default();
            let since = revision.saturating_sub(count as u64);
            let result = session.call("get_changes", json!({ "since": since }))?;
            // Older history is gone after a restart, but the document keeps its latest changes.
            let changes = result["changes"]
                .as_array()
                .or(info["recent_changes"].as_array());
            match changes.map(Vec::as_slice) {
                None | Some([]) => println!("Nothing has changed since the document was opened"),
                Some(changes) => changes
                    .iter()
                    .for_each(|change| println!("{}", label(change))),
            }
        }
        ".save" => println!("{}", session.save(words.flag("--upgrade"))?),
        ".skills" => match words.next() {
            Some(name) => {
                let skill = SKILLS
                    .iter()
                    .find(|skill| skill.name == name)
                    .context("There is no such skill")?;
                let file = words.next();
                let path = file.as_deref().unwrap_or("SKILL.md");
                let text = skill.file(path).with_context(|| {
                    format!("No file '{path}'. Available: {}", skill.files().join(", "))
                })?;
                println!("{text}");
            }
            None => {
                for skill in SKILLS {
                    println!("{:<20} {}", skill.name, skill.description);
                }
            }
        },
        _ => bail!("There is no command {name}. Type .help for the list"),
    }
    words.finish()?;
    Ok(Next::Continue)
}

/// The words after a command. Quotes keep spaces, and backslashes stay for Windows paths.
pub struct Words(Vec<String>);

impl Words {
    fn parse(text: &str) -> Result<Self> {
        let mut words = vec![];
        let mut word: Option<String> = None;
        let mut quoted = false;
        for c in text.chars() {
            match c {
                '"' => {
                    quoted = !quoted;
                    word.get_or_insert_default();
                }
                c if c.is_whitespace() && !quoted => words.extend(word.take()),
                c => word.get_or_insert_default().push(c),
            }
        }
        if quoted {
            bail!("A quote is not closed");
        }
        words.extend(word);
        words.reverse();
        Ok(Self(words))
    }

    pub fn next(&mut self) -> Option<String> {
        self.0.pop()
    }

    pub fn flag(&mut self, name: &str) -> bool {
        let found = self.0.iter().position(|word| word == name);
        found.map(|index| self.0.remove(index)).is_some()
    }

    pub fn option(&mut self, name: &str) -> Result<Option<String>> {
        let Some(index) = self.0.iter().position(|word| word == name) else {
            return Ok(None);
        };
        // Words are stored last to first.
        self.0.remove(index);
        let value = index.checked_sub(1).map(|index| self.0.remove(index));
        value
            .map(Some)
            .with_context(|| format!("{name} needs a value"))
    }

    pub fn finish(&self) -> Result<()> {
        match self.0.last() {
            Some(extra) => Err(anyhow!("“{extra}” was not used. Type .help for the usage")),
            None => Ok(()),
        }
    }
}

fn show(value: &Value) {
    match value {
        Value::Null => {}
        Value::String(text) => println!("{text}"),
        value => println!("{value:#}"),
    }
}

fn label(change: &Value) -> String {
    format!(
        "{:>5}  {}",
        change["revision"],
        change["label"].as_str().unwrap_or("Nothing changed")
    )
}

/// Runs what was typed. Variables declared at the top stay for the next line.
fn script(session: &mut Session, code: &str) -> Result<()> {
    let code = ["const ", "let "]
        .iter()
        .find_map(|keyword| code.strip_prefix(keyword))
        .map_or_else(|| code.to_owned(), |rest| format!("var {rest}"));
    let source = format!("return (0, eval)({})", json!(code));
    let label: String = code.lines().next().unwrap_or("").chars().take(60).collect();
    execute(session, json!({ "source": source, "label": label }))
}

fn execute(session: &mut Session, mut request: Value) -> Result<()> {
    request["request_id"] = json!(Uuid::new_v4().to_string());
    request["page_id"] = json!(session.page);
    request["globals"] = json!(session.globals);
    let output = session.call("run_script", request)?;
    if let Some(globals) = output["globals"].as_object() {
        session.globals.clone_from(globals);
    }
    for line in output["logs"].as_array().into_iter().flatten() {
        println!("{}", line.as_str().unwrap_or_default());
    }
    show(&output["result"]);
    let count = output["commands"].as_u64().unwrap_or_default();
    let frame = output["frame"].as_str();
    match (output["committed"].as_bool(), count) {
        (_, 0) => {}
        (Some(true), _) => println!(
            "{}{}",
            label(&output["change"]),
            frame.map(|id| format!("  in {id}")).unwrap_or_default()
        ),
        _ => println!("{count} edits would be made. Nothing was changed."),
    }
    Ok(())
}

/// A script's name and source, from a preset id or a file.
fn load(name: &str) -> Result<(String, String)> {
    if let Some(preset) = PRESETS.iter().find(|preset| preset.id == name) {
        return Ok((preset.name.into(), preset.source.into()));
    }
    let path = Path::new(name);
    if !path.exists() {
        bail!("{name} is not a preset or a file");
    }
    let source = std::fs::read_to_string(path).with_context(|| format!("could not read {name}"))?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let title = Header::parse(&source)?.name;
    Ok((title.unwrap_or_else(|| stem.into_owned()), source))
}

fn run_file(session: &mut Session, words: &mut Words) -> Result<()> {
    let target = words.option("--into")?;
    let dry = words.flag("--dry");
    let (name, source) = load(&words.next().context("Use .run SCRIPT")?)?;
    let header = Header::parse(&source)?;
    let mut inputs = Map::new();
    while let Some(word) = words.next() {
        let (key, value) = word
            .split_once('=')
            .with_context(|| format!("Write “{word}” as name=value"))?;
        let input = header
            .inputs
            .iter()
            .find(|input| input.name == key)
            .with_context(|| format!("{name} has no input {key}. Use .inputs to list them"))?;
        inputs.insert(key.into(), typed(input, value)?);
    }
    execute(
        session,
        json!({
            "source": source,
            "label": name,
            "inputs": inputs,
            "target": target,
            "dry_run": dry,
        }),
    )
}

fn typed(input: &Input, text: &str) -> Result<Value> {
    let value = match input.kind {
        InputKind::Number { .. } | InputKind::Boolean => {
            serde_json::from_str(text).unwrap_or_else(|_| json!(text))
        }
        _ => json!(text),
    };
    input
        .kind
        .accept(&value)
        .map_err(|message| anyhow!("{}: {message}", input.name))
}

fn presets(words: &mut Words) -> Result<()> {
    if let Some(id) = words.next() {
        let preset = PRESETS.iter().find(|preset| preset.id == id);
        println!("{}", preset.context("There is no such preset")?.source);
        return Ok(());
    }
    for preset in PRESETS {
        let description = Header::parse(preset.source)?.description;
        println!("{:<13} {:<9} {description}", preset.id, preset.category);
    }
    Ok(())
}

fn describe(header: &Header) {
    if !header.description.is_empty() {
        println!("{}", header.description);
    }
    for input in &header.inputs {
        let kind = match &input.kind {
            InputKind::Number { min, max, .. } => format!("number from {min} to {max}"),
            InputKind::String => "text".into(),
            InputKind::Boolean => "true or false".into(),
            InputKind::Color => "color".into(),
            InputKind::Enum(options) => options.join(" | "),
            InputKind::Ref => "component id".into(),
        };
        println!("  {} = {}  ({kind})", input.name, input.default);
    }
}

fn tree(session: &Session, words: &mut Words) -> Result<()> {
    let depth: usize = words.option("--depth")?.map_or(Ok(4), |n| n.parse())?;
    let root = words.next().unwrap_or_else(|| session.page.clone());
    let source = format!(
        "const root = {}, limit = {depth};
const lines = [];
Visit(root, {{ enter(node, at) {{
  if (at.depth > limit) return false;
  const box = node.box || {{ width: node.width, height: node.height }};
  lines.push(`${{\"  \".repeat(at.depth)}}${{node.name || node.kind}}  ${{node.kind}} ${{Math.round(box.width)}}×${{Math.round(box.height)}}  ${{node.id}}`);
}} }});
return lines.length > 500 ? lines.slice(0, 500).concat(`${{lines.length - 500}} more`).join(\"\\n\") : lines.join(\"\\n\");",
        json!(root)
    );
    let output = session.call(
        "run_script",
        json!({
            "source": source,
            "page_id": session.page,
            "request_id": Uuid::new_v4().to_string(),
            "dry_run": true,
        }),
    )?;
    match output["result"].as_str() {
        Some("") | None => println!("Nothing here yet"),
        Some(lines) => println!("{lines}"),
    }
    Ok(())
}

fn export(session: &Session, words: &mut Words) -> Result<()> {
    let scale: Option<f32> = words.option("--scale")?.map(|n| n.parse()).transpose()?;
    let background = words.option("--background")?;
    let replace = words.flag("--force");
    let prototype = words.flag("--prototype");
    let styles = match (words.flag("--css"), words.flag("--tailwind")) {
        (true, true) => bail!("Use --css or --tailwind, not both"),
        (true, false) => Some("css"),
        (false, true) => Some("tailwind"),
        (false, false) => None,
    };
    let code = ["--fragment", "--layer-ids", "--fixed-width"].map(|flag| words.flag(flag));
    let timing = film::Timing::read(words)?;
    let file = words.next().context("Use .export FILE [ID ...]")?;
    let path = Path::new(&file);
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase());
    let format = match extension.as_deref() {
        Some("png") => "png",
        Some("jpg" | "jpeg") => "jpeg",
        Some("webp") => "webp",
        Some("svg") => "svg",
        Some("html" | "htm") => "html",
        Some("pdf") => "pdf",
        Some(other) if film::format(other).is_some() => film::format(other).unwrap_or_default(),
        _ => bail!(
            "End the file name in .png, .jpg, .webp, .svg, .html, .pdf, .mp4, .webm, .gif or .json"
        ),
    };
    let ids: Vec<String> = std::iter::from_fn(|| words.next()).collect();
    if prototype && (format != "html" || ids.len() != 1) {
        bail!("Use .export FILE.html --prototype ID with the frame to start from");
    }
    let mut request = json!({ "format": format });
    if prototype {
        request["prototype"] = json!(true);
    }
    if let Some(styles) = styles {
        request["styles"] = json!(styles);
    }
    for (name, on) in ["fragment", "layer_ids", "fixed_width"].into_iter().zip(code) {
        if on {
            request[name] = json!(true);
        }
    }
    if format != "pdf" && !prototype {
        request["page_id"] = json!(session.page);
    }
    if !ids.is_empty() {
        request["node_ids"] = json!(ids);
    }
    if let Some(scale) = scale {
        request["scale"] = json!(scale);
    }
    if let Some(color) = background {
        request["background"] = json!(color);
    }
    timing.write(&mut request);
    let output = session.call("export", request)?;
    let data = output["data"].as_str().context("the export is empty")?;
    let bytes = STANDARD.decode(data).context("the export is unreadable")?;
    write_file(path, &bytes, replace)?;
    println!(
        "Wrote {} ({} KB)",
        path.display(),
        bytes.len().div_ceil(1024)
    );
    film::describe(&output);
    for warning in output["warnings"].as_array().into_iter().flatten() {
        println!("  {}", warning.as_str().unwrap_or_default());
    }
    Ok(())
}
