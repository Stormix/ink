//! Connection instructions only. The harness owns its MCP configuration.

use std::{env, path::PathBuf};

use rune::{Color, El, FileDialogOptions, ScrollSpec, TextStyle, Tx, col, rich, row, text};
use rune_kit::syntax::{Highlight, Syntax, SyntaxTheme};
use rune_kit::{Button, ButtonVariant, Dialog, SegmentedControl};
use serde_json::json;

use super::{Panel, close, open, t, tf};
use crate::{
    brand, canvas, files,
    state::Ink,
    theme::{ink, kit},
};

/// The dialog's width with the illustration, which narrow windows leave out.
const ILLUSTRATED: f32 = 880.;

#[derive(Default, Clone, Copy, PartialEq)]
enum Client {
    #[default]
    T3,
    Codex,
    Claude,
    Cursor,
    OpenCode,
    Json,
}

const CLIENTS: &[(Client, &str)] = &[
    (Client::T3, "T3 Code"),
    (Client::Codex, "Codex"),
    (Client::Claude, "Claude Code"),
    (Client::Cursor, "Cursor"),
    (Client::OpenCode, "OpenCode"),
    (Client::Json, "JSON"),
];

#[derive(Default)]
pub(super) struct Setup {
    client: Client,
    adapter: Option<PathBuf>,
    copied: bool,
    error: Option<String>,
}

impl Setup {
    pub fn refresh(&mut self) {
        self.copied = false;
        self.error = None;
        if !self.adapter.as_ref().is_some_and(|p| p.is_file()) {
            self.adapter = env::current_exe()
                .ok()
                .map(|p| p.with_file_name(format!("ink-mcp{}", env::consts::EXE_SUFFIX)))
                .filter(|p| p.is_file());
        }
    }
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
        // The localized T3 request precedes the JSON. Only color the configuration.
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

    fn view(self) -> El {
        let theme = SyntaxTheme::from_kit(&kit());
        rich(self.source, theme.spans(&self.highlights, 0))
    }
}

impl Client {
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
            Self::Json => {
                "Add ink to your client’s mcpServers object. For manual setup, use stdio with the command and arguments below."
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
            Self::Cursor | Self::Json => {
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
                        setup.copied = false;
                        setup.error = None;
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
                Err(error) => setup.error = Some(error.to_string()),
            }
        },
    );
}

/// Which client to show instructions for.
pub fn picker(s: &Ink) -> El {
    let client = s.ext.settings.connection.client;
    let labels: Vec<_> = CLIENTS.iter().map(|(_, name)| *name).collect();
    SegmentedControl::new(&labels, CLIENTS.iter().position(|(id, _)| *id == client))
        .key("connect/client")
        .label(t("MCP client"))
        .width(None)
        .on_pick(|s: &mut Ink, index, _| {
            let setup = &mut s.ext.settings.connection;
            setup.client = CLIENTS[index].0;
            setup.copied = false;
            setup.error = None;
        })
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
    let guide = col().w_full().gap(10.);
    let guide = if let Some(path) = &setup.adapter {
        let mut instructions = t(client.instructions()).to_owned();
        if matches!(client, Client::Codex | Client::Claude) {
            instructions.push(' ');
            instructions.push_str(t(if cfg!(windows) {
                "Use PowerShell."
            } else {
                "Use Terminal."
            }));
        }
        let copy = Button::new(t(if setup.copied {
            "Copied"
        } else {
            client.copy_label()
        }))
        .variant(ButtonVariant::Contrast)
        .on_press(copy)
        .build(k)
        .key("connect/copy");
        guide
            .child(text(instructions).font(sizes.words).wrap())
            .child(
                col()
                    .w_full()
                    .padding(14.)
                    .gap(12.)
                    .items_start()
                    .radius(k.radius.md)
                    .fill(ink().field)
                    .border(1., k.c.border_base)
                    .child(
                        client
                            .snippet(&files::display(path), &s.pipe)
                            .view()
                            .font(sizes.code)
                            .w_full()
                            .wrap()
                            .selectable(true),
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
    if s.at_home {
        let closed = t("Open a design to accept connections");
        return (k.c.text_faint, closed.to_owned());
    }
    if s.server.is_none() {
        return (k.c.danger.icon, t("Agents can’t connect").to_owned());
    }
    match canvas::others(s).count() {
        0 => (ink().tip, t("Ready for connections").to_owned()),
        count => {
            let status = super::tn(count, "{0} agent connected", "{0} agents connected");
            (ink().live, status)
        }
    }
}

pub(super) fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let heading = col()
        .gap(4.)
        .child(
            text(t("Connect an agent"))
                .font(TextStyle::new(16., 600.).lh(22.))
                .color(k.c.text_base),
        )
        .child(
            text(t("Only connect trusted clients. Agents can read open designs in the same pipe group and may edit them if allowed."))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        );
    let mut body = col()
        .w_full()
        .px(24.)
        .pt(24.)
        .pb(18.)
        .gap(18.)
        .child(heading)
        .child(picker(s))
        .child(guide(
            s,
            &Text {
                words: k.ty.ui_medium,
                code: k.ty.mono,
            },
        ));
    if s.ext.settings.connection.adapter.is_some() {
        let check = t(
            "Keep a design open in Ink. Start a new agent session and ask it to call get_state to list open designs. Its name should appear in the Agents menu.",
        );
        body = body.child(
            col()
                .gap(4.)
                .child(text(t("Check the connection")).font(k.ty.ui_medium))
                .child(text(check).font(k.ty.ui).color(k.c.text_muted).wrap()),
        );
    }
    let (tip, status) = status(s);
    let footer = row()
        .w_full()
        .shrink_by(0.)
        .px(24.)
        .py(14.)
        .items_center()
        .gap(9.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(brand::mark(18., tip))
        .child(
            text(status)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
        .child(
            Button::new(t("Close"))
                .variant(ButtonVariant::Neutral)
                .on_press(close)
                .build(k)
                .key("connect/close"),
        );
    let (width, height) = rune::memo::window_size().unwrap_or_default();
    let height = (height - 72.).clamp(320., 570.);
    let illustrated = width >= ILLUSTRATED + 32.;
    let form = col()
        .grow(1.)
        .min_w(0.)
        .h_full()
        .child(
            k.scroll_bar(
                col()
                    .key("connect/body")
                    .w_full()
                    .h_full()
                    .scroll(ScrollSpec::default())
                    .child(body),
            )
            .grow(1.)
            .min_h(0.),
        )
        .child(footer);
    Dialog::new("agent-setup", t("Connect an agent"))
        .open(true)
        .width(if illustrated { ILLUSTRATED } else { 624. })
        .height(height)
        .header(false)
        .body_padded(false)
        .child(
            row()
                .w_full()
                .h(height)
                .children(illustrated.then(|| brand::connect_panel(height)))
                .child(form),
        )
        .on_close(close)
        .build(k, layer);
}
