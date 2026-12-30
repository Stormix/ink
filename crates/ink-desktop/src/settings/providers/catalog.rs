use ink_provider::{
    Driver, Provider,
    program::{
        catalog::{AGENTS, Agent},
        managed,
    },
};
use rune::{El, Key, TextEdit, Tx, col, el, row};

use super::{ACTION_WIDTH, Form, action, setting_with_detail, t, t3, tf};
use crate::{
    icons,
    settings::tn,
    state::Ink,
    widgets::{mini, search_input, search_shell},
};

const SEARCH: &str = "providers/search";

#[derive(Default)]
pub(super) struct Catalog {
    open: bool,
    search: TextEdit,
    selected: Option<&'static Agent>,
    package: Option<managed::Package>,
    private_copy: bool,
    busy: bool,
}

impl Catalog {
    pub(super) fn in_setup(&self) -> bool {
        self.selected.is_some()
    }

    pub(super) fn back(&mut self) -> bool {
        if self.selected.take().is_some() {
            return true;
        }
        std::mem::take(&mut self.open)
    }

    fn select(&mut self, agent: &'static Agent) {
        self.selected = Some(agent);
        self.package = ink_owner::Library::default_root()
            .ok()
            .and_then(|root| managed::package(agent, &root));
        self.private_copy = self.package.as_ref().is_some_and(|p| p.path().exists());
    }
}

fn catalog(s: &mut Ink) -> &mut Catalog {
    &mut s.ext.settings.providers.catalog
}

pub(super) fn view(s: &Ink, saved: &[Provider]) -> El {
    let page = &s.ext.settings.providers.catalog;
    let state = &s.ext.settings.t3;
    if let Some(agent) = page.selected {
        return setup(page, state, agent, saved);
    }
    if page.open {
        return browse(page, state, saved);
    }
    let names = state
        .installed(saved)
        .map(|p| p.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let paths = state
        .installed(saved)
        .map(|p| p.executable.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let browse = action("providers/browse", "Browse agents", None, |s, tx| {
        catalog(s).open = true;
        tx.focus(SEARCH, false);
    })
    .w(ACTION_WIDTH);
    if names.is_empty() {
        setting_with_detail(
            "Agent setup",
            t("Find a local agent or get help installing one."),
            browse,
        )
    } else {
        setting_with_detail("Installed", &names, browse).help(paths)
    }
}

fn installed<'a>(state: &'a t3::State, agent: &Agent) -> Option<&'a Provider> {
    state
        .installed(&[])
        .find(|p| p.id.strip_prefix("local:") == Some(agent.command))
}

fn status(state: &t3::State, agent: &Agent, saved: &[Provider]) -> &'static str {
    let detected = installed(state, agent);
    t(if state.scanning {
        "Scanning…"
    } else if agent.saved(detected, saved).is_some() {
        "Saved path"
    } else if detected.is_some() {
        "Installed"
    } else {
        "Not found"
    })
}

fn clear(s: &mut Ink, tx: &mut Tx) {
    catalog(s).search = TextEdit::default();
    tx.focus(SEARCH, false);
}

fn scan(state: &t3::State) -> El {
    action("providers/scan", "Scan again", None, |s, _| t3::refresh(s))
        .disabled(state.checking())
        .w(ACTION_WIDTH)
}

