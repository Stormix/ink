use super::{COMPOSER, Thread, t3};
use crate::{
    icons,
    icons::icon,
    settings::{self, Panel, Section, prefs, t, tf},
    state::Ink,
    theme::{ink, kit},
};
use ink_provider::{
    Driver, Provider,
    models::{Model, Options},
};
use rune::{El, Key, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Placement, Popover, TextInput};

const SEARCH: &str = "models/search";
const LIST: &str = "models/list";

pub(super) struct Picker {
    thread: u64,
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

fn close(s: &mut Ink, tx: &mut Tx) {
    s.chat.picker = None;
    tx.focus(COMPOSER, false);
}

fn browse(s: &mut Ink, source: Source, tx: &mut Tx) {
    let Some(thread) = s.chat.threads.first() else {
        return;
    };
    let mut picker = Picker {
        thread: thread.id,
        source,
        query: TextEdit::default(),
        cursor: 0,
        options: Options::new(),
    };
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
        tx.scroll_to_instant("models/settings", 0., 0.);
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
    if next != thread.provider {
        s.chat.fresh(thread.access, thread.planning, true);
        let thread = s.chat.active();
        thread.name = next.name.clone();
        thread.provider = next;
    }
    close(s, tx);
}

pub(super) fn button(s: &Ink, thread: &Thread, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let name = label(&s.ext.settings.t3, &thread.provider);
    let open = s
        .chat
        .picker
        .as_ref()
        .filter(|picker| picker.thread == thread.id);
    let mut trigger = row()
        .min_w(0.)
        .w_full()
        .shrink()
        .h(28.)
        .items_center()
        .gap(4.)
        .px(4.)
        .radius(k.radius.sm)
        .help(format!("{}, {name}", thread.provider.name))
        .child(thread.actor(s).mark().size(16., 7.))
        .child(
            text(&name)
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    if thread.parent.is_some() || thread.sending() {
        return trigger;
    }
    if open.is_some() {
        trigger = trigger.fill(k.c.hover);
    }
    let trigger = k
        .interactive(trigger)
        .role("button")
        .keyboard_focus_only()
        .label(tf("Choose model: {0}", &[&name]))
        .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_muted))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if s.chat.picker.is_some() {
                close(s, tx);
            } else {
                let id = s.chat.active().provider.id.clone();
                browse(s, Source::Provider(id), tx);
            }
        });
    let width = super::panel::menu_width(s, 686.);
    let mut popup = Popover::new("chat/model")
        .label(t("Choose model"))
        .open(open.is_some())
        // From the message box's own edge, it ends before whatever is on the right.
        .anchor_key("chat/composer")
        .placement(Placement::TopStart)
        .gutter(8.)
        .padding(0.)
        .width(width)
        .trigger(trigger)
        .close_on_escape(true)
        .focus_return(false)
        .on_close_tx(close);
    if let Some(picker) = open {
        popup = popup.child(content(s, thread, picker, width));
    }
    popup.build(k, layer).w_full().min_w(0.).shrink()
}

fn source_row(source: Source, name: &str, active: bool, compact: bool) -> El {
    let k = &*kit();
    let (key, glyph) = match &source {
        Source::Favorites => ("favorites", &icons::STAR),
        Source::Provider(id) if id.starts_with("t3:") => (id.as_str(), &icons::MESSAGE),
        Source::Provider(id) => (id.as_str(), &icons::AGENT),
    };
    let mut item = row()
        .key(format!("models/source/{key}"))
        .w_full()
        .h(32.)
        .items_center()
        .px(8.)
        .gap(8.)
        .radius(k.radius.sm);
    if active {
        item = item.fill(ink().row);
    }
    let color = if active { ink().on_row } else { k.c.text_base };
    if !compact || source == Source::Favorites {
        item =
            item.child(icon(glyph, 16.).color(if active { ink().on_row } else { k.c.icon_muted }));
    }
    k.interactive(item)
        .role("button")
        .label(name)
        .help(name)
        .a11y_selected(active)
        .keyboard_focus_only()
        .child(
            text(name)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .shrink()
                .truncate()
                .color(color),
        )
        .on_press(move |s: &mut Ink, tx: &mut Tx| browse(s, source.clone(), tx))
}

