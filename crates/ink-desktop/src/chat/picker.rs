use super::{
    Thread,
    agent_menu::{action, back, check, close, header, item, sheet},
    handoff, t3,
};
use crate::widgets::Button;
use crate::{
    icons,
    icons::icon,
    settings::{self, prefs, t, tf},
    state::Ink,
    theme::{ink, kit, menu_kit},
    widgets::{keyboard_button, soft_button},
};
use ink_provider::{
    Driver, Provider,
    models::{Choice, Model, Options, Setting},
};
use rune::{El, Key, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, TextInput};

const SEARCH: &str = "models/search";
const LIST: &str = "models/list";
static FAVORITE: rune::Icon = rune::Icon {
    name: "ink-favorite",
    view: 24.,
    body: r#"<path fill="currentColor" d="M12 2L15.1 8L22 9L17 14L18.3 21L12 17.8L5.7 21L7 14L2 9L8.9 8Z"/>"#,
};

pub(super) enum Page {
    Roster,
    Agent,
    Access,
    Usage,
    NearLimit,
    Models,
    Details,
    Effort,
    Setting(String),
    Handoff(Box<handoff::Review>),
}

pub(super) struct Picker {
    pub(super) thread: u64,
    pub(super) page: Page,
    pub(super) access_preview: Option<super::Access>,
    source: Source,
    query: TextEdit,
    cursor: usize,
    options: Options,
}

#[derive(PartialEq, Clone)]
enum Source {
    Favorites,
    Provider(String),
}

struct Item<'a> {
    provider: &'a Provider,
    slug: &'a str,
    name: String,
}

impl Item<'_> {
    fn matches(&self, p: &Provider) -> bool {
        self.provider.id == p.id && self.slug == p.model
    }

    fn selected_options(&self, active: &Provider, edits: &Options) -> Options {
        let mut options = if self.matches(active) {
            active.options.clone()
        } else {
            Options::new()
        };
        for (id, value) in edits {
            if value.is_null() {
                options.remove(id);
            } else {
                options.insert(id.clone(), value.clone());
            }
        }
        options
    }

    fn favorite(&self, prefs: &settings::Prefs) -> bool {
        prefs
            .favorite_models
            .iter()
            .any(|(id, slug)| id == &self.provider.id && slug == self.slug)
    }
}

fn model_name(provider: &Provider, slug: &str, model: Option<&Model>) -> String {
    if slug.is_empty() {
        tf("{0} default", &[&provider.name])
    } else {
        model.map_or_else(|| slug.to_owned(), |m| m.name.clone())
    }
}

pub(super) fn label(state: &t3::State, provider: &Provider) -> String {
    let model = state.model(provider);
    let mut name = model_name(provider, &provider.model, model);
    if let Some(model) = model {
        for setting in &model.settings {
            let Some(value) = provider.options.get(&setting.id) else {
                continue;
            };
            if let Some(option) = setting.choices.iter().find(|o| &o.value == value)
                && (!option.default || setting.label == "Reasoning")
            {
                name.push_str(", ");
                name.push_str(if value.is_boolean() {
                    &setting.label
                } else {
                    &option.label
                });
            }
        }
    }
    name
}

impl Picker {
    pub(super) fn new(thread: &Thread, page: Page) -> Self {
        Self {
            thread: thread.id,
            page,
            access_preview: None,
            source: Source::Provider(thread.provider.id.clone()),
            query: TextEdit::default(),
            cursor: 0,
            options: Options::new(),
        }
    }

