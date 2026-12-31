mod catalog;

use crate::widgets::Button;
use ink_provider::{Driver, Provider};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog, SegmentedControl, TextArea};

use super::{
    change,
    preferences::{action, field, heading_with_action, setting_with_detail},
    prefs, t, tf,
};
use crate::{chat::t3, state::Ink, theme::kit};

const NAME: &str = "providers/name";
const ACTION_WIDTH: f32 = 142.;

const DRIVERS: [(Driver, &str, &str); 3] = [
    (Driver::Codex, "Codex", "codex"),
    (Driver::Claude, "Claude Code", "claude"),
    (Driver::Acp, "Local ACP", ""),
];

#[derive(Default)]
pub(super) struct Editor {
    form: Option<Form>,
    removing: Option<String>,
    catalog: catalog::Catalog,
}

#[derive(Default)]
struct Form {
    id: Option<String>,
    kind: usize,
    name: TextEdit,
    command: TextEdit,
    model: String,
    args: TextEdit,
}

impl Editor {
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
            model: provider.model.clone(),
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
            return Some("This name is taken. Choose a different name.");
        }
        None
    }
}

fn form(s: &mut Ink) -> &mut Form {
    s.ext.settings.providers.form.as_mut().unwrap()
}

pub(super) fn back(s: &mut Ink) -> bool {
    let page = &mut s.ext.settings.providers;
    page.form.take().is_some() || page.removing.take().is_some() || page.catalog.back()
}

fn save(s: &mut Ink, _: &mut Tx) {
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
        model: f.model.clone(),
        options: Default::default(),
        home: None,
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
    s.ext.settings.providers.form = None;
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
                f.model.clear();
            }
        })
        .build(k);
    let note = t(
        "Ink runs this program when you request models or send a message.\nUse a program you trust and sign in to it first.",
    );
    let hint = if command.is_empty() {
        "opencode"
    } else {
        command
    };
    let mut body = col()
        .w_full()
        .gap(16.)
        .px(24.)
        .child(picker)
        .child(text(note).font(k.ty.ui).color(k.c.text_muted).wrap())
        .child(field(
            &f.name,
            NAME,
            "Name",
            default_name,
            |s| &mut form(s).name,
            save,
        ))
        .child(field(
            &f.command,
            "providers/executable",
            "Executable",
            hint,
            |s| &mut form(s).command,
            save,
        ));
    if driver == Driver::Acp {
        body = body.child(
            col()
                .w_full()
                .gap(6.)
                .child(text(t("Arguments, one per line")).font(k.ty.ui_medium))
                .child(
                    TextArea::new(&f.args)
                        .label(t("Arguments"))
                        .placeholder("acp")
                        .return_inserts_newline(true)
                        .width(None)
                        .auto_grow(1, 4)
                        .on_edit(|s: &mut Ink| &mut form(s).args)
                        .build(k)
                        .key("providers/args"),
                )
                .child(
                    text(t(
                        "Ink saves arguments as plain text. Keep secrets out of them.",
                    ))
                    .font(k.ty.ui)
                    .mt(6.)
                    .color(k.c.text_muted)
                    .wrap(),
                ),
        );
    }
    body.children(f.error().map(|message| {
        text(t(message))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .role("alert")
            .wrap()
    }))
    .children(f.id.is_some().then(|| {
        text(t("Saving changes ends this provider’s chats in all tabs."))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap()
    }))
}

