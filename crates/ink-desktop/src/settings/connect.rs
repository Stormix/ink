//! Adds Ink to an agent client, by showing what to paste or by changing the client's own file
//! once the designer has seen the change and pressed the button. See `ink-connect`.

mod screen;
pub(crate) use screen::default_access;

use std::{env, path::PathBuf};

use crate::widgets::Button;
use ink_connect::{Action, Env, Options, Plan, State, Status, Target};
use rune::{Color, El, FileDialogOptions, TextEdit, TextStyle, Tx, col, rich, row, text};
use rune_kit::syntax::{Highlight, Syntax, SyntaxTheme};
use rune_kit::{ButtonVariant, SegmentedControl};
use serde_json::json;

use super::{Panel, open, t, tf};
use crate::{
    canvas, files,
    state::Ink,
    tabs,
    theme::{ink, kit},
};

#[derive(Default, Clone, Copy, PartialEq)]
enum Client {
    #[default]
    T3,
    Codex,
    Claude,
    Cursor,
    OpenCode,
    Gemini,
    Desktop,
    Kiro,
    Zed,
    Json,
}

const CLIENTS: &[Client] = &[
    Client::T3,
    Client::Codex,
    Client::Claude,
    Client::Cursor,
    Client::OpenCode,
    Client::Gemini,
    Client::Desktop,
    Client::Kiro,
    Client::Zed,
    Client::Json,
];

/// The clients first run offers, which fit in one row.
const FIRST: &[Client] = &[
    Client::T3,
    Client::Codex,
    Client::Claude,
    Client::Cursor,
    Client::OpenCode,
    Client::Json,
];

/// What the designer chose for the entry Ink writes.
#[derive(Default)]
struct Form {
    granular: bool,
    web: bool,
    /// `edge`, `chrome` or the path an entry already had.
    browser: String,
    /// Addresses and folders, with commas between them.
    allow: TextEdit,
}

#[derive(Default)]
pub(super) struct Setup {
    client: Client,
    adapter: Option<PathBuf>,
    copied: bool,
    /// The paste-it-yourself instructions are open.
    expanded: bool,
    error: Option<String>,
    /// What each client's file holds, read when the screen opens and after a write.
    found: Vec<(ink_connect::Client, Status)>,
    form: Form,
    /// The change the buttons would make to the chosen client's file, or why there is none.
    plan: Option<Result<Plan, String>>,
    /// Input can refresh the preview between pressing and releasing the write button.
    preview: u64,
    /// The change on screen takes Ink out of the file.
    removing: bool,
    /// Why the last write did not happen.
    failed: Option<String>,
    menu: rune_kit::SelectState,
}

impl Setup {
    fn select(&mut self, client: Client, pipe: &str) {
        self.client = client;
        self.copied = false;
        self.expanded = client.file().is_none();
        self.error = None;
        self.removing = false;
        self.failed = None;
        self.fill();
        self.replan(pipe);
    }

    /// Looks for the adapter beside the editor.
    pub fn refresh(&mut self) {
        self.copied = false;
        self.expanded = false;
        self.error = None;
        if !self.adapter.as_ref().is_some_and(|p| p.is_file()) {
            self.adapter = env::current_exe()
                .ok()
                .map(|p| p.with_file_name(format!("ink-mcp{}", env::consts::EXE_SUFFIX)))
                .filter(|p| p.is_file());
        }
    }

    /// Reads every client's file again. Nothing is written.
    pub fn look(&mut self, pipe: &str) {
        self.scan();
        self.select(self.client, pipe);
    }

    fn scan(&mut self) {
        self.found.clear();
        if let (Some(adapter), Ok(env)) = (&self.adapter, Env::system()) {
            self.found = ink_connect::Client::ALL
                .into_iter()
                .map(|client| {
                    let status = ink_connect::status(&env, &Target::Client(client), adapter);
                    (client, status)
                })
                .collect();
        }
    }

    fn status(&self, client: Client) -> Option<&Status> {
        let file = client.file()?;
        self.found.iter().find(|(c, _)| *c == file).map(|(_, s)| s)
    }

