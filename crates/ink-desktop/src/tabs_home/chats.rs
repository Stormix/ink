//! Only the left panel's search, provider choice and new-design message belong to Home.

use crate::wet::Pours;
use crate::widgets::Button;
use ink_model::Document;
use ink_owner::Place;
use ink_provider::Provider;
use rune::{Color, El, Key, ScrollSpec, SurfaceFit, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Menu, MenuItem, Placement, TextArea, TextInput};
use std::collections::HashMap;

use super::layout::{self, CHATS};
use crate::{
    chat::{
        self,
        home::{self, Conversation, Intent},
    },
    files::{self, Found, Loaded},
    icons::{self, icon},
    settings::{self, Panel, Section, t, tf},
    state::{Ink, Open},
    tabs,
    theme::{self, ink, kit, menu_kit},
    widgets::{accent_button, keyboard_button, mini},
};

#[derive(Default)]
pub(super) struct Chats {
    search: Option<TextEdit>,
    message: TextEdit,
    provider: Option<Provider>,
}

#[derive(Default)]
pub(super) struct Activity {
    pub waiting: Option<(u64, Conversation)>,
    pub working: Option<(u64, Conversation)>,
}

pub(super) fn activity(s: &Ink) -> HashMap<Place, Activity> {
    let mut active = HashMap::<Place, Activity>::new();
    if ink().wet.is_some() {
        for (tab, place) in tabs::places(s) {
            let design = active.entry(place).or_default();
            for chat in home::conversations(s, tab) {
                if chat.waiting {
                    design.waiting.get_or_insert((tab, chat));
                } else if chat.working {
                    design.working.get_or_insert((tab, chat));
                }
                if design.waiting.is_some() && design.working.is_some() {
                    break;
                }
            }
        }
    }
    active
}

fn providers(s: &Ink) -> Vec<Provider> {
    s.ext
        .settings
        .t3
        .all(&settings::prefs().providers)
        .cloned()
        .collect()
}

fn chosen(s: &Ink) -> Option<Provider> {
    s.home
        .chats
        .provider
        .clone()
        .or_else(|| providers(s).into_iter().next())
}

fn manage(s: &mut Ink, tx: &mut Tx) {
    settings::open(s, Panel::Settings(Section::Agents), tx);
}

fn start(s: &mut Ink, intent: Intent) {
    let draft = &s.home.chats.message;
    if !s.at_home
        || draft.is_composing()
        || (intent == Intent::Send && draft.text.trim().is_empty())
    {
        return;
    }
    let Some(provider) = chosen(s).filter(|p| home::available(s, p)) else {
        s.fail(
            t("Provider unavailable"),
            t("Choose a connected provider. Your message is still on Home."),
        );
        return;
    };
    let prompt = draft.text.clone();
    let library = s.library.clone();
    let doc = Document::default();
    files::bring_in(
        s,
        doc.name.clone(),
        Some("home/ask".into()),
        t("A new design couldn’t be created").into(),
        move || {
            files::create(&library, doc).map(|owner| {
                Found::New(Loaded {
                    owner,
                    notes: vec![],
                })
            })
        },
        move |s, tab| {
            if home::start(s, tab, provider, &prompt, intent) {
                if s.home.chats.message.text == prompt {
                    s.home.chats.message.clear();
                }
            } else {
                s.fail(
                    t("The chat couldn’t start"),
                    t("Your message is still on Home. Choose a connected provider and try again."),
                );
            }
        },
    );
}

fn send(s: &mut Ink, _: &mut Tx) {
    start(s, Intent::Send);
}

fn picker(s: &Ink, layer: &mut Vec<El>, provider: &Provider) -> El {
    const KEY: &str = "home-provider";
    let k = &*kit();
    let open = s.open == Some(Open::Select(KEY));
    let trigger = keyboard_button(
        k.interactive(
            row()
                .h(28.)
                .px(6.)
                .max_w(if ink().wet.is_some() { 136. } else { 148. })
                .gap(6.)
                .items_center()
                .role("button")
                .label(tf("Provider, {0}", &[&provider.name]))
                .children(ink().wet.is_none().then(theme::unassigned))
                .child(
                    text(provider.name.as_str())
                        .font(k.ty.ui_medium)
                        .truncate()
                        .shrink(),
                )
                .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_base)),
        ),
    );
    let mut menu = Menu::new(KEY)
        .trigger(trigger)
        .label(t("Provider"))
        .open(open)
        .placement(Placement::TopEnd)
        .min_width(208.)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(KEY)))
        .on_close(|s: &mut Ink| s.open = None);
    for p in providers(s) {
        menu = menu.item(
            MenuItem::new(p.name.clone())
                .checked(&p == provider)
                .on_select(move |s: &mut Ink| {
                    s.home.chats.provider = Some(p.clone());
                    s.open = None;
                }),
        );
    }
    menu.separator()
        .item(
            MenuItem::new(t("Manage providers…")).on_select_tx(|s: &mut Ink, tx| {
                s.open = None;
                manage(s, tx);
            }),
        )
        .pour_up(&menu_kit(), layer)
}

