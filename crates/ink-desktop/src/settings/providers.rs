use ink_provider::{Driver, Provider};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, SegmentedControl, TextArea, TextInput};

use super::{change, close, prefs, t};
use crate::{chat::t3, state::Ink, theme::kit};

const DRIVERS: [(Driver, &str, &str); 3] = [
    (Driver::Codex, "Codex", "codex"),
    (Driver::Claude, "Claude Code", "claude"),
    (Driver::Acp, "Local ACP", ""),
];

#[derive(Default)]
pub(super) struct Editor {
    form: Option<Form>,
    removing: Option<String>,
}

#[derive(Default)]
struct Form {
    id: Option<String>,
    kind: usize,
    name: TextEdit,
    command: TextEdit,
    model: TextEdit,
    args: TextEdit,
}

impl Editor {
    pub fn configure(&mut self, provider: &Provider) {
        self.form = Some(Form::edit(provider));
        self.removing = None;
    }

    pub fn add(&mut self) {
        self.form.get_or_insert_default();
        self.removing = None;
    }
}

impl Form {
    fn edit(provider: &Provider) -> Self {
        Self {
            id: Some(provider.id.clone()),
            kind: DRIVERS.iter().position(|d| d.0 == provider.driver).unwrap(),
            name: TextEdit::new(&provider.name),
            command: TextEdit::new(&provider.executable),
            model: TextEdit::new(&provider.model),
            args: TextEdit::new(&provider.args.join("\n")),
        }
    }

    fn name(&self) -> &str {
        match self.name.text.trim() {
            "" => DRIVERS[self.kind].1,
            value => value,
        }
    }

    fn executable(&self) -> &str {
        match self.command.text.trim() {
            "" => DRIVERS[self.kind].2,
            value => value,
        }
    }

    fn error(&self) -> Option<&'static str> {
        if self.executable().is_empty() {
            return Some("Enter the name or full path of a local ACP executable.");
        }
        if prefs()
            .providers
            .iter()
            .any(|p| Some(&p.id) != self.id.as_ref() && p.name.eq_ignore_ascii_case(self.name()))
        {
            return Some("Choose a different name for this provider.");
        }
        None
    }
}

fn form(s: &mut Ink) -> &mut Form {
    s.ext.settings.providers.form.as_mut().unwrap()
}

fn save(s: &mut Ink, tx: &mut Tx) {
    let f = form(s);
    if f.error().is_some() {
        return;
    }
    let driver = DRIVERS[f.kind].0;
    let provider = Provider {
        id: f
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        driver,
        name: f.name().to_owned(),
        executable: f.executable().to_owned(),
        model: f.model.text.trim().to_owned(),
        args: if driver == Driver::Acp {
            f.args
                .text
                .lines()
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        },
    };
    change(|prefs| {
        if let Some(slot) = prefs.providers.iter_mut().find(|p| p.id == provider.id) {
            *slot = provider.clone();
        } else {
            prefs.providers.push(provider.clone());
        }
    });
    if s.chat.is_open() && !s.at_home {
        close(s);
        s.chat.choose(&provider);
        crate::chat::open(s, tx);
    } else {
        s.ext.settings.providers.form = None;
    }
}

fn field(
    value: &TextEdit,
    key: &'static str,
    label: &'static str,
    hint: &str,
    edit: fn(&mut Form) -> &mut TextEdit,
) -> El {
    let k = &*kit();
    col()
        .w_full()
        .gap(5.)
        .child(text(t(label)).font(k.ty.ui_medium))
        .child(
            TextInput::new(value)
                .label(t(label))
                .placeholder(hint)
                .width(None)
                .on_edit(move |s: &mut Ink| edit(form(s)))
                .on_submit(save)
                .build(k)
                .key(key),
        )
}