fn saved_provider(provider: &Provider, removing: bool) -> El {
    let k = &*kit();
    let id = provider.id.clone();
    let p = provider.clone();
    let detail = if removing {
        t("Removing this provider ends its chats in all tabs.").to_owned()
    } else if p.model.is_empty() {
        p.executable.clone()
    } else {
        format!("{}, {}", p.executable, p.model)
    };
    let edit = Button::new(t(if removing { "Cancel" } else { "Edit" }))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            let page = &mut s.ext.settings.providers;
            page.removing = None;
            if !removing {
                page.form = Some(Form::edit(&p));
                tx.focus(NAME, false);
            }
        })
        .build(k)
        .key(format!("providers/edit/{id}"))
        .label(tf(
            if removing {
                "Cancel removing {0}"
            } else {
                "Edit {0}"
            },
            &[&provider.name],
        ))
        .w(88.);
    let variant = if removing {
        ButtonVariant::Danger
    } else {
        ButtonVariant::Neutral
    };
    let remove = Button::new(t("Remove"))
        .variant(variant)
        .on_press(move |s: &mut Ink| {
            let page = &mut s.ext.settings.providers;
            if removing {
                if page.removing.as_ref() == Some(&id) {
                    change(|prefs| prefs.providers.retain(|p| p.id != id));
                    page.removing = None;
                }
            } else {
                page.removing = Some(id.clone());
            }
        })
        .build(&crate::theme::action_kit(variant))
        .key(format!("providers/remove/{}", provider.id))
        .label(tf("Remove {0}", &[&provider.name]))
        .w(100.);
    setting_with_detail(
        &provider.name,
        &detail,
        row().gap(8.).child(edit).child(remove),
    )
    .key(format!("providers/saved/{}", provider.id))
}

pub(super) fn list(s: &Ink) -> El {
    let saved = prefs();
    let t3 = &s.ext.settings.t3;
    let add = action("providers/add", "Add provider", None, |s, tx| {
        s.ext.settings.providers.add();
        tx.focus(NAME, false);
    })
    .w(ACTION_WIDTH);
    let mut body = col()
        .w_full()
        .children(
            (!s.at_home && crate::theme::ink().wet.is_none() && s.access.paused(&s.owner))
                .then(|| crate::chat::pause_control(s).mb(20.)),
        )
        .child(heading_with_action("Local programs", Some(add)).pt(0.));
    for provider in &saved.providers {
        let removing = s.ext.settings.providers.removing.as_ref() == Some(&provider.id);
        body = body.child(saved_provider(provider, removing));
    }
    body = body.child(catalog::view(s, &saved.providers));
    let connected = ink_provider::t3::connected();
    let alone = !t3.entries.is_empty() && !t3.detours() && !connected;
    let hint = if alone {
        t("Ink starts these programs itself. T3 Code doesn’t need to be open.")
    } else if connected && crate::tabs::t3_busy(s) {
        t("Finish or stop active T3 Code replies before disconnecting.")
    } else {
        t3.hint()
    };
    let control = if alone {
        el()
    } else {
        t3::action(s, "providers/t3").w(ACTION_WIDTH)
    };
    body = body.child(setting_with_detail("T3 Code", hint, control));
    for entry in &t3.entries {
        let p = &entry.provider;
        let detail = entry.detour.as_ref().unwrap_or(&p.executable);
        body = body.child(
            setting_with_detail(&p.name, detail, el()).key(format!("providers/entry/{}", p.id)),
        );
    }
    body
}

/// The form for one provider over the current program list.
pub(super) fn form_dialog(s: &Ink, layer: &mut Vec<El>) -> bool {
    let k = &*kit();
    let Some(f) = &s.ext.settings.providers.form else {
        return false;
    };
    let title = if f.id.is_some() {
        "Edit provider"
    } else {
        "Add provider"
    };
    let cancel = |s: &mut Ink| s.ext.settings.providers.form = None;
    Dialog::new("providers", t(title))
        .focus_return(f.id.as_ref().map_or_else(
            || {
                if s.ext.settings.providers.catalog.in_setup() {
                    "providers/path".into()
                } else {
                    "providers/add".into()
                }
            },
            |id| format!("providers/edit/{id}"),
        ))
        .child(editor(f).key("providers/form"))
        .footer(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(el().grow(1.))
                .child(
                    Button::new(t("Cancel"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(cancel)
                        .build(k)
                        .key("providers/cancel"),
                )
                .child(
                    Button::new(t("Save"))
                        .variant(ButtonVariant::Contrast)
                        .disabled(f.error().is_some())
                        .on_press(save)
                        .build(k)
                        .w(98.)
                        .key("providers/save"),
                ),
        )
        .open(true)
        .width(552.)
        .fit()
        .body_scrollable(true)
        .on_close(cancel)
        .build(k, layer);
    true
}