    fn items<'a>(
        &'a self,
        state: &'a t3::State,
        saved: &'a settings::Prefs,
        active: &'a Provider,
    ) -> Vec<Item<'a>> {
        let query = self.query.text.trim();
        let lower = query.to_lowercase();
        let mut items = Vec::new();
        for p in state.all(&saved.providers) {
            if let Source::Provider(id) = &self.source
                && p.id != *id
            {
                continue;
            }
            let models = state.models(p);
            let mut add = |slug: &'a str, model: Option<&Model>| {
                let item = Item {
                    provider: p,
                    slug,
                    name: if model.is_none() && !slug.is_empty() {
                        tf("Custom ID: {0}", &[slug])
                    } else {
                        model_name(p, slug, model)
                    },
                };
                if self.source == Source::Favorites && !item.favorite(saved) {
                    return;
                }
                if lower.is_empty()
                    || item.name.to_lowercase().contains(&lower)
                    || slug.to_lowercase().contains(&lower)
                    || p.name.to_lowercase().contains(&lower)
                {
                    items.push(item);
                }
            };
            if !p.from_t3() {
                add("", None);
                let mut extra = vec![p.model.as_str()];
                if active.id == p.id {
                    extra.push(&active.model);
                }
                extra.extend(
                    saved
                        .favorite_models
                        .iter()
                        .filter(|(id, _)| id == &p.id)
                        .map(|(_, m)| m.as_str()),
                );
                for (i, &slug) in extra.iter().enumerate() {
                    if !slug.is_empty()
                        && !extra[..i].contains(&slug)
                        && !models.iter().any(|m| m.slug == slug)
                    {
                        add(slug, None);
                    }
                }
            }
            for m in models {
                add(&m.slug, Some(m));
            }
            if !p.from_t3()
                && self.source != Source::Favorites
                && !query.is_empty()
                && !query.contains(char::is_whitespace)
                && items.is_empty()
            {
                items.push(Item {
                    provider: p,
                    slug: query,
                    name: tf("Custom ID: {0}", &[query]),
                });
            }
        }
        items
    }
}

pub(super) fn models(s: &mut Ink, tx: &mut Tx) {
    let Some(thread) = s.chat.threads.first() else {
        return;
    };
    let saved = prefs();
    let state = &s.ext.settings.t3;
    let provider = state
        .all(&saved.providers)
        .find(|p| p.id == thread.provider.id)
        .or_else(|| state.all(&saved.providers).next())
        .unwrap_or(&thread.provider);
    let source = Source::Provider(provider.id.clone());
    browse(s, source, tx);
}

pub(super) fn effort(model: Option<&Model>) -> Option<&Setting> {
    model?.settings.iter().find(|setting| is_effort(setting))
}

fn is_effort(setting: &Setting) -> bool {
    matches!(setting.id.as_str(), "reasoningEffort" | "effort")
        || matches!(setting.label.as_str(), "Reasoning" | "Effort")
}

fn label_for(setting: &Setting) -> &str {
    if is_effort(setting) {
        t("Effort")
    } else {
        t(&setting.label)
    }
}

pub(super) fn chosen<'a>(setting: &'a Setting, options: &Options) -> &'a str {
    let current = options.get(&setting.id);
    setting
        .choices
        .iter()
        .find(|c| current.map_or(c.default, |v| v == &c.value))
        .map_or(t("Default"), |c| t(&c.label))
}

pub(super) fn choose_effort(s: &mut Ink, tx: &mut Tx) {
    models(s, tx);
    go(s, Page::Effort, tx);
}

fn go(s: &mut Ink, page: Page, tx: &mut Tx) {
    let Some(picker) = &mut s.chat.picker else {
        return;
    };
    let key = if matches!(page, Page::Models) {
        SEARCH
    } else {
        "models/back"
    };
    picker.page = page;
    tx.focus(key, tx.by_keys());
}

fn browse(s: &mut Ink, source: Source, tx: &mut Tx) {
    let Some(thread) = s.chat.threads.first() else {
        return;
    };
    let mut picker = Picker::new(thread, Page::Models);
    picker.source = source;
    let saved = prefs();
    let items = picker.items(&s.ext.settings.t3, &saved, &thread.provider);
    let selected = items
        .iter()
        .position(|item| item.matches(&thread.provider))
        .or_else(|| {
            items
                .iter()
                .position(|item| item.slug == item.provider.model)
        });
    picker.cursor = selected.unwrap_or(0);
    tx.scroll_to_instant(LIST, 0., 0.);
    tx.scroll_into_view_in(LIST, format!("models/row/{}", picker.cursor));
    s.chat.picker = Some(picker);
    tx.focus(SEARCH, false);
}

fn select(s: &mut Ink, cursor: usize, tx: &mut Tx) {
    if let Some(picker) = &mut s.chat.picker {
        picker.cursor = cursor;
        picker.options.clear();
        tx.scroll_into_view_in(LIST, format!("models/row/{cursor}"));
        tx.focus(SEARCH, false);
    }
}