fn editor(f: &Form) -> El {
    let k = &*kit();
    let (driver, default_name, command) = DRIVERS[f.kind];
    let labels = DRIVERS.map(|d| t(d.1));
    let picker = SegmentedControl::new(&labels, Some(f.kind))
        .key("providers/type")
        .label(t("Provider type"))
        .width(None)
        .on_pick(|s: &mut Ink, kind, _| {
            let f = form(s);
            if f.kind != kind {
                if f.name.text == DRIVERS[f.kind].1 {
                    f.name = TextEdit::default();
                }
                f.kind = kind;
                f.command = TextEdit::default();
                f.model = TextEdit::default();
            }
        })
        .build(k);
    let note = t(
        "Ink runs this program when you send a message. Use a trusted program and sign in to it first.",
    );
    let hint = if command.is_empty() {
        "opencode"
    } else {
        command
    };
    let mut body = col()
        .w_full()
        .gap(14.)
        .px(16.)
        .pb(14.)
        .child(picker)
        .child(text(note).font(k.ty.ui).color(k.c.text_muted).wrap())
        .child(field(
            &f.name,
            "providers/name",
            "Name",
            default_name,
            |f| &mut f.name,
        ))
        .child(field(
            &f.command,
            "providers/executable",
            "Executable",
            hint,
            |f| &mut f.command,
        ));
    if driver == Driver::Acp {
        body = body.child(
            col()
                .w_full()
                .gap(5.)
                .child(text(t("Arguments · one per line")).font(k.ty.ui_medium))
                .child(
                    TextArea::new(&f.args)
                        .label(t("Arguments"))
                        .placeholder("acp")
                        .return_inserts_newline(true)
                        .width(None)
                        .auto_grow(2, 4)
                        .on_edit(|s: &mut Ink| &mut form(s).args)
                        .build(k)
                        .key("providers/args"),
                )
                .child(
                    text(t("Saved as plain text. Keep secrets out of arguments."))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    }
    body.child(field(
        &f.model,
        "providers/model",
        "Model",
        t("Provider default"),
        |f| &mut f.model,
    ))
    .children(
        f.error()
            .map(|message| text(t(message)).font(k.ty.ui).color(k.c.danger.fg).wrap()),
    )
    .children(f.id.is_some().then(|| {
        text(t("Changing a provider ends its chats in all tabs."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
    }))
}

fn discovered(s: &Ink, provider: &Provider, detail: &str) -> El {
    let k = &*kit();
    let mut item = row().w_full().items_center().gap(8.).child(
        col()
            .grow(1.)
            .min_w(0.)
            .gap(3.)
            .child(text(&provider.name).font(k.ty.ui_medium).truncate())
            .child(
                text(detail)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .help(detail),
            ),
    );
    if !s.at_home {
        let provider = provider.clone();
        let key = format!("providers/chat/{}", provider.id);
        item = item.child(
            Button::new(t("Chat"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    close(s);
                    s.chat.select(&provider);
                    crate::chat::open(s, tx);
                })
                .build(k)
                .key(key),
        );
    }
    item
}

fn list(s: &Ink) -> El {
    let k = &*kit();
    let saved = prefs();
    let t3 = &s.ext.settings.t3;
    let mut body = col().w_full().px(16.).gap(12.).pb(12.).child(
        row()
            .w_full()
            .items_center()
            .child(text(t("Local programs")).font(k.ty.ui_medium))
            .child(el().grow(1.))
            .child(
                Button::new(t("Add provider"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(|s: &mut Ink| s.ext.settings.providers.add())
                    .build(k)
                    .key("providers/add"),
            ),
    );
    if !saved.providers.is_empty() {
        body = body.child(
            text(t("Configured"))
                .font(k.ty.small_medium)
                .color(k.c.text_muted),
        );
    }
    for provider in &saved.providers {
        let p = provider.clone();
        let id = p.id.clone();
        let removing = s.ext.settings.providers.removing.as_ref() == Some(&id);
        let detail = if removing {
            t("End chats in all tabs?").to_owned()
        } else if p.model.is_empty() {
            p.executable.clone()
        } else {
            format!("{} · {}", p.executable, p.model)
        };
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(3.)
                        .child(text(&p.name).font(k.ty.ui_medium).truncate())
                        .child(
                            text(detail)
                                .font(k.ty.small)
                                .color(k.c.text_muted)
                                .truncate(),
                        ),
                )
                .child(
                    Button::new(t(if removing { "Cancel" } else { "Edit" }))
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut Ink| {
                            let page = &mut s.ext.settings.providers;
                            page.removing = None;
                            if !removing {
                                page.form = Some(Form::edit(&p));
                            }
                        })
                        .build(k),
                )
                .child(
                    Button::new(t("Remove"))
                        .variant(if removing {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_press(move |s: &mut Ink| {
                            let page = &mut s.ext.settings.providers;
                            if removing {
                                change(|prefs| prefs.providers.retain(|p| p.id != id));
                                page.removing = None;
                            } else {
                                page.removing = Some(id.clone());
                            }
                        })
                        .build(k),
                ),
        );
    }
    let mut installed = t3.installed(&saved.providers).peekable();
    if installed.peek().is_some() {
        body = body.child(
            text(t("Installed"))
                .font(k.ty.small_medium)
                .color(k.c.text_muted),
        );
        for p in installed {
            body = body.child(discovered(s, p, &p.executable));
        }
    }
    if !t3.entries.is_empty() || ink_provider::t3::connected() || t3.error.is_some() {
        body = body
            .child(
                row()
                    .w_full()
                    .items_center()
                    .child(text(t("T3 Code")).font(k.ty.ui_medium))
                    .child(el().grow(1.))
                    .child(t3::action(s, "providers/t3")),
            )
            .child(
                text(t3.hint())
                    .font(k.ty.ui)
                    .color(if t3.error.is_some() {
                        k.c.danger.fg
                    } else {
                        k.c.text_muted
                    })
                    .wrap(),
            );
        for entry in &t3.entries {
            let p = &entry.provider;
            body = body.child(discovered(s, p, p.id.trim_start_matches("t3:")));
        }
    }
    body
}

pub(super) fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let page = &s.ext.settings.providers;
    let dialog = if let Some(f) = &page.form {
        let title = if f.id.is_some() {
            "Edit provider"
        } else {
            "Add provider"
        };
        Dialog::new("provider-editor", t(title))
            .child(editor(f))
            .footer(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.)
                    .child(el().grow(1.))
                    .child(
                        Button::new(t("Cancel"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut Ink| {
                                if s.ext.settings.t3.all(&prefs().providers).next().is_none() {
                                    close(s);
                                } else {
                                    s.ext.settings.providers.form = None;
                                }
                            })
                            .build(k),
                    )
                    .child(
                        Button::new(t("Save"))
                            .variant(ButtonVariant::Contrast)
                            .disabled(f.error().is_some())
                            .on_press(save)
                            .build(k)
                            .key("providers/save"),
                    ),
            )
    } else {
        Dialog::new("providers", t("Chat providers")).child(list(s))
    };
    dialog
        .open(true)
        .width(440.)
        .fit()
        .body_scrollable(true)
        .on_close(close)
        .build(k, layer);
}
