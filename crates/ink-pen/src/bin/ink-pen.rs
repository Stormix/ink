use ink_model::Document;
use ink_pen::bridge::{Bridge, new_marker};
use ink_pen::figma::File;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "\
Moves designs between Ink and other formats.

Files:
  ink-pen check <document.ink>                       List what a Pen file cannot hold
  ink-pen export <document.ink> <new.pen|new.json>   Write a new Pen file
  ink-pen import <file> <new.ink>                    Read a .pen, .json, .svg or .fig file
  ink-pen pages <file.fig>                           List the pages of a Figma file
  ink-pen import <file.fig> <new.ink> <page>...      Read some of its pages, by number
  ink-pen layers <clipboard.html> <new.ink>          Read layers copied from Figma

With the documents that are open in Pen 2.0.6 (not yet tried against a running Pen):
  ink-pen active                          Show the document that is focused in Pen
  ink-pen pull <focused-uri> <new.ink>    Read it into Ink
  ink-pen marker                          Create a marker for an empty destination
  ink-pen push <document.ink> <marker>    Fill the empty destination, when it is focused
  ink-pen push <document.ink> <marker> <open.pen>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<(), String> {
    match args {
        ["check", input] => show(&ink_pen::preflight(&read(input)?)),
        ["export", input, output] => {
            let (document, _) = for_export(input)?;
            ink_pen::export(&document, Path::new(output))?;
            println!("Exported {output}");
        }
        ["pages", input] => {
            for (index, page) in File::open(Path::new(input))?.pages()?.iter().enumerate() {
                println!("{}  {} ({} layers)", index + 1, page.name, page.layers);
            }
        }
        ["layers", input, output] => {
            let html = std::fs::read_to_string(input).map_err(|error| error.to_string())?;
            let file = File::from_html(&html)?.ok_or("The file holds no Figma layers")?;
            let (document, reports) = file.layers("Figma layers")?;
            show(&reports);
            write(&document, output)?;
        }
        ["import", input, output] => {
            let (document, reports) = ink_pen::import(Path::new(input))?;
            show(&reports);
            write(&document, output)?;
        }
        ["import", input, output, chosen @ ..] => {
            let path = Path::new(input);
            let file = File::open(path)?;
            let pages = file.pages()?;
            let chosen = chosen
                .iter()
                .map(|number| {
                    let index = number.parse::<usize>().ok()?.checked_sub(1)?;
                    Some(pages.get(index)?.index)
                })
                .collect::<Option<Vec<_>>>()
                .ok_or("Give page numbers from ink-pen pages")?;
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let (document, reports) = file.import(&chosen, &name)?;
            show(&reports);
            write(&document, output)?;
        }
        ["active"] => {
            let open = Bridge::start(None)?.open()?;
            let focused = open.iter().find(|document| document.focused);
            let focused = focused.ok_or("Pen has no focused document. Click into one first")?;
            println!("{}", focused.uri);
            eprintln!("Focused: {}", focused.name);
            for other in open.iter().filter(|document| !document.focused) {
                eprintln!("Also open: {} ({})", other.name, other.uri);
            }
        }
        ["pull", uri, output] => {
            let (document, reports) = Bridge::start(None)?.import_active(uri)?;
            show(&reports);
            write(&document, output)?;
        }
        ["marker"] => {
            println!("{}", new_marker());
            eprintln!(
                "In Pen, create a new document, add one rectangle and give it this name. \
                 Keep that document focused, then run ink-pen push."
            );
        }
        ["push", input, marker] | ["push", input, marker, _] => {
            let (document, preview) = for_export(input)?;
            let destination = args.get(3).map(Path::new);
            let reports = Bridge::start(None)?.export_marked(&document, marker, destination)?;
            for report in reports {
                if !preview.contains(&report) {
                    println!("{report}");
                }
            }
        }
        _ => return Err(HELP.into()),
    }
    Ok(())
}

fn for_export(path: &str) -> Result<(Document, Vec<String>), String> {
    let document = read(path)?;
    let reports = ink_pen::preflight(&document);
    for report in &reports {
        println!("{report}");
    }
    Ok((document, reports))
}

fn show(reports: &[String]) {
    if reports.is_empty() {
        println!("Everything was kept.");
    }
    for report in reports {
        println!("{report}");
    }
}

fn read(path: &str) -> Result<Document, String> {
    if !Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ink"))
    {
        return Err("Supply a native .ink document".into());
    }
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("Cannot read {path}: {error}"))?;
    let document: Document = serde_json::from_str(&text)
        .map_err(|error| format!("{path} is not an Ink document: {error}"))?;
    document.validate()?;
    Ok(document)
}

fn write(document: &Document, path: &str) -> Result<(), String> {
    let refused = |error| format!("Cannot create {path}: {error}");
    if Path::new(path)
        .extension()
        .is_none_or(|extension| extension != "ink")
    {
        return Err("The new document needs the .ink extension".into());
    }
    let text = serde_json::to_string_pretty(document).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(refused)?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(refused)
}