fn heading(label: &str) -> El {
    let k = &*kit();
    text(label)
        .font(k.ty.small_medium)
        .color(k.c.text_muted)
        .px(8.)
        .pt(8.)
        .pb(6.)
        .truncate()
}

fn sources(state: &t3::State, saved: &settings::Prefs, picker: &Picker, width: f32) -> El {
    let k = &*kit();
    let compact = width < 570.;
    let mut list = col()
        .key("models/sources")
        .w(if compact { 108. } else { 186. })
        .h_full()
        .py(8.)
        .px(6.)
        .scroll(ScrollSpec::default())
        .border_sides([0., 1., 0., 0.], k.c.border_base)
        .child(source_row(
            Source::Favorites,
            t("Favorites"),
            picker.source == Source::Favorites,
            compact,
        ));
    let mut group = None;
    for p in state.all(&saved.providers) {
        let remote = p.from_t3();
        if group != Some(remote) {
            group = Some(remote);
            list = list.child(heading(t(if remote { "T3 Code" } else { "Local" })));
        }
        let source = Source::Provider(p.id.clone());
        let name = if remote
            && state
                .entries
                .iter()
                .any(|e| e.provider.name == p.name && e.provider.id != p.id)
        {
            format!("{} ({})", p.name, p.id.trim_start_matches("t3:"))
        } else {
            p.name.clone()
        };
        list = list.child(source_row(
            source.clone(),
            &name,
            picker.source == source,
            compact,
        ));
    }
    k.scroll_bar(list)
}
fn model_row(
    item: &Item<'_>,
    i: usize,
    selected: bool,
    active: &Provider,
    saved: &settings::Prefs,
    favorites: bool,
) -> El {
    let k = &*kit();
    let mut line = row()
        .key(format!("models/item/{}/{}", item.provider.id, item.slug))
        .w_full()
        .h(if favorites { 46. } else { 34. })
        .items_center()
        .radius(k.radius.sm);
    if selected {
        line = line.fill(ink().row);
    }
    let mut name = col().min_w(0.).grow(1.).gap(2.).child(
        text(&item.name)
            .font(k.ty.ui_medium)
            .truncate()
            .color(if selected {
                ink().on_row
            } else {
                k.c.text_base
            }),
    );
    if favorites {
        let group = if item.provider.from_t3() {
            "T3 Code"
        } else {
            "Local"
        };
        name = name.child(
            text(format!("{}, {}", t(group), item.provider.name))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    }
    let choice = k
        .interactive(
            row()
                .h_full()
                .min_w(0.)
                .grow(1.)
                .items_center()
                .gap(6.)
                .px(8.)
                .radius(k.radius.sm),
        )
        .key(format!("models/row/{i}"))
        .role("button")
        .keyboard_focus_only()
        .label(&item.name)
        .help(if item.slug.is_empty() {
            &item.name
        } else {
            item.slug
        })
        .a11y_selected(selected)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            if !selected {
                select(s, i, tx);
            } else {
                tx.focus(SEARCH, false);
            }
        })
        .child(name)
        .children(
            item.matches(active)
                .then(|| icon(&icons::CHECK, 16.).color(k.c.text_accent)),
        );
    let favorite = item.favorite(saved);
    let pair = (item.provider.id.clone(), item.slug.to_owned());
    let action = t(if favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    });
    let star = k
        .interactive(row().size(28., 28.).center().radius(k.radius.sm))
        .key(format!("models/star/{i}"))
        .role("button")
        .keyboard_focus_only()
        .label(action)
        .help(action)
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
        .child(icon(&icons::STAR, 16.).color(if favorite {
            k.c.text_accent
        } else {
            k.c.icon_muted
        }));
    line.child(choice).child(star)
}