fn apply(s: &mut Ink, tx: &mut Tx) {
    let (Some(picker), Some(thread)) = (&s.chat.picker, s.chat.threads.first()) else {
        return;
    };
    if thread.id != picker.thread || thread.sending() || thread.parent.is_some() {
        return;
    }
    let saved = prefs();
    let items = picker.items(&s.ext.settings.t3, &saved, &thread.provider);
    let Some(item) = items.get(picker.cursor) else {
        return;
    };
    let mut next = item.provider.clone();
    next.model = item.slug.to_owned();
    next.options = item.selected_options(&thread.provider, &picker.options);
    if next == thread.provider && !thread.restored {
        return back(s, tx);
    }
    if !thread.turns.is_empty() || thread.restored {
        return handoff::open(s, next, tx);
    }
    s.chat.fresh(thread.access, thread.planning, true);
    let thread = s.chat.active();
    thread.name = next.name.clone();
    thread.provider = next;
    close(s, tx);
}

fn sources(state: &t3::State, saved: &settings::Prefs, picker: &Picker) -> El {
    let k = &*menu_kit();
    let mut tabs = row().w_full().h(26.).fill(ink().field);
    for (key, name, width) in [
        ("local", "Local", 64.),
        ("t3", "T3 Code", 76.),
        ("favorites", "Favorites", 84.),
    ] {
        let target = match key {
            "favorites" => Some(Source::Favorites),
            _ => state
                .all(&saved.providers)
                .find(|p| p.from_t3() == (key == "t3"))
                .map(|p| Source::Provider(p.id.clone())),
        };
        let active = match &picker.source {
            Source::Favorites => key == "favorites",
            Source::Provider(id) => key == if id.starts_with("t3:") { "t3" } else { "local" },
        };
        let color = if active {
            ink().on_row
        } else if target.is_none() {
            ink().context.text_off
        } else {
            k.c.text_muted
        };
        let mut tab = row()
            .size(width, 26.)
            .center()
            .child(text(t(name)).font(k.ty.ui).color(color).truncate());
        if active {
            tab = tab.fill(ink().row);
        }
        let unavailable = target.is_none();
        tabs = tabs.child(
            keyboard_button(k.interactive(tab))
                .key(format!("models/source/{key}"))
                .role("button")
                .label(t(name))
                .a11y_selected(active)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if !active && let Some(source) = &target {
                        browse(s, source.clone(), tx);
                    }
                })
                .disabled(unavailable),
        );
    }
    tabs
}

fn model_row(
    model: &Item<'_>,
    i: usize,
    selected: bool,
    saved: &settings::Prefs,
    favorites: bool,
) -> El {
    let k = &*menu_kit();
    let mut line = row()
        .key(format!("models/item/{}/{}", model.provider.id, model.slug))
        .w_full()
        .h(if favorites { 46. } else { 28. })
        .items_center()
        .pr(10.);
    if selected {
        line = line.fill(ink().row);
    }
    let mut words =
        col()
            .min_w(0.)
            .grow(1.)
            .gap(2.)
            .child(
                text(&model.name)
                    .font(k.ty.ui)
                    .truncate()
                    .color(if selected {
                        ink().on_row
                    } else {
                        k.c.text_base
                    }),
            );
    if favorites {
        let group = t(if model.provider.from_t3() {
            "T3 Code"
        } else {
            "Local"
        });
        words = words.child(
            text(format!("{group}, {}", model.provider.name))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    }
    let choice = keyboard_button(
        k.interactive(
            row()
                .h_full()
                .min_w(0.)
                .grow(1.)
                .items_center()
                .gap(8.)
                .pl(10.)
                .child(check(selected))
                .child(words),
        ),
    )
    .key(format!("models/row/{i}"))
    .role("button")
    .label(&model.name)
    .help(if model.slug.is_empty() {
        &model.name
    } else {
        model.slug
    })
    .a11y_selected(selected)
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        if !selected {
            select(s, i, tx);
        }
        go(s, Page::Details, tx);
    });
    let favorite = model.favorite(saved);
    let pair = (model.provider.id.clone(), model.slug.to_owned());
    let label = t(if favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    });
    let star = keyboard_button(k.interactive(row().size(26., 28.).center()))
        .key(format!("models/star/{i}"))
        .role("button")
        .label(label)
        .help(label)
        .a11y_selected(favorite)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            settings::change(|prefs| {
                prefs.favorite_models.retain(|p| p != &pair);
                if !favorite {
                    prefs.favorite_models.push(pair.clone());
                }
            });
            if favorites {
                select(s, 0, tx);
            }
        })
        .child(icon(if favorite { &FAVORITE } else { &icons::STAR }, 16.).color(k.c.icon_base));
    line.child(choice).child(star)
}