    /// Shows what the chosen client's entry has now.
    fn fill(&mut self) {
        let options = self.status(self.client).and_then(|s| s.options.clone());
        let options = options.unwrap_or_default();
        self.form = Form {
            granular: options.granular,
            web: options.browser.is_some(),
            browser: options.browser.unwrap_or_else(|| "edge".into()),
            allow: TextEdit::new(&options.allow.join(", ")),
        };
    }

    /// The entry the form asks for. Other options an entry has stay as they are.
    fn wanted(&self, pipe: &str) -> Options {
        let status = self.status(self.client);
        let mut options = status
            .and_then(|s| s.options.clone())
            .unwrap_or_else(|| Options {
                pipe: (pipe != "ink").then(|| pipe.to_owned()),
                ..Options::default()
            });
        options.granular = self.form.granular;
        let rules = self.form.allow.text.split([',', '\n']);
        (options.browser, options.allow) = match self.form.web {
            true => (
                Some(self.form.browser.clone()),
                rules
                    .map(str::trim)
                    .filter(|rule| !rule.is_empty())
                    .map(str::to_owned)
                    .collect(),
            ),
            false => (None, Vec::new()),
        };
        options
    }

    /// Works out the change the buttons would make. Reads the file and writes nothing.
    fn replan(&mut self, pipe: &str) {
        self.preview = self.preview.wrapping_add(1);
        self.plan = None;
        let (Some(adapter), Some(client)) = (&self.adapter, self.client.file()) else {
            return;
        };
        let ready = self.status(self.client).is_some_and(|status| {
            !matches!(status.state, State::NotInstalled | State::Unreadable(_))
        });
        if !ready {
            return;
        }
        let action = match self.removing {
            true => Action::Remove,
            false => Action::Write(self.wanted(pipe)),
        };
        if let Action::Write(Options {
            browser: Some(browser),
            allow,
            ..
        }) = &action
            && ink_agent::web::Access::new(browser, allow).is_err()
        {
            self.plan = Some(Err(t(
                "Check that the browser is installed and enter a complete address or folder.",
            )
            .into()));
            return;
        }
        let plan = Env::system()
            .and_then(|env| ink_connect::plan(&env, &Target::Client(client), adapter, &action));
        self.plan = Some(plan.map_err(|_| {
            t("Ink couldn’t prepare the change. Check the file and try again.").into()
        }));
    }

    /// Makes the change on screen. If the file or the form moved on since it was drawn, this
    /// shows the new change instead and waits for another press.
    fn write(&mut self, pipe: &str, preview: u64) {
        if self.preview != preview {
            return;
        }
        let Some(Ok(shown)) = self.plan.take() else {
            return;
        };
        self.replan(pipe);
        if self.plan.as_ref().and_then(|p| p.as_ref().ok()) != Some(&shown) {
            self.scan();
            self.replan(pipe);
            self.failed =
                Some(t("The file changed. Review the new lines before trying again.").into());
            return;
        }
        match Env::system().and_then(|env| ink_connect::apply(&env, &shown)) {
            Ok(()) => self.look(pipe),
            Err(_) => {
                self.scan();
                self.replan(pipe);
                self.failed = Some(t("Ink couldn’t write the file. Check its permissions and review the change before trying again.").into());
            }
        }
    }
}

pub(crate) fn scan(s: &mut Ink) {
    let setup = &mut s.ext.settings.connection;
    setup.refresh();
    setup.scan();
}

pub(crate) fn found(s: &Ink) -> impl Iterator<Item = (ink_connect::Client, &State)> {
    s.ext
        .settings
        .connection
        .found
        .iter()
        .filter(|(_, status)| status.state != State::NotInstalled)
        .map(|(client, status)| (*client, &status.state))
}

pub(crate) fn open_client(s: &mut Ink, client: ink_connect::Client, tx: &mut Tx) {
    if let Some(&known) = CLIENTS.iter().find(|c| c.file() == Some(client)) {
        s.ext.settings.connection.client = known;
        open(s, Panel::Connect, tx);
    }
}

