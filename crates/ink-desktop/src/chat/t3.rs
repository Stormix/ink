//! Window-wide provider discovery and T3 sign-in. Conversations stay on their own tabs.
use std::borrow::Cow;

use crate::widgets::Button;
use ink_provider::{
    Driver, Provider,
    models::{self, Model},
    t3,
};
use rune::El;
use rune_kit::ButtonVariant;

pub(crate) use super::picker::refresh as check_models;

use crate::{
    settings::{self, Panel, Section, prefs, t},
    state::Ink,
    tabs,
    theme::kit,
};

#[derive(Default)]
pub struct State {
    pub entries: Vec<Entry>,
    installed: Vec<Provider>,
    codex: Vec<Model>,
    claude: Vec<Model>,
    pub(super) queried: Vec<Entry>,
    pub(super) loading: Option<Provider>,
    pub(super) failed: Option<Provider>,
    pub scanning: bool,
    scanned: bool,
    login: Option<t3::SignIn>,
    attempt: u64,
    disconnecting: bool,
    pub error: Option<String>,
}

pub struct Entry {
    pub provider: Provider,
    pub models: Vec<Model>,
    /// Why messages go through T3 Code, when Ink can't start the program itself.
    pub detour: Option<String>,
}

pub enum ModelCheck {
    Unchecked,
    Loading,
    Failed,
    Listed(usize),
}

impl Entry {
    pub(super) fn new(instance: t3::Instance) -> Self {
        Self {
            provider: instance.provider(),
            models: instance.models,
            detour: instance.direct.err(),
        }
    }
}

impl State {
    pub fn checking(&self) -> bool {
        self.loading.is_some() || self.scanning
    }

    pub fn model_check(&self, provider: &Provider) -> ModelCheck {
        if self
            .loading
            .as_ref()
            .is_some_and(|p| p.same_connection(provider))
        {
            ModelCheck::Loading
        } else if self
            .failed
            .as_ref()
            .is_some_and(|p| p.same_connection(provider))
        {
            ModelCheck::Failed
        } else if let Some(entry) = self
            .queried
            .iter()
            .find(|e| e.provider.same_connection(provider))
        {
            ModelCheck::Listed(entry.models.len())
        } else {
            ModelCheck::Unchecked
        }
    }

    pub fn installed<'a>(&'a self, saved: &'a [Provider]) -> impl Iterator<Item = &'a Provider> {
        self.installed
            .iter()
            .filter(move |found| !saved.iter().any(|p| super::installed::configured(found, p)))
    }

    /// Every provider whose program Ink starts itself.
    pub(super) fn startable<'a>(
        &'a self,
        saved: &'a [Provider],
    ) -> impl Iterator<Item = &'a Provider> {
        self.all(saved).filter(|p| p.driver != Driver::T3)
    }

    pub(super) fn standalone<'a>(&'a self, saved: &'a [Provider]) -> Cow<'a, [Provider]> {
        let direct = self.entries.iter().any(|e| e.provider.driver != Driver::T3);
        if saved.is_empty() && !direct {
            return Cow::Borrowed(&self.installed);
        }
        if self.installed(saved).next().is_none() && !direct {
            return Cow::Borrowed(saved);
        }
        Cow::Owned(self.startable(saved).cloned().collect())
    }

    pub(super) fn entry(&self, provider: &Provider) -> Option<&Entry> {
        self.entries.iter().find(|e| e.provider.id == provider.id)
    }

    /// Whether any provider still needs a connection to T3 Code.
    pub fn detours(&self) -> bool {
        self.entries.iter().any(|e| e.provider.driver == Driver::T3)
    }

    pub fn all<'a>(&'a self, saved: &'a [Provider]) -> impl Iterator<Item = &'a Provider> {
        saved
            .iter()
            .chain(self.installed(saved))
            .chain(self.entries.iter().map(|e| &e.provider))
    }

    pub(super) fn models(&self, provider: &Provider) -> &[Model] {
        if let Some(entry) = self
            .queried
            .iter()
            .find(|e| e.provider.same_connection(provider))
        {
            return &entry.models;
        }
        if provider.from_t3() {
            return self.entry(provider).map_or(&[], |e| e.models.as_slice());
        }
        if !self
            .installed
            .iter()
            .any(|p| super::installed::configured(p, provider))
        {
            return &[];
        }
        match provider.driver {
            Driver::Codex => &self.codex,
            Driver::Claude => &self.claude,
            Driver::Acp | Driver::T3 => &[],
        }
    }

    pub(super) fn model(&self, provider: &Provider) -> Option<&Model> {
        self.models(provider)
            .iter()
            .find(|m| m.slug == provider.model)
    }

    pub fn hint(&self) -> &str {
        if let Some(message) = &self.error {
            message
        } else if self.login.is_some() {
            t("Choose Supervised in your browser, then return to Ink.")
        } else if self.disconnecting {
            t("Disconnecting from T3 Code…")
        } else if t3::connected() {
            t("T3 Code saves these chats in Scratch and manages their tools.")
        } else {
            t("Connect once and choose Supervised in T3 Code to use your existing sign-ins.")
        }
    }
}