fn search(picker: &Picker, count: usize) -> El {
    let k = &*kit();
    let local = matches!(&picker.source, Source::Provider(id) if !id.starts_with("t3:"));
    TextInput::new(&picker.query)
        .width(None)
        .height(28.)
        .text_style(k.ty.ui)
        .leading_icon(&icons::SEARCH)
        .leading_icon_size(14.)
        .label(t("Search models"))
        .placeholder(t(if local {
            "Search or enter a model ID"
        } else {
            "Search models"
        }))
        .on_edit(|s: &mut Ink| &mut s.chat.picker.as_mut().unwrap().query)
        .on_change(|s: &mut Ink, tx| {
            select(s, 0, tx);
            tx.scroll_to_instant(LIST, 0., 0.);
        })
        .on_submit(apply)
        .on_key(move |s: &mut Ink, e, tx| {
            let Some(picker) = &s.chat.picker else {
                return false;
            };
            let cursor = match e.key {
                Key::Down => (picker.cursor + 1).min(count.saturating_sub(1)),
                Key::Up => picker.cursor.saturating_sub(1),
                Key::Escape => {
                    close(s, tx);
                    return true;
                }
                _ => return false,
            };
            if cursor != picker.cursor {
                select(s, cursor, tx);
            }
            true
        })
        .build(k)
        .key(SEARCH)
}

fn detail(text_value: &str) -> El {
    let k = &*kit();
    text(text_value)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .px(8.)
        .py(6.)
}

pub(crate) fn refresh(s: &mut Ink, provider: &Provider) {
    let state = &mut s.ext.settings.t3;
    if state.loading.is_some() || state.scanning {
        return;
    }
    let p = provider.clone();
    state.loading = Some(p.clone());
    state.failed = None;
    s.link.run(
        move || {
            let listed = p.id.strip_prefix(ink_provider::t3::PREFIX).and_then(|id| {
                let mut instances = ink_provider::t3::discover().into_iter();
                instances.find(|instance| instance.id == id)
            });
            let entry = match (listed, p.driver) {
                (Some(instance), _) => Some(t3::Entry::new(instance)),
                (None, Driver::T3) => None,
                (None, _) => ink_provider::models::query(&p)
                    .ok()
                    .map(|models| t3::Entry {
                        provider: p.clone(),
                        models,
                        detour: None,
                    }),
            };
            (p, entry)
        },
        |s, (provider, found), tx| {
            let state = &mut s.ext.settings.t3;
            state.loading = None;
            let Some(found) = found else {
                state.failed = Some(provider);
                return;
            };
            let saved = prefs();
            let focused = s.chat.picker.as_mut().zip(s.chat.threads.first()).filter(
                |(picker, thread)| {
                    picker.thread == thread.id
                        && matches!(
                            picker.page,
                            Page::Models | Page::Details | Page::Setting(_) | Page::Effort
                        )
                        && (picker.source == Source::Favorites
                            || matches!(&picker.source,Source::Provider(id) if *id==provider.id))
                },
            );
            let previous = focused.as_ref().and_then(|(picker, thread)| {
                let items = picker.items(state, &saved, &thread.provider);
                items
                    .get(picker.cursor)
                    .map(|item| (item.provider.id.clone(), item.slug.to_owned()))
            });
            let list = if provider.from_t3() {
                &mut state.entries
            } else {
                &mut state.queried
            };
            match list.iter_mut().find(|e| e.provider.id == provider.id) {
                Some(entry) => *entry = found,
                None => list.push(found),
            }
            if let Some((picker, thread)) = focused {
                let items = picker.items(state, &saved, &thread.provider);
                let index = previous.and_then(|(id, slug)| {
                    items
                        .iter()
                        .position(|item| item.provider.id == id && item.slug == slug)
                });
                if let Some(i) = index {
                    let item = &items[i];
                    let model = state
                        .models(item.provider)
                        .iter()
                        .find(|m| m.slug == item.slug);
                    picker.options.retain(|id, value| {
                        model.is_some_and(|m| {
                            m.settings.iter().any(|setting| {
                                setting.id == *id
                                    && (value.is_null()
                                        || setting.choices.iter().any(|c| c.value == *value))
                            })
                        })
                    });
                } else {
                    picker.options.clear();
                }
                picker.cursor = index.unwrap_or(0);
                tx.scroll_into_view_in(LIST, format!("models/row/{}", picker.cursor));
            }
        },
    );
}