fn composer(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let draft = &s.home.chats.message;
    let base = col()
        .key("chat/composer")
        .w_full()
        .shrink_by(0.)
        .fill(ink().context.ask);
    let provider = chosen(s);
    let active = home::working(s);
    let liquid = ink().wet.and_then(|wet| {
        let pair = active.unwrap_or_else(|| wet.agent(provider.as_ref().map_or("", |p| &p.name)));
        crate::wet::sea_in(pair, active.is_some(), draft.focused, draft.text.len())
    });
    let wet = liquid.is_some();
    let base = if wet {
        base.min_h(156.)
            .hit()
            .on_hover_change_any(crate::wet::near)
            .children(liquid)
    } else {
        base.h(88.)
    };
    let Some(provider) = provider else {
        return base
            .px(12.)
            .py(14.)
            .gap(14.)
            .child(
                row()
                    .gap(8.)
                    .items_center()
                    .child(icon(&icons::MESSAGE, 16.).color(k.c.icon_muted))
                    .child(text(t("No provider yet")).font(k.ty.ui_medium)),
            )
            .child(
                Button::new(t("Add provider"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(manage)
                    .build(k)
                    .key("chat/add"),
            );
    };
    let mut field_kit = k.clone();
    field_kit.metrics.text_area = Some(rune_kit::TextAreaMetrics {
        style: rune::TextStyle {
            line_height: if wet { 16. } else { 19. },
            ..if wet { ink().panel_title } else { k.ty.body }
        },
        padding: if wet { 5. } else { 3.5 },
    });
    let writing_to = provider.clone();
    let field = TextArea::new(draft)
        .label(t("Message for a new design"))
        .placeholder(t("What are you making?"))
        .plain()
        .width(None)
        .auto_grow(if wet { 2 } else { 1 }, if wet { 6 } else { 2 })
        .on_edit(move |s: &mut Ink| {
            let chats = &mut s.home.chats;
            // Discovery can reorder the providers while a message is being written.
            chats.provider.get_or_insert_with(|| writing_to.clone());
            &mut chats.message
        })
        .on_submit(send)
        .on_key(|_: &mut Ink, e, tx| {
            if e.key == Key::Escape {
                tx.blur();
                return true;
            }
            false
        })
        .build(&field_kit)
        .px(1.)
        .key(chat::COMPOSER);
    let blank = draft.text.trim().is_empty();
    let blue = Color::srgb(0x0a2bff);
    let center = if theme::is_dark() {
        Color::srgb(0x8fbcff)
    } else {
        blue
    };
    let glow = el()
        .absolute(0., 0.)
        .size(CHATS, 64.)
        .opacity(if blank { 0.45 } else { 1. })
        .radial_gradient(
            [0.5, 0.],
            [CHATS / 2., 64.],
            [(0., blue.alpha(0.35)), (1., blue.alpha(0.))],
        )
        .child(el().w_full().h(1.).linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0., blue.alpha(0.)),
                (0.25, blue),
                (0.5, center),
                (0.75, blue),
                (1., blue.alpha(0.)),
            ],
        ));
    let side = if wet { 34. } else { 28. };
    let button = row()
        .key("chat/send")
        .role("button")
        .size(side, side)
        .center()
        .aria_disabled(blank)
        .label(t("Send to a new draft"))
        .help(t("Send to a new draft"));
    let (button, color) = if blank {
        (button.fill(k.c.surface_disabled), ink().context.text_off)
    } else {
        (
            keyboard_button(accent_button(button)).on_press(send),
            k.c.submit_fg,
        )
    };
    let input = col()
        .w_full()
        .pt(if wet { 27. } else { 9. })
        .px(if wet { 3. } else { 4. })
        .child(field);
    base.px(if wet { 12. } else { 8. })
        .pb(if wet { 12. } else { 9. })
        .children((!wet).then_some(glow))
        .child(if wet {
            input.min_h(110.)
        } else {
            input.h(51.).justify_center()
        })
        .child(
            row()
                .w_full()
                .pr(if wet { 0. } else { 2. })
                .items_center()
                .child(
                    mini(
                        "chat/plus".into(),
                        &icons::PLUS,
                        "Add to a new draft",
                        |s, _| start(s, Intent::Attach),
                    )
                    .size(if wet { 36. } else { 26. }, 28.),
                )
                .child(
                    mini(
                        "home-dictate".into(),
                        &icons::MICROPHONE,
                        "Dictate in a new draft",
                        |s, _| start(s, Intent::Dictate),
                    )
                    .size(if wet { 30. } else { 26. }, 28.),
                )
                .child(el().grow(1.))
                .child(picker(s, layer, &provider))
                .child(button.child(icon(&icons::UP, 16.).color(color))),
        )
}