fn browse(page: &Catalog, state: &t3::State, saved: &[Provider]) -> El {
    let input = search_input(&page.search, SEARCH, t("Find an agent"))
        .on_edit(|s: &mut Ink| &mut catalog(s).search)
        .on_input_key(|s: &mut Ink, e, tx| match e.key {
            Key::Escape => {
                if catalog(s).search.text.is_empty() {
                    catalog(s).back();
                    tx.focus("providers/browse", false);
                } else {
                    clear(s, tx);
                }
                true
            }
            Key::Enter => {
                if let Some(agent) = AGENTS.iter().find(|a| a.matches(&catalog(s).search.text)) {
                    catalog(s).select(agent);
                    tx.focus("providers/back", false);
                }
                true
            }
            _ => false,
        });
    let field = search_shell(input)
        .min_w(0.)
        .children((!page.search.text.is_empty()).then(|| {
            mini(
                "providers/clear".into(),
                &icons::CLOSE,
                "Clear search",
                clear,
            )
        }));
    let done = action("providers/done", "Done", None, |s, tx| {
        catalog(s).back();
        tx.focus("providers/browse", false);
    })
    .size(ACTION_WIDTH, crate::widgets::CONTROL)
    .shrink_by(0.);
    let mut list = col().w_full().key("providers/catalog").child(
        row()
            .w_full()
            .gap(8.)
            .items_center()
            .child(col().grow(1.).min_w(0.).child(field))
            .child(done),
    );
    let mut found = false;
    for agent in AGENTS.iter().filter(|a| a.matches(&page.search.text)) {
        found = true;
        let open = action(
            &format!("providers/setup/{}", agent.command),
            "Set up",
            None,
            move |s, tx| {
                catalog(s).select(agent);
                tx.focus("providers/back", false);
            },
        )
        .w(ACTION_WIDTH)
        .label(tf("Set up {0}", &[agent.name]));
        list = list.child(setting_with_detail(
            agent.name,
            status(state, agent, saved),
            open,
        ));
    }
    if !found {
        return list.child(setting_with_detail(
            "No matching agents",
            t("Try another name or use Add provider for a custom ACP program."),
            action("providers/show-all", "Show all", None, clear).w(ACTION_WIDTH),
        ));
    }
    list.child(setting_with_detail(
        "Installed another agent?",
        t("Ink looks for local programs without starting them."),
        scan(state),
    ))
}