fn search(picker: &Picker, count: usize) -> El {
    let k = &*kit();
    let local = matches!(&picker.source, Source::Provider(id) if !id.starts_with("t3:"));
    TextInput::new(&picker.query)
        .width(None)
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

fn refresh(s: &mut Ink, provider: &Provider) {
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
                (None, _) => ink_provider::models::query(&p).ok().map(|models| t3::Entry {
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

fn catalog_status(state: &t3::State, p: &Provider) -> El {
    let k = &*kit();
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
    row()
        .key("models/catalog")
        .w_full()
        .items_center()
        .px(8.)
        .gap(4.)
        .pb(4.)
        .child(
            text(status)
                .font(k.ty.small)
                .color(if failed {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
        .child(
            Button::new(t(if count == 0 { "Load models" } else { "Refresh" }))
                .variant(ButtonVariant::GhostMuted)
                .leading_with(|c| icon(&icons::REFRESH_PAGE, 16.).color(c))
                .disabled(state.loading.is_some() || state.scanning)
                .on_press(move |s: &mut Ink| refresh(s, &provider))
                .build(k)
                .key("models/refresh")
                .help(t(hint)),
        )
}

fn options(
    state: &t3::State,
    item: &Item<'_>,
    picker: &Picker,
    active: &Provider,
    speed: &mut Option<El>,
    width: f32,
) -> El {
    let k = &*kit();
    let mut body = col().w_full().gap(2.);
    let model = state
        .models(item.provider)
        .iter()
        .find(|m| m.slug == item.slug);
    let Some(model) = model.filter(|m| !m.settings.is_empty()) else {
        body = body.child(heading(&item.provider.name));
        let hint = if item.slug.is_empty() {
            "The program chooses a model when you send."
        } else if model.is_some() {
            "The provider manages this model’s settings."
        } else {
            "Custom model ID. Check that this program accepts it."
        };
        if !item.slug.is_empty() {
            body = body.child(detail(item.slug));
        }
        return body.child(detail(t(hint)));
    };
    let chosen = item.selected_options(active, &picker.options);
    for setting in &model.settings {
        let current = chosen.get(&setting.id);
        let is_speed = matches!(setting.id.as_str(), "serviceTier" | "fastMode")
            && (setting.choices.len() == 2 || (setting.choices.len() == 3 && width >= 580.))
            && setting.choices.iter().any(|c| c.default);
        let mut group = if is_speed {
            row()
                .items_center()
                .gap(2.)
                .padding(2.)
                .radius(k.radius.md)
                .fill(k.c.hover)
                .help(t("Fast may use more credits."))
        } else {
            col().w_full().gap(2.).child(heading(t(&setting.label)))
        }
        .key(format!("models/group/{}", setting.id));
        let default =
            (!setting.choices.iter().any(|c| c.default)).then(|| ink_provider::models::Choice {
                label: t("Default").into(),
                value: serde_json::Value::Null,
                default: true,
            });
        for choice in default.iter().chain(&setting.choices) {
            let selected = current.map_or(choice.default, |v| v == &choice.value);
            let id = setting.id.clone();
            let value = choice.value.clone();
            let label = t(if is_speed && value.is_boolean() {
                if value == true { "Fast" } else { "Standard" }
            } else {
                &choice.label
            });
            let color = if selected {
                k.c.text_accent
            } else {
                k.c.text_base
            };
            let mut line = row()
                .key(format!(
                    "models/option/{id}/{}",
                    choice.value.as_str().unwrap_or(&choice.label)
                ))
                .h(28.)
                .items_center()
                .gap(4.)
                .px(8.)
                .radius(k.radius.sm)
                .child(
                    text(label)
                        .font(k.ty.ui)
                        .color(color)
                        .min_w(0.)
                        .grow(1.)
                        .truncate(),
                );
            if !is_speed && choice.default && !choice.value.is_null() && setting.choices.len() > 2 {
                line = line.child(text(t("Default")).font(k.ty.small).color(k.c.text_muted));
            }
            if is_speed {
                if selected {
                    line = line.fill(k.c.surface_raised);
                }
            } else {
                line = line.w_full();
            }
            if selected && !is_speed {
                line = line.child(icon(&icons::CHECK, 16.).color(color));
            }
            group = group.child(
                k.interactive(line)
                    .role("button")
                    .keyboard_focus_only()
                    .label(format!("{}: {label}", setting.label))
                    .a11y_selected(selected)
                    .on_press(move |s: &mut Ink, tx: &mut Tx| {
                        if let Some(picker) = &mut s.chat.picker {
                            picker.options.insert(id.clone(), value.clone());
                            tx.focus(SEARCH, false);
                        }
                    }),
            );
        }
        if is_speed && speed.is_none() {
            *speed = Some(group);
        } else {
            body = body.child(group);
        }
    }
    body
}

fn content(s: &Ink, thread: &Thread, picker: &Picker, width: f32) -> El {
    let k = &*kit();
    let height = super::panel::menu_height(s, 412.);
    let state = &s.ext.settings.t3;
    let saved = prefs();
    let active = &thread.provider;
    let items = picker.items(state, &saved, active);
    let selected = items.get(picker.cursor);
    let favorites = picker.source == Source::Favorites;
    let mut list = col()
        .key(LIST)
        .w_full()
        .min_h(0.)
        .grow(1.)
        .scroll(ScrollSpec::default())
        .px(6.)
        .pb(6.);
    for (i, item) in items.iter().enumerate() {
        list = list.child(model_row(
            item,
            i,
            picker.cursor == i,
            active,
            &saved,
            favorites,
        ));
    }
    if items.is_empty() {
        list = list.child(detail(t(if favorites && picker.query.text.is_empty() {
            "Star a model to keep it here."
        } else {
            "No matching models. Try another name."
        })));
    }
    let mut body = row()
        .w_full()
        .min_h(0.)
        .grow(1.)
        .child(sources(state, &saved, picker, width));
    let source = state
        .all(&saved.providers)
        .find(|p| matches!(&picker.source,Source::Provider(id) if id==&p.id));
    let detour = source.and_then(|p| state.entry(p)?.detour.as_ref());
    let mut center = col()
        .min_w(0.)
        .grow(1.)
        .h_full()
        .child(
            col()
                .w_full()
                .padding(12.)
                .child(search(picker, items.len())),
        )
        .children(source.map(|p| catalog_status(state, p)))
        .children(detour.map(|reason| {
            detail(&tf("Goes through T3 Code. {0}", &[reason]))
                .key("models/detour")
                .w_full()
        }))
        .child(k.scroll_bar(list));
    let mut side = col()
        .key("models/settings")
        .px(8.)
        .pb(8.)
        .scroll(ScrollSpec::default());
    let mut speed = None;
    if let Some(item) = selected {
        side = side.child(options(state, item, picker, active, &mut speed, width));
    }
    if width < 500. {
        side = side.children(speed.take());
    }
    if width >= 500. {
        body = body.child(center).child(
            k.scroll_bar(
                side.w(if width >= 580. { 192. } else { 158. })
                    .h_full()
                    .border_sides([0., 0., 0., 1.], k.c.border_base),
            ),
        );
    } else {
        center = center.child(
            k.scroll_bar(
                side.w_full()
                    // A short menu keeps room for the models.
                    .h(if height < 300. { 70. } else { 114. })
                    .border_sides([1., 0., 0., 0.], k.c.border_base),
            ),
        );
        body = body.child(center);
    }
    let manage = Button::new(t(if width < 440. {
        "Providers"
    } else {
        "Manage providers"
    }))
    .variant(ButtonVariant::GhostMuted)
    .leading_with(|c| icon(&icons::SETTINGS, 16.).color(c))
    .on_press(|s: &mut Ink, tx: &mut Tx| {
        s.chat.picker = None;
        settings::open(s, Panel::Settings(Section::Agents), tx);
    })
    .build(k)
    .key("models/manage");
    let changed = selected.is_some_and(|item| {
        !item.matches(active) || item.selected_options(active, &picker.options) != active.options
    });
    let caption = if changed && !thread.turns.is_empty() {
        "Start new chat"
    } else {
        "Use model"
    };
    let apply = Button::new(t(caption))
        .variant(ButtonVariant::Contrast)
        .disabled(selected.is_none())
        .on_press(apply)
        .build(k)
        .key("models/apply");
    let footer = row()
        .w_full()
        .h(48.)
        .items_center()
        .px(8.)
        .gap(8.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(manage)
        .children(speed)
        .child(el().grow(1.))
        .children((width >= 480.).then(|| {
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press(close)
                .build(k)
        }))
        .child(apply);
    col().w_full().h(height).child(body).child(footer)
}