fn conversation(tab: u64, chat: Conversation) -> El {
    let k = &*kit();
    if let Some(wet) = ink().wet {
        let id = chat.id;
        let waiting = chat.waiting;
        let key = format!("home-chat/{tab}/{id}");
        let pair = chat.pair.unwrap_or_else(|| wet.agent(&chat.name));
        let detail = chat.status.unwrap_or(&chat.name);
        let button = keyboard_button(
            k.interactive(row().w_full().h(44.).items_center().pl(44.).pr(3.).gap(6.)),
        )
        .key(&key)
        .role("button")
        .label(&chat.title)
        .description(format!("{} {}", chat.name, chat.status.unwrap_or("")))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .gap(0.)
                .child(
                    text(&chat.title)
                        .w_full()
                        .font(k.ty.ui)
                        .truncate()
                        .help_when_truncated(&chat.title),
                )
                .child(text(detail).font(k.ty.ui).color(k.c.text_muted).truncate()),
        )
        .children((chat.working || waiting).then(|| chat::agent_drop(pair, 22.)))
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            if tabs::activate(s, tab) {
                if waiting {
                    home::review(s, id, tx);
                } else {
                    chat::open_chat(s, id, tx);
                }
            }
        });
        return crate::wet::quiet(key, crate::wet::From::Left, k.c.bg_base, button);
    }
    let mut detail = row()
        .w_full()
        .gap(6.)
        .items_center()
        .child(
            chat.pair
                .map_or_else(theme::unassigned, |pair| theme::stripe(pair).size(20., 8.)),
        )
        .child(
            text(chat.name.as_str())
                .font(k.ty.ui)
                .color(k.c.text_weak)
                .truncate()
                .shrink(),
        );
    if let Some(status) = chat.status {
        detail = detail.child(text(status).ml(8.).color(k.c.text_muted).font(k.ty.ui));
    }
    let id = chat.id;
    keyboard_button(
        k.interactive(
            col()
                .key(format!("home-chat/{tab}/{id}"))
                .w_full()
                .h(48.)
                .pl(44.)
                .pr(8.)
                .gap(4.)
                .justify_center()
                .role("button")
                .label(chat.title.as_str())
                .description(format!("{} {}", chat.name, chat.status.unwrap_or("")))
                .child(text(chat.title).w_full().font(k.ty.ui_medium).truncate())
                .child(detail),
        ),
    )
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        if tabs::activate(s, tab) {
            chat::open_chat(s, id, tx);
        }
    })
}

fn search(s: &Ink) -> El {
    let Some(query) = s.home.chats.search.as_ref() else {
        return el();
    };
    TextInput::new(query)
        .width(None)
        .height(28.)
        .label(t("Find a chat"))
        .placeholder(t("Find a chat"))
        .leading_icon(&icons::SEARCH)
        .on_edit(|s: &mut Ink| s.home.chats.search.get_or_insert_default())
        .on_key(|s: &mut Ink, e, tx| {
            if e.key != Key::Escape {
                return false;
            }
            s.home.chats.search = None;
            tx.focus("home-find-chat", true);
            true
        })
        .build(&kit())
        .key("home-chat-search")
}