fn setup(page: &Catalog, state: &t3::State, agent: &'static Agent, saved: &[Provider]) -> El {
    let detected = installed(state, agent);
    let custom = agent.saved(detected, saved);
    let connection = custom.or(detected);
    let back = action("providers/back", "Back to agents", None, |s, tx| {
        catalog(s).back();
        tx.focus(SEARCH, false);
    })
    .w(ACTION_WIDTH);
    let mut rows = col()
        .w_full()
        .key("providers/setup")
        .child(setting_with_detail(
            agent.name,
            status(state, agent, saved),
            back,
        ));
    if connection.is_none() {
        let guide = action(
            "providers/install-guide",
            "Installation guide",
            None,
            move |s, tx| {
                if let Err(error) = tx.open_url(agent.guide) {
                    s.fail(t("The page couldn’t be opened"), error.to_string());
                }
            },
        )
        .w(ACTION_WIDTH)
        .help(agent.guide);
        rows = rows.child(setting_with_detail(
            &tf("Install {0}", &[agent.name]),
            t("Follow the publisher’s instructions, then scan again."),
            guide,
        ));
    }
    if let Some(package) = &page.package
        && (connection.is_none() || page.private_copy)
    {
        rows = rows.child(private_copy(page, state, package));
    }
    let executable = connection.map_or(agent.command, |p| p.executable.as_str());
    let launch = std::iter::once(executable)
        .chain(agent.args.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    let custom = custom.cloned();
    let label = if custom.is_some() {
        "Edit path"
    } else {
        "Use another path"
    };
    let configure = action("providers/path", label, None, move |s, tx| {
        let page = &mut s.ext.settings.providers;
        let f = if let Some(p) = &custom {
            Form::edit(p)
        } else {
            Form {
                id: None,
                ..Form::edit(&agent.provider(agent.command.into()))
            }
        };
        page.removing = None;
        page.form = Some(f);
        tx.focus("providers/executable", false);
    })
    .w(ACTION_WIDTH);
    let login = login_command(agent, connection);
    let detail = tf(
        if cfg!(windows) && connection.is_some() {
            "Run {0} in PowerShell and follow the prompts."
        } else {
            "Run {0} in a terminal and follow the prompts."
        },
        &[&login],
    );
    let copy = action(
        "providers/copy-login",
        "Copy command",
        None,
        move |_, tx| {
            tx.copy(login.clone());
        },
    )
    .w(ACTION_WIDTH);
    let access = match agent.driver {
        Driver::Acp => "Ink declines interactive permission requests from ACP agents.",
        _ => "Set this agent’s access in Chat.",
    };
    rows = rows
        .child(setting_with_detail("Launch command", &launch, configure))
        .child(setting_with_detail("Sign in", &detail, copy))
        .child(setting_with_detail(
            "Permissions",
            t(access),
            if connection.is_some() {
                el()
            } else {
                scan(state)
            },
        ));
    if let Some(provider) = connection {
        rows = rows.child(models(state, provider));
    }
    rows
}

fn login_command(agent: &Agent, detected: Option<&Provider>) -> String {
    let mut command = match detected {
        Some(p) if cfg!(windows) => format!("& '{}'", p.executable.replace('\'', "''")),
        Some(p) => format!("'{}'", p.executable.replace('\'', "'\\''")),
        None => agent.command.to_owned(),
    };
    if !agent.login.is_empty() {
        command.push(' ');
        command.push_str(agent.login);
    }
    command
}

fn models(state: &t3::State, provider: &Provider) -> El {
    let detail = match state.model_check(provider) {
        t3::ModelCheck::Loading => t("Checking models…").to_owned(),
        t3::ModelCheck::Failed => t("No models returned. Sign in, check the launch command and try again.").to_owned(),
        t3::ModelCheck::Listed(count) => tn(
            count,
            "{0} model available in Chat. Sign-in and edit access are unconfirmed.",
            "{0} models available in Chat. Sign-in and edit access are unconfirmed.",
        ),
        t3::ModelCheck::Unchecked => t("Ink starts this program without sending a message. The check can’t confirm sign-in or edit access.").to_owned(),
    };
    let p = provider.clone();
    let check = action("providers/check", "Check models", None, move |s, _| {
        t3::check_models(s, &p)
    })
    .disabled(state.checking())
    .help(t(if provider.driver == Driver::Acp {
        "The agent may keep an empty session."
    } else {
        "Ink starts this program to list its models."
    }))
    .w(ACTION_WIDTH);
    setting_with_detail("Models", &detail, check)
}

fn private_copy(page: &Catalog, state: &t3::State, package: &managed::Package) -> El {
    let removing = page.private_copy;
    let detail = if removing {
        t("Remove only Ink’s verified copy of Claude Code. Your account settings and other installations stay in place.").to_owned()
    } else {
        tf(
            "Download Claude Code {0} ({1} MB) from downloads.claude.ai. Ink verifies the file and leaves your PATH unchanged.",
            &[managed::VERSION, &package.megabytes().to_string()],
        )
    };
    let label = match (page.busy, removing) {
        (false, false) => "Install for Ink",
        (true, false) => "Installing…",
        (false, true) => "Remove copy",
        (true, true) => "Removing…",
    };
    let package = package.clone();
    let button = action("providers/private-copy", label, None, move |s, _| {
        if catalog(s).busy {
            return;
        }
        catalog(s).busy = true;
        let package = package.clone();
        s.link.run(
            move || {
                let result = if removing { package.remove() } else { package.install() };
                (package, result, removing)
            },
            |s, (package, result, removing), _| {
                let page = catalog(s);
                page.busy = false;
                if page.package.as_ref().is_some_and(|p| p.path() == package.path()) {
                    page.private_copy = package.path().exists();
                }
                if result.is_err() {
                    if removing {
                        s.fail(t("Couldn’t remove Claude Code"), t("Close the program and try again. Ink leaves changed files in place.").to_owned());
                    } else {
                        s.fail(t("Couldn’t install Claude Code"), t("Check your connection and free space, or use the installation guide. Ink never replaces an existing file.").to_owned());
                    }
                }
                t3::refresh(s);
            },
        );
    }).disabled(page.busy || state.checking()).w(ACTION_WIDTH);
    setting_with_detail("Private copy for Ink", &detail, button)
}
