use anyhow::{Result, bail};
use ink_agent::mcp::{Options, Surface};
use ink_agent::web::Access;

const USAGE: &str = "\
Connects an MCP harness to the documents open in Ink. The harness starts it over stdio.

Usage: ink-mcp [OPTIONS]

  --name NAME            Name shown to other participants (default: the harness's own name)
  --pipe GROUP           Only find owners started with the same group (default: ink)
  --only-pipe ADDRESS    Only connect to this exact owner address within the group
  --tools code|granular  code: get_state, search, execute, capture and read_skill, where execute
                         runs programs (default). granular: one tool for each operation, such as
                         inspect and apply
  -V, --version          Print the version and exit

Nothing outside open documents is available unless you allow it here:

  --workspace DIR        Let the harness list and read skills in this folder
  --skills NAME=DIR      Let it open the skills in this folder as NAME:FOLDER. They are not
                         listed, so the user has to name one. Can be repeated
  --without-skill NAME   Leave out one of the skills that come with Ink. Can be repeated
  --reference NAME=FILE  Let it read this conversation (.jsonl, .json, .md, .txt) or .ink file.
                         Can be repeated
  --screenshots DIR      Let it compare designs with the PNG, JPEG and WebP files in this folder
  --repository DIR       Let it manage agent/... branches in this Git repository and switch
                         branches when nothing is uncommitted. Can be repeated
  --browser NAME|PATH    Let it open web pages in a separate edge or chrome, or this browser
  --web-allow RULE       Let that browser open these sites. Can be repeated";

fn main() -> Result<()> {
    let mut options = Options {
        group: "ink".into(),
        ..Options::default()
    };
    let mut browser = None;
    let mut rules = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--name", Some(value)) => options.name = Some(value),
            ("--pipe", Some(value)) => options.group = value,
            ("--only-pipe", Some(value)) if options.only_pipe.is_none() => {
                options.only_pipe = Some(value)
            }
            ("--chat-grant", Some(value)) if options.chat_grant.is_none() => {
                options.chat_grant = Some(value)
            }
            ("--chat-access", Some(value)) if value == "edit" => options.chat_edits = true,
            ("--tools", Some(value)) => {
                options.surface = match value.as_str() {
                    "code" => Surface::Code,
                    "granular" => Surface::Granular,
                    _ => bail!("--tools is code or granular, not '{value}'"),
                }
            }
            ("-h" | "--help", _) => {
                println!("{USAGE}");
                return Ok(());
            }
            ("-V" | "--version", _) => {
                println!("ink-mcp {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            ("--browser", Some(value)) if browser.is_none() => browser = Some(value),
            ("--web-allow", Some(value)) => rules.push(value),
            (flag, Some(value)) if options.grants.option(flag, &value)? => {}
            _ => bail!("unexpected argument '{arg}'\n\n{USAGE}"),
        }
    }
    options.web = match browser {
        Some(browser) => Some(Access::new(&browser, &rules)?),
        None if rules.is_empty() => None,
        None => bail!("--web-allow needs --browser\n\n{USAGE}"),
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let result = runtime.block_on(ink_agent::mcp::run(options));
    // Tokio reads stdin on a thread that cannot be interrupted, so do not wait for it.
    runtime.shutdown_background();
    result
}