fn refresh_button(state: &t3::State, p: &Provider) -> El {
    let count = state.models(p).len();
    let loading = state.loading.as_ref().is_some_and(|v| v.same_connection(p));
    let failed = state.failed.as_ref().is_some_and(|v| v.same_connection(p));
    let live = state
        .queried
        .iter()
        .any(|entry| entry.provider.same_connection(p));
    let status = if loading {
        t("Loading models…").to_owned()
    } else if failed {
        t("Refresh failed").to_owned()
    } else if count == 0 {
        t("No cached models").to_owned()
    } else if live {
        tf("From provider: {0}", &[&count.to_string()])
    } else if p.from_t3() {
        tf("T3 Code: {0}", &[&count.to_string()])
    } else {
        tf("Cached: {0}", &[&count.to_string()])
    };
    let hint = match p.driver {
        Driver::Acp => "Start an empty ACP session to list models. The agent may keep the session.",
        _ if p.from_t3() => "Reload models from T3 Code’s local catalog.",
        _ => "Start this program to list models without sending a prompt.",
    };
    let provider = p.clone();

    let label = t(if count == 0 { "Load models" } else { "Refresh" });
    action(
        "models/refresh",
        &icons::REFRESH_PAGE,
        label,
        move |s, _| refresh(s, &provider),
    )
    .help(format!("{status}. {}", t(hint)))
    .disabled(state.loading.is_some() || state.scanning)
}

pub(super) fn provider_name(p: &Provider, state: &t3::State) -> String {
    if p.from_t3()
        && state
            .entries
            .iter()
            .any(|e| e.provider.name == p.name && e.provider.id != p.id)
    {
        format!("{} ({})", p.name, p.id.trim_start_matches("t3:"))
    } else {
        p.name.clone()
    }
}

