//! `ink-cli connect`: adds Ink to an agent client's MCP servers, as the app does under
//! Connect an agent. It shows each change and writes only after a yes.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use ink_connect::{Action, Client, Env, Kind, Options, Plan, State, Status, Target};
use serde_json::json;

const USAGE: &str = "\
Adds Ink to an agent client's MCP servers, or lists the clients on this computer.
Each change is shown first and written only when you agree.

Usage: ink-cli connect [CLIENT] [options]

  CLIENT                 claude, codex, cursor, opencode, gemini, claude-desktop, kiro or zed.
                         Without one, lists the clients, whether Ink is in each and the file.
  --file FILE            Instead of CLIENT: a JSON file with an mcpServers object
  --remove               Take Ink's entry out again
  --tools code|granular  code: five tools that run programs (default). granular: one tool for
                         each operation
  --browser NAME|PATH    Let agents open web pages in a separate edge or chrome, or this browser
  --web-allow RULE       What that browser may open, such as http://localhost:3000 or a folder.
                         Can be repeated
  --no-web               Turn web pages off again
  --pipe GROUP           Only reach an Ink started with the same group
  --adapter FILE         The ink-mcp to start (default: the one beside ink-cli)
  --dry-run              Show the change and stop
  --yes                  Write without asking
  --replace              With --yes, also replace an entry that was changed outside Ink
  --json                 Print the list as JSON

Options you leave out keep the value the entry has now. Ink never changes a client's
permission settings, and other options in its entry, such as --workspace, stay.";

#[derive(Default)]
struct Args {
    target: Option<Target>,
    remove: bool,
    tools: Option<bool>,
    browser: Option<String>,
    allow: Vec<String>,
    no_web: bool,
    pipe: Option<String>,
    adapter: Option<PathBuf>,
    dry_run: bool,
    yes: bool,
    replace: bool,
    json: bool,
}

fn args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{arg} needs a value\n\n{USAGE}"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--remove" => out.remove = true,
            "--no-web" => out.no_web = true,
            "--dry-run" => out.dry_run = true,
            "--yes" => out.yes = true,
            "--replace" => out.replace = true,
            "--json" => out.json = true,
            "--tools" => {
                out.tools = Some(match value()?.as_str() {
                    "code" => false,
                    "granular" => true,
                    other => bail!("--tools is code or granular, not '{other}'"),
                })
            }
            "--browser" => out.browser = Some(value()?),
            "--web-allow" => out.allow.push(value()?),
            "--pipe" => out.pipe = Some(value()?),
            "--adapter" => out.adapter = Some(value()?.into()),
            "--file" if out.target.is_none() => {
                out.target = Some(Target::File(std::path::absolute(value()?)?))
            }
            flag if flag.starts_with('-') => bail!("unexpected option '{flag}'\n\n{USAGE}"),
            name if out.target.is_none() => {
                let client = Client::from_id(name)
                    .with_context(|| format!("'{name}' is not a client Ink knows\n\n{USAGE}"))?;
                out.target = Some(Target::Client(client));
            }
            _ => bail!("ink-cli connect takes one client at a time\n\n{USAGE}"),
        }
    }
    ensure!(
        !(out.no_web && (out.browser.is_some() || !out.allow.is_empty())),
        "--no-web goes without --browser and --web-allow"
    );
    Ok(Some(out))
}

fn adapter(given: Option<PathBuf>) -> Result<PathBuf> {
    let path = match given {
        Some(path) => std::path::absolute(path)?,
        None => std::env::current_exe()?
            .with_file_name(format!("ink-mcp{}", std::env::consts::EXE_SUFFIX)),
    };
    ensure!(
        path.is_file(),
        "{} is not there. Name the ink-mcp to start with --adapter.",
        path.display()
    );
    Ok(path)
}

fn word(state: &State) -> &'static str {
    match state {
        State::NotInstalled => "not installed",
        State::NotConnected => "not connected",
        State::Connected => "connected",
        State::Outdated => "outdated",
        State::Edited => "changed outside Ink",
        State::Unreadable(_) => "unreadable",
    }
}

