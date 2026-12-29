//! An interactive shell for Ink documents, open in the app or on disk.

mod checks;
mod commands;
mod compare;
mod connect;
mod effects;
mod film;
mod input;
mod saved;
mod session;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use input::Reader;
use session::{Session, Target};

const USAGE: &str = "\
Reads, edits and exports Ink documents with JavaScript and short commands.

Usage: ink-cli [FILE.ink] [options]
       ink-cli inspect FILE --json    Show the saved revision, pages and counts.
       ink-cli textconv FILE          Print the saved design for Git diffs.

  FILE.ink            Open this file without a window. It is created if it does not exist.
                      Without a file, ink-cli connects to a document that is already open.
  -d, --document ID   Which open document to use, by id or name
  -p, --page ID       Page to work on, by id or name (default: the first)
  -c, --command LINE  Run a line and exit. Repeat it to run several.
  --name NAME         Name other participants see (default: Ink CLI)
  --pipe GROUP        Only find owners started with the same group (default: ink)
  -V, --version       Print the version and exit

To add Ink to an agent client's MCP servers, see  ink-cli connect --help
To compare a screenshot offline, use  ink-cli -c \".compare --handoff DIR SCREENSHOT --out PROOF\"

Lines that start with a dot are commands; type .help for the list. Every other line is
JavaScript, such as  hero = Insert(ink.page, { kind: \"frame\", name: \"Hero\", fill: \"#101828\" })
Changes to a file are written by .save and never on their own.";

#[derive(Default)]
struct Options {
    file: Option<PathBuf>,
    document: Option<String>,
    page: Option<String>,
    lines: Vec<String>,
    name: Option<String>,
    pipe: Option<String>,
}

fn options() -> Result<Option<Options>> {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{arg} needs a value\n\n{USAGE}"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-d" | "--document" => options.document = Some(value()?),
            "-p" | "--page" => options.page = Some(value()?),
            "-c" | "--command" => options.lines.push(value()?),
            "--name" => options.name = Some(value()?),
            "--pipe" => options.pipe = Some(value()?),
            flag if flag.starts_with('-') => bail!("unexpected option '{flag}'\n\n{USAGE}"),
            _ if options.file.is_some() => bail!("ink-cli opens one file at a time\n\n{USAGE}"),
            _ => options.file = Some(arg.into()),
        }
    }
    if options.file.is_some() && (options.document.is_some() || options.pipe.is_some()) {
        bail!("--document and --pipe find documents that are already open, so leave out the file");
    }
    Ok(Some(options))
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

/// False when a line failed in a run nobody is watching.
fn run() -> Result<bool> {
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|arg| arg.to_str())
    {
        Some(command @ ("inspect" | "textconv")) => {
            let output = saved::output(command, std::env::args_os().skip(2))?;
            std::io::Write::write_all(&mut std::io::stdout().lock(), &output)?;
            return Ok(true);
        }
        Some("connect") => return connect::run(std::env::args().skip(2)),
        Some("-V" | "--version") => {
            println!("ink-cli {}", env!("CARGO_PKG_VERSION"));
            return Ok(true);
        }
        _ => {}
    }
    let Some(options) = options()? else {
        println!("{USAGE}");
        return Ok(true);
    };
    if options.file.is_none() && options.document.is_none() && commands::offline(&options.lines)? {
        return Ok(true);
    }
    let target = match options.file {
        Some(file) => Target::File(file),
        None => Target::Open {
            group: options.pipe.unwrap_or_else(|| "ink".into()),
            document: options.document,
        },
    };
    let name = options.name.as_deref().unwrap_or("Ink CLI");
    let mut session = Session::start(target, name, options.page.as_deref())?;

    let interactive = options.lines.is_empty() && std::io::stdin().is_terminal();
    if interactive {
        println!("{}", session.describe()?);
        println!("Type .help for commands and .exit to leave.");
    }
    let mut reader = if options.lines.is_empty() {
        Reader::new(interactive)?
    } else {
        Reader::fixed(options.lines)
    };
    while let Some(line) = reader.next(&session.prompt())? {
        match commands::run(&mut session, line.trim()) {
            Ok(commands::Next::Continue) => {}
            Ok(commands::Next::Exit) => {
                if !interactive || !session.unsaved() || reader.confirm("Leave without saving?")? {
                    break;
                }
            }
            Err(error) => {
                eprintln!("{error:#}");
                if !interactive {
                    session.warn_unsaved();
                    return Ok(false);
                }
            }
        }
    }
    session.warn_unsaved();
    Ok(true)
}