fn catalog(s: &Ink, picker: &Picker, items: &[Item<'_>], footer: El) -> El {
    let k = &*kit();
    let state = &s.ext.settings.t3;
    let saved = prefs();
    let mut head = header(t("Choose model"), back);
    let mut list = col()
        .key(LIST)
        .w_full()
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .px(4.);
    let favorites = picker.source == Source::Favorites;
    let mut choices = Vec::new();
    for (i, m) in items.iter().enumerate() {
        choices.push(model_row(m, i, picker.cursor == i, &saved, favorites));
    }
    if items.is_empty() {
        choices.push(detail(t(if favorites && picker.query.text.is_empty() {
            "Star a model to keep it here."
        } else {
            "No matching models. Try another name."
        })));
    }
    if let Source::Provider(id) = &picker.source {
        if let Some(p) = state.all(&saved.providers).find(|p| p.id == *id) {
            head = head.child(refresh_button(state, p));
            let name = provider_name(p, state);
            list = list.child(
                row()
                    .key(format!("models/source/{}", p.id))
                    .h(28.)
                    .w_full()
                    .items_center()
                    .px(10.)
                    .child(
                        text(&name)
                            .font(k.ty.ui)
                            .color(k.c.text_muted)
                            .grow(1.)
                            .min_w(0.)
                            .truncate()
                            .help_when_truncated(&name),
                    ),
            );
            if state.failed.as_ref().is_some_and(|v| v.same_connection(p)) {
                list = list.child(detail(t("Refresh failed. Try again.")));
            } else if state.loading.as_ref().is_some_and(|v| v.same_connection(p)) {
                list = list.child(detail(t("Loading models…")));
            }
            if let Some(reason) = state.entry(p).and_then(|e| e.detour.as_ref()) {
                list = list.child(
                    detail(&tf("Goes through T3 Code. {0}", &[reason])).key("models/detour"),
                );
            }
        }
        list = list.children(choices);
        for p in state
            .all(&saved.providers)
            .filter(|p| p.id != *id && p.from_t3() == id.starts_with("t3:"))
        {
            let source = Source::Provider(p.id.clone());
            list = list.child(item(
                &format!("models/source/{}", p.id),
                &provider_name(p, state),
                "",
                true,
                move |s, tx| browse(s, source.clone(), tx),
            ));
        }
    } else {
        list = list.children(choices);
    }
    let h = super::panel::menu_height(s, 326.);
    col()
        .w_full()
        .h(h)
        .min_h(0.)
        .shrink()
        .child(head)
        .child(
            col()
                .w_full()
                .pt(4.)
                .pb(4.)
                .px(12.)
                .gap(8.)
                .child(search(picker, items.len()))
                .child(sources(state, &saved, picker)),
        )
        .child(k.scroll_bar(list))
        .child(footer)
}

fn footer(changed: bool, disabled: bool) -> El {
    let k = &*kit();
    let apply_button = if changed {
        Button::new(t("Review context")).variant(ButtonVariant::Contrast)
    } else {
        soft_button(t("Use model"))
    };
    row()
        .w_full()
        .h(48.)
        .items_center()
        .px(12.)
        .child(keyboard_button(
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press(back)
                .build(k)
                .key("models/cancel")
                .w(68.),
        ))
        .child(el().grow(1.))
        .child(
            apply_button
                .disabled(disabled)
                .press_on_return(true)
                .on_press(apply)
                .build(k)
                .key("models/apply")
                .w(if changed { 122. } else { 98. }),
        )
}

fn choice_key(setting: &Setting, choice: &Choice) -> String {
    format!(
        "models/option/{}/{}",
        setting.id,
        choice.value.as_str().unwrap_or(&choice.label)
    )
}

fn set_option(s: &mut Ink, tx: &mut Tx, id: &str, value: &serde_json::Value) {
    if let Some(picker) = &mut s.chat.picker {
        picker.options.insert(id.to_owned(), value.clone());
        if matches!(picker.page, Page::Setting(_) | Page::Effort) {
            go(s, Page::Details, tx);
        }
    }
}

fn choices(s: &Ink, setting: &Setting, chosen: &Options, direct: bool) -> El {
    let k = &*menu_kit();
    let head = header(label_for(setting), move |s, tx| {
        if direct {
            back(s, tx)
        } else {
            go(s, Page::Details, tx)
        }
    });
    let mut body = col().key("models/options").w_full().pt(2.).px(4.);
    let default = (!setting.choices.iter().any(|c| c.default)).then(|| Choice {
        label: t("Default").into(),
        value: serde_json::Value::Null,
        default: true,
    });
    let count = setting.choices.len() + usize::from(default.is_some());
    let current = chosen.get(&setting.id);
    for choice in default.iter().chain(&setting.choices) {
        let selected = current.map_or(choice.default, |v| v == &choice.value);
        let id = setting.id.clone();
        let value = choice.value.clone();
        let mut line = row()
            .w_full()
            .h(28.)
            .items_center()
            .gap(8.)
            .px(10.)
            .child(check(selected))
            .child(
                text(t(&choice.label))
                    .font(k.ty.ui)
                    .color(if selected {
                        ink().on_row
                    } else {
                        k.c.text_base
                    })
                    .grow(1.)
                    .min_w(0.)
                    .truncate()
                    .help_when_truncated(&choice.label),
            );
        if selected {
            line = line.fill(ink().row);
        }
        body = body.child(
            keyboard_button(k.interactive(line))
                .key(choice_key(setting, choice))
                .role("button")
                .label(t(&choice.label))
                .a11y_selected(selected)
                .on_press(move |s: &mut Ink, tx: &mut Tx| set_option(s, tx, &id, &value)),
        );
    }
    sheet(s, head, body, 52. + 28. * count as f32)
}

fn speed(setting: &Setting, chosen: &Options) -> El {
    let k = &*menu_kit();
    let mut group = row().h(28.).items_center().fill(ink().field);
    let current = chosen.get(&setting.id);
    for choice in &setting.choices {
        let selected = current.map_or(choice.default, |v| v == &choice.value);
        let id = setting.id.clone();
        let value = choice.value.clone();
        let label = t(match value.as_bool() {
            Some(true) => "Fast",
            Some(false) => "Standard",
            None => &choice.label,
        });
        let mut line = row()
            .w(if label == "Standard" { 76. } else { 58. })
            .h(28.)
            .center()
            .child(
                text(label)
                    .font(k.ty.ui_medium)
                    .truncate()
                    .help_when_truncated(label),
            );
        if selected {
            line = line.fill(k.c.layer_03);
        }
        group = group.child(
            keyboard_button(k.interactive(line))
                .key(choice_key(setting, choice))
                .role("button")
                .label(label)
                .a11y_selected(selected)
                .on_press(move |s: &mut Ink, tx: &mut Tx| set_option(s, tx, &id, &value)),
        );
    }
    col()
        .w_full()
        .px(10.)
        .pt(8.)
        .gap(8.)
        .child(
            row()
                .w_full()
                .h(28.)
                .items_center()
                .child(text(t("Speed")).font(k.ty.ui).grow(1.))
                .child(group),
        )
        .child(
            text(t("Fast may use more credits."))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        )
}

fn details(
    s: &Ink,
    selected: &Item<'_>,
    model: Option<&Model>,
    options: &Options,
    changed: bool,
) -> El {
    let k = &*kit();
    let head = header(&selected.provider.name, |s, tx| go(s, Page::Models, tx));
    let mut body = col().key("models/settings").w_full().px(4.).child(
        row().h(36.).w_full().px(10.).pt(6.).child(
            text(&selected.name)
                .font(ink().panel_title)
                .color(k.c.text_base)
                .truncate()
                .help_when_truncated(&selected.name),
        ),
    );
    if let Some(model) = model.filter(|m| !m.settings.is_empty()) {
        for setting in &model.settings {
            let id = setting.id.clone();
            if matches!(id.as_str(), "serviceTier" | "fastMode")
                && setting.choices.len() == 2
                && setting.choices.iter().any(|c| c.default)
            {
                body = body.child(speed(setting, options));
            } else {
                let key = if is_effort(setting) {
                    "models/effort".to_owned()
                } else {
                    format!("models/group/{id}")
                };
                body = body.child(item(
                    &key,
                    label_for(setting),
                    chosen(setting, options),
                    true,
                    move |s, tx| go(s, Page::Setting(id.clone()), tx),
                ));
            }
        }
    } else {
        let hint = if selected.slug.is_empty() {
            "The program chooses a model when you send."
        } else if model.is_some() {
            "The provider manages this model’s settings."
        } else {
            "Custom model ID. Check that this program accepts it."
        };
        body = body.child(detail(t(hint)));
    }
    if changed {
        body = body.child(
            text(t(
                "Choose what to share from this chat. Your draft stays here.",
            ))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .px(10.)
            .pt(22.)
            .wrap(),
        );
    }
    let height = super::panel::menu_height(s, 260.);
    col()
        .w_full()
        .h(height)
        .min_h(0.)
        .shrink()
        .child(head)
        .child(k.scroll_bar(body.min_h(0.).grow(1.).scroll(ScrollSpec::default())))
        .child(footer(changed, false))
}

pub(super) fn content(s: &Ink, thread: &Thread, picker: &Picker) -> El {
    if let Page::Handoff(review) = &picker.page {
        return handoff::view(s, thread, review);
    }
    let state = &s.ext.settings.t3;
    let active = &thread.provider;
    let saved = prefs();
    let items = picker.items(state, &saved, active);
    let selected = items.get(picker.cursor);
    let Some(selected) = selected else {
        return catalog(s, picker, &items, footer(false, true));
    };
    let options = selected.selected_options(active, &picker.options);
    // A change that loses the conversation shows what goes along first.
    let changed = thread.restored
        || !thread.turns.is_empty()
            && !thread.can_continue(selected.provider)
            && (!selected.matches(active) || options != active.options);
    if matches!(picker.page, Page::Models) {
        return catalog(s, picker, &items, footer(changed, false));
    }
    let model = state
        .models(selected.provider)
        .iter()
        .find(|m| m.slug == selected.slug);
    let setting = match &picker.page {
        Page::Effort => effort(model),
        Page::Setting(id) => {
            model.and_then(|m| m.settings.iter().find(|setting| setting.id == *id))
        }
        _ => None,
    };
    if let Some(setting) = setting {
        return choices(s, setting, &options, matches!(picker.page, Page::Effort));
    }
    details(s, selected, model, &options, changed)
}