/// Looks for providers unless that was done before.
pub(super) fn look(s: &mut Ink) {
    if !s.ext.settings.t3.scanned {
        refresh(s);
    }
}

pub fn refresh(s: &mut Ink) {
    let state = &mut s.ext.settings.t3;
    if state.scanning {
        return;
    }
    state.scanning = true;
    s.link.run(
        || {
            (
                super::installed::discover(),
                t3::discover(),
                models::codex(),
                models::claude(),
            )
        },
        |s, (installed, instances, codex, claude), tx| {
            let seen = super::conversation_shown(s);
            let state = &mut s.ext.settings.t3;
            state.scanning = false;
            state.scanned = true;
            state.installed = installed;
            state.codex = codex;
            state.claude = claude;
            let saved = prefs();
            state.queried.retain(|entry| {
                saved
                    .providers
                    .iter()
                    .chain(&state.installed)
                    .any(|p| p.same_connection(&entry.provider))
            });
            state.failed = None;
            state.entries = instances.into_iter().map(Entry::new).collect();
            s.chat.poll(
                &saved.providers,
                state,
                &s.link,
                &s.pipe,
                s.server.as_ref(),
                &s.access,
                seen,
            );
            // Nobody asked for this at launch, and the message box says when there is no provider.
            let stuck = s.chat.asked && s.chat.threads.is_empty() && s.chat.is_waiting();
            s.chat.asked = false;
            if stuck && !s.at_home && !settings::is_open(s) {
                settings::open(s, Panel::Settings(Section::Agents), tx);
            }
        },
    );
}

pub fn connect(s: &mut Ink) {
    let state = &mut s.ext.settings.t3;
    if state.login.is_some() || state.disconnecting || t3::connected() {
        return;
    }
    state.error = None;
    state.attempt += 1;
    let attempt = state.attempt;
    let browser = s.link.clone();
    let result = s.link.clone();
    let login = t3::authorize(
        move |url| {
            browser.post(Box::new(move |s, tx| {
                let state = &mut s.ext.settings.t3;
                if state.attempt == attempt && state.login.is_some() && tx.open_url(&url).is_err() {
                    state.error = Some(t("Couldn’t open a browser to connect to T3 Code.").into());
                    state.login = None;
                }
            }))
        },
        move |outcome| {
            result.post(Box::new(move |s, tx| {
                let state = &mut s.ext.settings.t3;
                if state.attempt == attempt && state.login.take().is_some() {
                    state.error = outcome.err().map(|error| error.to_string());
                    let free = !settings::is_open(s) && !tx.text_focused();
                    if super::conversation_shown(s) && free {
                        tx.focus(super::panel::COMPOSER, false);
                    }
                }
            }))
        },
    );
    match login {
        Ok(login) => state.login = Some(login),
        Err(error) => state.error = Some(error.to_string()),
    }
}

fn disconnect(s: &mut Ink) {
    let state = &mut s.ext.settings.t3;
    state.disconnecting = true;
    state.error = None;
    s.link.run(t3::disconnect, |s, outcome, _| {
        let state = &mut s.ext.settings.t3;
        state.disconnecting = false;
        state.error = outcome.err().map(|e| e.to_string());
    });
}

pub fn action(s: &Ink, key: &'static str) -> El {
    let state = &s.ext.settings.t3;
    let button = if state.login.is_some() {
        Button::new(t("Cancel")).on_press(|s: &mut Ink| {
            s.ext.settings.t3.login = None;
        })
    } else if state.disconnecting || t3::connected() {
        Button::new(t("Disconnect"))
            .variant(ButtonVariant::Neutral)
            .disabled(state.disconnecting || tabs::t3_busy(s))
            .on_press(disconnect)
    } else {
        Button::new(t("Connect T3 Code"))
            .variant(ButtonVariant::Contrast)
            .on_press(connect)
    };
    let button = button.build(&kit()).key(key);
    if t3::connected() && tabs::t3_busy(s) {
        button.help(t(
            "Finish or stop active T3 Code replies before disconnecting.",
        ))
    } else {
        button
    }
}