fn list(env: &Env, adapter: &Path, as_json: bool) -> Result<()> {
    let all: Vec<(Client, Status)> = Client::ALL
        .into_iter()
        .map(|client| {
            (
                client,
                ink_connect::status(env, &Target::Client(client), adapter),
            )
        })
        .collect();
    if as_json {
        let rows: Vec<_> = all
            .iter()
            .map(|(client, status)| {
                json!({
                    "client": client.id(),
                    "name": client.name(),
                    "state": word(&status.state),
                    "file": status.file,
                    "command": status.command,
                    "args": status.options.as_ref().map(Options::args),
                    "problem": match &status.state {
                        State::Unreadable(why) => Some(why),
                        _ => None,
                    },
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    for (client, status) in &all {
        println!(
            "{:<16}{:<22}{}",
            client.id(),
            word(&status.state),
            status.file.display()
        );
        match &status.state {
            State::Outdated => {
                let command = status.command.as_deref().unwrap_or_default();
                println!("{:16}starts {command}", "");
            }
            State::Unreadable(why) => println!("{:16}{why}", ""),
            _ => {}
        }
    }
    println!("\nAdd Ink to one with  ink-cli connect CLIENT");
    Ok(())
}

fn show(plan: &Plan) {
    println!("{}", plan.file.display());
    if plan.creates_file() {
        println!("This file is new.");
    }
    if plan.deletes_file() {
        println!("Ink made this file, so it goes again.");
    }
    let width = plan
        .lines
        .iter()
        .map(|l| l.number)
        .max()
        .unwrap_or(0)
        .to_string()
        .len();
    for line in &plan.lines {
        let mark = match line.kind {
            Kind::Context => ' ',
            Kind::Added => '+',
            Kind::Removed => '-',
        };
        println!("{mark} {:>width$}  {}", line.number, line.text);
    }
    if plan.backs_up() {
        println!("The file as it is now is kept as {}", plan.backup.display());
    }
}

/// True when the command did what was asked.
pub fn run(arguments: impl Iterator<Item = String>) -> Result<bool> {
    let Some(args) = args(arguments)? else {
        println!("{USAGE}");
        return Ok(true);
    };
    let env = Env::system()?;
    let adapter = adapter(args.adapter)?;
    let Some(target) = args.target else {
        list(&env, &adapter, args.json)?;
        return Ok(true);
    };
    let name = match &target {
        Target::Client(client) => client.name().to_owned(),
        Target::File(file) => file.display().to_string(),
    };
    let status = ink_connect::status(&env, &target, &adapter);
    if let State::Unreadable(why) = &status.state {
        bail!(
            "Ink can’t read {} safely, so it leaves the file alone: {why}",
            status.file.display()
        );
    }
    let action = if args.remove {
        Action::Remove
    } else {
        let mut options = status.options.clone().unwrap_or_default();
        if let Some(granular) = args.tools {
            options.granular = granular;
        }
        if args.no_web {
            (options.browser, options.allow) = (None, Vec::new());
        }
        if let Some(browser) = args.browser {
            options.browser = Some(browser);
        }
        if !args.allow.is_empty() {
            options.allow = args.allow;
        }
        if let Some(pipe) = args.pipe {
            options.pipe = Some(pipe).filter(|pipe| pipe != "ink");
        }
        if let Some(browser) = &options.browser {
            // The checks ink-mcp makes when it starts, so a wrong rule shows now.
            ink_agent::web::Access::new(browser, &options.allow)?;
        }
        Action::Write(options)
    };
    let plan = ink_connect::plan(&env, &target, &adapter, &action)?;
    if !plan.changes() {
        println!("{name} already has this entry in {}", plan.file.display());
        return Ok(true);
    }
    println!("{name}: {}", word(&status.state));
    show(&plan);
    if args.dry_run {
        println!("Nothing was written.");
        return Ok(true);
    }
    let by_hand = status.state == State::Edited && !args.remove;
    if args.yes {
        ensure!(
            !by_hand || args.replace,
            "This entry was changed outside Ink. Nothing was written. Add --replace to write over it."
        );
    } else if std::io::stdin().is_terminal() {
        print!(
            "{}",
            if by_hand {
                "This entry was changed outside Ink. Write over it? [y/N] "
            } else {
                "Write this change? [y/N] "
            }
        );
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim(), "y" | "Y" | "yes") {
            println!("Nothing was written.");
            return Ok(false);
        }
    } else {
        println!("Nothing was written. Run this again with --yes to make the change.");
        return Ok(false);
    }
    ink_connect::apply(&env, &plan)?;
    match (&target, args.remove) {
        (_, true) => println!("Ink is no longer in {}", plan.file.display()),
        (Target::Client(client), false) => println!("Written. {}", client.after()),
        (Target::File(_), false) => println!("Written."),
    }
    Ok(true)
}