pub(super) fn back(s: &mut Ink) -> bool {
    let setup = &mut s.ext.settings.connection;
    if setup.removing {
        setup.removing = false;
        setup.failed = None;
        setup.replan(&s.pipe);
    } else if setup.expanded && setup.client.file().is_some() {
        setup.expanded = false;
    } else {
        return false;
    }
    true
}

pub fn connect_button(key: &'static str) -> El {
    Button::new(t("Connect an agent"))
        .variant(ButtonVariant::Neutral)
        .on_press(|s: &mut Ink, tx: &mut Tx| open(s, Panel::Connect, tx))
        .build(&kit())
        .key(key)
}

fn quote(value: &str) -> String {
    let escape = if cfg!(windows) { "''" } else { "'\"'\"'" };
    format!("'{}'", value.replace('\'', escape))
}

struct Snippet {
    source: String,
    highlights: Vec<Highlight>,
}

impl Snippet {
    fn shell(cli: &str, path: &str, pipe: &str) -> Self {
        let mut source = format!("{cli} mcp add");
        let mut highlights = vec![(0..source.len(), Syntax::Function.into())];
        let mut argument = |value: &str, kind: Syntax| {
            source.push(' ');
            let start = source.len();
            source.push_str(value);
            highlights.push((start..source.len(), kind.into()));
        };
        if cli == "claude" {
            argument("--scope", Syntax::Keyword);
            argument("local", Syntax::Parameter);
        }
        argument("ink", Syntax::Parameter);
        argument("--", Syntax::Keyword);
        argument(&quote(path), Syntax::String);
        if pipe != "ink" {
            argument("--pipe", Syntax::Keyword);
            argument(&quote(pipe), Syntax::String);
        }
        Self { source, highlights }
    }

    fn json(source: String) -> Self {
        let mut highlights = Vec::new();
        // The T3 request precedes the JSON. Only color the configuration.
        let mut chars = source.char_indices().skip_while(|&(_, c)| c != '{');
        while let Some((start, c)) = chars.next() {
            match c {
                '"' => {
                    while let Some((i, c)) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                            }
                            '"' => {
                                let kind = if source[i + 1..].trim_start().starts_with(':') {
                                    Syntax::Property
                                } else {
                                    Syntax::String
                                };
                                highlights.push((start..i + 1, kind.into()));
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                't' | 'f' => {
                    let literal = if c == 't' { "true" } else { "false" };
                    if source[start..].starts_with(literal) {
                        highlights.push((start..start + literal.len(), Syntax::Number.into()));
                    }
                }
                _ => {}
            }
        }
        Self { source, highlights }
    }

    fn preview(self, style: TextStyle) -> El {
        let k = &*kit();
        let theme = SyntaxTheme::from_kit(k);
        col()
            .w_full()
            .px(10.)
            .py(6.)
            .min_h(36.)
            .justify_center()
            .fill(k.c.bg_base)
            .child(
                rich(self.source, theme.spans(&self.highlights, 0))
                    .font(style)
                    .w_full()
                    .wrap()
                    .selectable(true),
            )
    }
}

impl Client {
    fn name(self) -> &'static str {
        match self.file() {
            Some(client) => client.name(),
            None if self == Self::T3 => "T3 Code",
            None => t("Other clients"),
        }
    }

    /// The client whose own file Ink can change, if it has one Ink knows.
    fn file(self) -> Option<ink_connect::Client> {
        use ink_connect::Client as File;
        Some(match self {
            Self::T3 | Self::Json => return None,
            Self::Codex => File::Codex,
            Self::Claude => File::ClaudeCode,
            Self::Cursor => File::Cursor,
            Self::OpenCode => File::OpenCode,
            Self::Gemini => File::GeminiCli,
            Self::Desktop => File::ClaudeDesktop,
            Self::Kiro => File::Kiro,
            Self::Zed => File::Zed,
        })
    }

    fn directions(self) -> String {
        let mut instructions = t(self.instructions()).to_owned();
        if matches!(self, Self::Codex | Self::Claude) {
            instructions.push(' ');
            instructions.push_str(t(if cfg!(windows) {
                "Use PowerShell."
            } else {
                "Use Terminal."
            }));
        }
        instructions
    }