pub(super) fn view(s: &Ink, height: f32, layer: &mut Vec<El>, overlay: bool) -> El {
    let k = &*kit();
    let wet = ink().wet.is_some();
    let empty = tabs::is_empty(s);
    let search_open = !empty && s.home.chats.search.is_some();
    let query = s
        .home
        .chats
        .search
        .as_ref()
        .filter(|_| search_open)
        .map(|edit| edit.text.trim().to_lowercase())
        .unwrap_or_default();
    let header = row()
        .w_full()
        .h(if wet { 28. } else { 42. })
        .pl(16.)
        .pr(10.)
        .items_center()
        .child(text(t("Chats")).font(k.ty.ui_medium).grow(1.))
        .children((!empty).then(|| {
            mini(
                "home-find-chat".into(),
                &icons::SEARCH,
                "Find a chat",
                |s, tx| {
                    if s.home.chats.search.take().is_none() {
                        s.home.chats.search = Some(TextEdit::default());
                        tx.focus_when_shown("home-chat-search", true);
                    }
                },
            )
            .size(28., 28.)
        }))
        .children((overlay || !empty).then(|| {
            if overlay {
                mini(
                    "home-close-chats".into(),
                    &icons::CLOSE,
                    "Close chats",
                    |s, tx| {
                        s.home.wing = None;
                        tx.focus("home-show-chats", tx.by_keys());
                    },
                )
            } else {
                mini(
                    "home-new-chat".into(),
                    &icons::PLUS,
                    "Ask in a new draft",
                    |s, tx| {
                        if chosen(s).is_some() {
                            tx.focus(chat::COMPOSER, true);
                        } else {
                            manage(s, tx);
                        }
                    },
                )
            }
            .size(28., 28.)
        }));
    let mut list = col()
        .key("home-threads")
        .w_full()
        .gap(if wet { 12. } else { 24. })
        .px(8.)
        .pt(if wet { 12. } else { 6. })
        .pb(16.);
    let mut any = false;
    for (tab, name, cover) in tabs::home_tabs(s) {
        let chats: Vec<_> = home::conversations(s, tab)
            .filter(|c| layout::matches_query(&query, &c.title, &format!("{name} {}", c.name)))
            .collect();
        if !query.is_empty() && chats.is_empty() {
            continue;
        }
        any = true;
        let art = match cover {
            Some(pixels) => el().size(24., 24.).pixels_fit(pixels, SurfaceFit::Fit),
            None => icon(&tabs::FILE, 20.).color(k.c.icon_muted),
        };
        let open = keyboard_button(
            k.interactive(
                row()
                    .key(format!("home-design/{tab}"))
                    .grow(1.)
                    .min_w(0.)
                    .h(if wet { 36. } else { 32. })
                    .pl(8.)
                    .gap(12.)
                    .items_center()
                    .role("button")
                    .label(name)
                    .child(art)
                    .child(text(name).font(k.ty.ui_medium).truncate().shrink()),
            ),
        )
        .on_press(move |s: &mut Ink| {
            tabs::activate(s, tab);
        });
        let add = mini(
            format!("home-new-chat/{tab}"),
            &icons::PLUS,
            "New chat",
            move |s, tx| home::new_chat(s, tab, tx),
        )
        .label(tf("New chat in {0}", &[name]))
        .size(28., 28.);
        list = list.child(
            col()
                .w_full()
                .child(row().w_full().items_center().child(open).child(add))
                .children(chats.into_iter().map(|c| conversation(tab, c))),
        );
    }
    if empty {
        list = list.child(
            col().mx(8.).pt(5.).gap(4.).role("status").children(
                [
                    "Open a design to see its chats.",
                    "To keep chats on this device, turn on saving in the design’s chat list.",
                ]
                .map(|line| text(t(line)).font(k.ty.ui).color(k.c.text_muted).wrap()),
            ),
        );
    } else if !any {
        let label = if query.is_empty() {
            "Chats appear here while their designs are open."
        } else {
            "No matching chats"
        };
        list = list.child(
            text(t(label))
                .mx(8.)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .role("status")
                .wrap(),
        );
    }
    let writing = !s.home.chats.message.text.trim().is_empty();
    let space = height
        - 48.
        - 42.
        - 88.
        - if search_open { 38. } else { 0. }
        - if writing { 24. } else { 0. };
    let scroll = col()
        .key("home-chat-scroll")
        .w_full()
        .scroll(ScrollSpec::default())
        .child(list);
    let scroll = if ink().wet.is_some() {
        scroll.grow(1.).min_h(0.).shrink()
    } else {
        scroll.h(space)
    };
    col()
        .key("home-chats")
        .size(CHATS, height)
        .pt(48.)
        .fill(k.c.bg_base)
        .border_sides([0., if wet { 0. } else { 1. }, 0., 0.], k.c.border_muted)
        .child(header)
        .children(search_open.then(|| el().h(38.).w_full().px(12.).child(search(s))))
        .child(k.scroll_bar(scroll))
        .children(writing.then(|| {
            text(t("Send to a new draft"))
                .h(24.)
                .pl(12.)
                .color(k.c.text_muted)
                .font(k.ty.ui)
        }))
        .child(composer(s, layer))
}