    fn instructions(self) -> &'static str {
        match self {
            Self::T3 => {
                "Paste this request into a T3 Code thread in the project where you want to use Ink."
            }
            Self::Codex => "Run this command to add Ink to your Codex user configuration.",
            Self::Claude => {
                "Run this command in your project folder. It adds Ink to Claude Code for this project only."
            }
            Self::Cursor => {
                "Merge this entry into .cursor/mcp.json in your project, then enable Ink in Cursor’s MCP settings."
            }
            Self::OpenCode => "Merge this entry into opencode.json at the root of your project.",
            Self::Gemini => {
                "Merge this entry into .gemini/settings.json in your project or home folder."
            }
            Self::Desktop => {
                "In Claude Desktop, open Settings, Developer and Edit Config, then merge this entry."
            }
            Self::Kiro => {
                "Merge this entry into .kiro/settings/mcp.json in your project or home folder."
            }
            Self::Zed => "Merge this entry into Zed’s settings file.",
            Self::Json => {
                "Add ink to your client’s mcpServers object. For manual setup, use stdio with the command and arguments in the JSON."
            }
        }
    }

    fn copy_label(self) -> &'static str {
        match self {
            Self::T3 => "Copy request",
            Self::Codex | Self::Claude => "Copy command",
            _ => "Copy JSON",
        }
    }

    fn snippet(self, path: &str, pipe: &str) -> Snippet {
        let args: &[&str] = if pipe == "ink" {
            &[]
        } else {
            &["--pipe", pipe]
        };
        let server = json!({"command": path, "args": args});
        let source = match self {
            Self::T3 => tf(
                "Add a project MCP server named ink using t3_mcp_server_update with this stdio configuration. Keep all other servers unchanged.\n{0}",
                &[&server.to_string()],
            ),
            Self::Codex => return Snippet::shell("codex", path, pipe),
            Self::Claude => return Snippet::shell("claude", path, pipe),
            Self::OpenCode => {
                let command: Vec<_> = std::iter::once(path).chain(args.iter().copied()).collect();
                let local = json!({"type": "local", "command": command, "enabled": true});
                format!("{{\n  \"mcp\": {{\n    \"ink\": {local}\n  }}\n}}")
            }
            Self::Zed => format!("{{\n  \"context_servers\": {{\n    \"ink\": {server}\n  }}\n}}"),
            Self::Cursor | Self::Gemini | Self::Desktop | Self::Kiro | Self::Json => {
                format!("{{\n  \"mcpServers\": {{\n    \"ink\": {server}\n  }}\n}}")
            }
        };
        Snippet::json(source)
    }
}

fn locate(_: &mut Ink, tx: &mut Tx) {
    tx.open_files(
        FileDialogOptions {
            title: t("Locate ink-mcp").into(),
            ..Default::default()
        },
        |s: &mut Ink, result, _| {
            let setup = &mut s.ext.settings.connection;
            match result {
                Ok(Some(paths)) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    let name = format!("ink-mcp{}", env::consts::EXE_SUFFIX);
                    if path.file_name().is_some_and(|file| file == name.as_str()) && path.is_file()
                    {
                        setup.adapter = Some(path);
                        setup.look(&s.pipe);
                    } else {
                        setup.error = Some(tf("Select the {0} executable.", &[&name]));
                    }
                }
                Ok(None) => {}
                Err(error) => setup.error = Some(error.to_string()),
            }
        },
    );
}

fn copy(s: &mut Ink, tx: &mut Tx) {
    let setup = &s.ext.settings.connection;
    let Some(path) = &setup.adapter else { return };
    let client = setup.client;
    tx.copy_then(
        client.snippet(&files::display(path), &s.pipe).source,
        move |s: &mut Ink, result, _| {
            let setup = &mut s.ext.settings.connection;
            if setup.client != client {
                return;
            }
            match result {
                Ok(()) => {
                    setup.copied = true;
                    setup.error = None;
                }
                Err(rune::CopyError::Superseded) => {}
                Err(error) => {
                    setup.copied = false;
                    setup.error = Some(error.to_string());
                }
            }
        },
    );
}

fn choose(s: &mut Ink, client: Client) {
    s.ext.settings.connection.select(client, &s.pipe);
}

/// Which client to show instructions for during first run.
pub fn picker(s: &Ink) -> El {
    let labels: Vec<_> = FIRST
        .iter()
        .map(|id| match id {
            Client::Json => "JSON",
            _ => id.name(),
        })
        .collect();
    let client = s.ext.settings.connection.client;
    SegmentedControl::new(&labels, FIRST.iter().position(|id| *id == client))
        .key("connect/client")
        .label(t("MCP client"))
        .segment_size(102., 28.)
        .on_pick(|s: &mut Ink, index, _| choose(s, FIRST[index]))
        .width(None)
        .build(&kit())
}

/// Text sizes for `guide`.
pub struct Text {
    pub words: TextStyle,
    pub code: TextStyle,
}

/// How to add Ink to the chosen client, or how to find the adapter when it isn’t there.
pub fn guide(s: &Ink, sizes: &Text) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let guide = col().w_full().gap(8.);
    let guide = if let Some(path) = &setup.adapter {
        let copy = Button::new(t(if setup.copied {
            "Copied"
        } else {
            client.copy_label()
        }))
        .variant(ButtonVariant::Neutral)
        .on_press(copy)
        .build(k)
        .press_on_return()
        .key("connect/copy")
        .w(134.)
        .h(26.);
        let message = if s.server.is_some() && !s.at_home {
            t("Your agent can find the open design.").to_owned()
        } else {
            status(s).1
        };
        let directions = match client {
            Client::Codex if cfg!(windows) => {
                t("Run this command in PowerShell, then start a new Codex session.").to_owned()
            }
            Client::Codex => {
                t("Run this command in Terminal, then start a new Codex session.").to_owned()
            }
            Client::T3 => t("Paste the request into a T3 Code thread in your project.").to_owned(),
            _ => client.directions(),
        };
        guide
            .child(
                text(directions)
                    .font(sizes.words)
                    .color(k.c.text_muted)
                    .wrap(),
            )
            .child(
                client
                    .snippet(&files::display(path), &s.pipe)
                    .preview(sizes.code)
                    .key("connect/preview"),
            )
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.)
                    .child(
                        text(message)
                            .key("connect/status")
                            .role("status")
                            .font(sizes.words)
                            .color(k.c.text_muted)
                            .grow(1.)
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(copy),
            )
    } else {
        let missing = t(
            "Ink couldn’t find ink-mcp beside the editor. Locate the adapter or build it from the Ink checkout, then select it.",
        );
        guide
            .child(text(missing).font(sizes.words).wrap())
            .child(
                text("cargo build --workspace --locked")
                    .font(sizes.code)
                    .selectable(true),
            )
            .child(
                row().child(
                    Button::new(t("Locate ink-mcp"))
                        .on_press(locate)
                        .build(k)
                        .press_on_return()
                        .key("connect/locate"),
                ),
            )
    };
    guide.children(
        setup
            .error
            .as_ref()
            .map(|message| text(message).font(sizes.words).color(k.c.danger.fg).wrap()),
    )
}

/// Whether agents can reach the design on screen, as a colour for the mark’s tip and in words.
pub fn status(s: &Ink) -> (Color, String) {
    let k = &*kit();
    if s.at_home && tabs::is_empty(s) {
        let closed = t("Open a design to accept connections");
        return (k.c.text_faint, closed.to_owned());
    }
    if s.server.is_none() {
        return (k.c.danger.icon, t("Agents can’t connect").to_owned());
    }
    match canvas::others(s).filter(|p| !p.human).count() {
        0 if super::showing(s) == Some(Panel::Connect) => {
            (k.c.warning.icon, t("Waiting for connection").to_owned())
        }
        0 => (ink().tip, t("Ready for connections").to_owned()),
        count => {
            let status = super::tn(count, "{0} agent connected", "{0} agents connected");
            (ink().live, status)
        }
    }
}

pub(super) fn build(s: &Ink, layer: &mut Vec<El>) {
    let mut popups = Vec::new();
    layer.push(screen::page(s, &mut popups));
    layer.append(&mut popups);
}
