//! Wet ink context menus. The caption opens the complete set of layer commands.

use super::*;
use crate::{chat, chrome, state::Tool};
use ink_model::{Command, Rect};
use rune::{Drag, Path, Phase};

const WIDTH: f32 = 222.;
const INNER: f32 = WIDTH - 2. * space::ROW;
const PITCH: f32 = 17.;
const CENTER: f32 = 25.;
const STACK: usize = 5;

pub(super) fn show(s: &Ink, layer: &mut Vec<El>, at: [f32; 2]) {
    let menu = Menu::new("context").open(true).on_close(|s: &mut Ink| {
        s.ext.settings.listed.quick_action = None;
        s.ext.settings.listed.submenu = None;
        if s.ext.settings.listed.pile_drag.take().is_some() {
            s.cancel_preview();
        }
        s.open = None;
    });
    let menu = if let Some(node) = s.selection.first().and_then(|id| s.shown().node(id)) {
        selection(s, at, menu, node)
    } else {
        canvas(s, at, menu)
    };
    wet::pour_overlay(menu, &menu_kit(), layer);
}

fn anchored(s: &Ink, menu: Menu, [x, y]: [f32; 2], width: f32, height: f32) -> Menu {
    let [w, h] = s.view.size;
    let clamp = |p: f32, limit: f32| p.min(limit - 8.).max(8.).round();
    menu.at(clamp(x, w - width), clamp(y + 8., h - height))
        .min_width(width)
        .max_width(width)
}

fn canvas(s: &Ink, at: [f32; 2], menu: Menu) -> Menu {
    let point = s.view.to_world(at);
    let tab = s.tab_id;
    let page = s.page_id.clone();
    let paste = MenuItem::new(t("Paste here"))
        .icon(&icons::INBOX)
        .on_select_tx(move |s: &mut Ink, tx| {
            s.open = None;
            let page = page.clone();
            tx.read_clipboard(move |s: &mut Ink, content, tx| {
                if s.tab_id == tab && s.page_id == page {
                    edit::paste_at(s, content, tx, Some(point));
                }
            });
        });
    let note = MenuItem::new(t("Leave a note"))
        .icon(&icons::MESSAGE)
        .on_select_tx(move |s: &mut Ink, tx| {
            s.open = None;
            let area = Rect {
                x: point.x,
                y: point.y,
                width: 0.,
                height: 0.,
            };
            crate::shapes::draw(s, Tool::Note, area, true, tx);
        });
    anchored(s, menu, at, 210., 176.)
        .label(t("Canvas actions"))
        .item(Action::hint(paste, "paste"))
        .item(command("tool-frame", "New sheet", &icons::FRAME))
        .item(Action::hint(note, "note"))
        .item(
            MenuItem::new(t("Show agents"))
                .icon(&icons::EYE)
                .on_select(chrome::open_agents),
        )
        .item(command("fit-all", "Fit everything", &icons::SEARCH))
}

fn command(id: &str, label: &str, glyph: &'static Icon) -> MenuItem {
    Action::find(id)
        .expect("registered layer command")
        .menu_item(label)
        .icon(glyph)
}

fn selection(s: &Ink, at: [f32; 2], menu: Menu, node: &Node) -> Menu {
    let name = if s.selection.len() == 1 {
        node.name.clone()
    } else {
        settings::tn(s.selection.len(), "{0} layer", "{0} layers")
    };
    let multiple = s.selection.len() > 1;
    let group = !multiple && node.kind == Kind::Group;
    let height = 403. + if multiple || group { 32. } else { 0. };
    let header = col()
        .w(INNER)
        .h(227.)
        .child(ask(s, &name))
        .child(quick(s, node))
        .child(caption(s, at, &name))
        .child(stack(s, node));
    let mut menu = anchored(s, menu, at, WIDTH, height)
        .label(t("Layer actions"))
        .custom(header);
    let remove = !multiple && node.layout.direction != Direction::Free;
    let layout = if remove && settings::MAC {
        "remove-layout"
    } else {
        "auto-layout"
    };
    for (id, label, glyph) in [
        (
            layout,
            if remove {
                "Remove layout"
            } else {
                "Add layout"
            },
            &icons::LAYOUT_COLUMN,
        ),
        ("wrap-frame", "Frame it", &icons::FRAME),
        ("make-component", "Make a part", &icons::PANELS),
    ] {
        if let Some(action) = Action::find(id).filter(|a| (a.ready)(s).is_ok()) {
            menu = menu.item(action.menu_item(label).icon(glyph));
        }
    }
    if s.ext.settings.listed.submenu == Some("copy-formats") {
        menu = menu.custom(formats());
    } else {
        menu = menu.item(MenuItem::new(t("Copy as")).icon(&icons::COPY).on_select(
            move |s: &mut Ink| {
                s.ext.settings.listed.submenu = Some("copy-formats");
                s.open = Some(Open::Context(at));
            },
        ));
    }
    if let Some(target) = crate::requests::variations::target_title(s) {
        menu = menu.item(command("explore-variations", "Make versions", &icons::PLUS).help(target));
    } else {
        menu = menu.item(
            MenuItem::new(t("Make versions"))
                .icon(&icons::PLUS)
                .on_select_tx(|s: &mut Ink, tx| {
                    chat::ask_with_text(s, t("Make three versions of this selection."), tx)
                }),
        );
    }
    if multiple {
        menu = menu.item(command("group", "Group", &icons::GROUP));
    } else if group {
        menu = menu.item(command("ungroup", "Ungroup", &icons::GROUP));
    }
    menu
}

fn ask(s: &Ink, name: &str) -> El {
    let k = kit();
    let who = s.chat.ask_agent().unwrap_or(t("an agent"));
    let prompt = tf("Ask {0} about {1}", &[who, name]);
    let input = text_input(&s.ext.settings.listed.question, k.ty.ui)
        .key("layer-question")
        .single_line()
        .min_w(0.)
        .grow(1.)
        .label(&prompt)
        .placeholder(&prompt, k.c.text_muted)
        .color(k.c.text_base)
        .on_edit(|s: &mut Ink| &mut s.ext.settings.listed.question)
        .on_submit(submit);
    row()
        .w_full()
        .h(36.)
        .px(6.)
        .gap(5.)
        .items_center()
        .fill(ink().canvas)
        .children(ink().wet.map(|wet| chat::agent_drop(wet.agent(who), 22.)))
        .child(input)
        .child(
            keyboard_button(
                row()
                    .key("layer-question-submit")
                    .size(24., 28.)
                    .center()
                    .role("button")
                    .label(t("Ask in Chat"))
                    .help(t("Ask in Chat"))
                    .child(text("↵").font(k.ty.ui).color(k.c.text_muted)),
            )
            .on_press(submit),
        )
}

fn submit(s: &mut Ink, tx: &mut Tx) {
    let query = std::mem::take(&mut s.ext.settings.listed.question);
    chat::ask_with_text(s, query.text.trim(), tx);
}

fn quick(s: &Ink, node: &Node) -> El {
    let k = kit();
    let mut strip = row().w_full().mt(8.).h(34.).gap(2.).items_center();
    for (id, glyph) in [
        ("copy", &icons::COPY),
        ("duplicate", &icons::UNION),
        (
            "toggle-locked",
            if node.locked {
                &icons::UNLOCK
            } else {
                &icons::LOCK
            },
        ),
        (
            "toggle-visible",
            if node.visible {
                &icons::EYE
            } else {
                &icons::EYE_OFF
            },
        ),
        ("delete", &icons::TRASH),
    ] {
        let Some(action) = Action::find(id) else {
            continue;
        };
        let title = quick_title(node, action);
        let blocked = (action.ready)(s).is_err()
            || (id == "copy" && s.selection.iter().any(|id| is_virtual(id)));
        let button = keyboard_button(
            k.interactive(row())
                .size(36., 34.)
                .center()
                .key(format!("quick-{id}"))
                .role("button")
                .label(t(title))
                .help(t(title))
                .help_keys(action.caps())
                .child(icon(glyph, 16.).color(k.c.text_base)),
        )
        .on_hover_change(move |s: &mut Ink, over, _| {
            let quick = &mut s.ext.settings.listed.quick_action;
            if over {
                *quick = Some(id);
            } else {
                quick.take_if(|v| *v == id);
            }
        })
        .on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx))
        .disabled(blocked);
        strip = strip.child(button);
    }
    strip
}

fn quick_title(node: &Node, action: &Action) -> &'static str {
    match action.id {
        "toggle-locked" => {
            if node.locked {
                "Unlock"
            } else {
                "Lock"
            }
        }
        "toggle-visible" => {
            if node.visible {
                "Hide"
            } else {
                "Show"
            }
        }
        _ => action.title,
    }
}

fn caption(s: &Ink, at: [f32; 2], name: &str) -> El {
    let k = kit();
    let hover = s.ext.settings.listed.quick_action.and_then(Action::find);
    let mut label = name.to_owned();
    if let Some(action) = hover
        && let Some(node) = s.selection.first().and_then(|id| s.shown().node(id))
    {
        label = format!(
            "{}  {}",
            t(quick_title(node, action)),
            action.caps().join(" ")
        );
    }
    keyboard_button(
        k.interactive(row())
            .key("layer-more")
            .w_full()
            .h(26.)
            .px(20.)
            .center()
            .role("button")
            .label(tf("More actions for {0}", &[name]))
            .help(t("More actions"))
            .child(text(label).font(k.ty.ui).color(k.c.text_muted).truncate())
            .child(
                icon(&icons::MORE, 14.)
                    .absolute(INNER - 18., 6.)
                    .color(k.c.icon_muted),
            ),
    )
    .on_press(move |s: &mut Ink| {
        s.ext.settings.listed.submenu = None;
        s.open = Some(Open::LayerActions(at));
    })
}

fn formats() -> El {
    let k = kit();
    let mut strip = row().w_full().h(32.).gap(2.);
    for (id, label) in [
        ("copy-png", "PNG"),
        ("copy-svg", "SVG"),
        ("copy-code-css", "CSS"),
    ] {
        if let Some(action) = Action::find(id) {
            strip = strip.child(
                keyboard_button(
                    k.interactive(row())
                        .key(id)
                        .grow(1.)
                        .center()
                        .role("button")
                        .label(t(label))
                        .child(text(label).font(k.ty.ui)),
                )
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    s.ext.settings.listed.submenu = None;
                    action.perform(s, tx);
                }),
            );
        }
    }
    strip
}

fn stack(s: &Ink, node: &Node) -> El {
    let k = kit();
    let shown = s.shown();
    let ids = shown.siblings(&node.id);
    let mut pile = el()
        .key("layer-stack")
        .size(INNER, 112.)
        .mt(3.)
        .fill(ink().canvas)
        .clip_soft(0.);
    let Some(front) = ids.iter().rev().position(|id| id == &node.id) else {
        return pile;
    };
    let dragging = s.ext.settings.listed.pile_drag;
    let first = dragging
        .map_or_else(|| front.saturating_sub(STACK / 2), |(start, _)| start)
        .min(ids.len().saturating_sub(STACK));
    let omega = 420_f32.sqrt();
    let spring = rune::Spring::from_omega_zeta(omega, 30. / (2. * omega));
    let path = Path::new().polygon([[43., 18.], [103., 0.], [163., 18.], [103., 36.]]);
    for index in (first..ids.len().min(first + STACK)).rev() {
        let held = dragging.filter(|_| index == front).map(|(_, y)| y);
        let y = held.unwrap_or(CENTER + (index - first) as f32 * PITCH);
        let (body, edge, label) = if index == front {
            (ink().wet.unwrap().blue, k.c.white, k.c.white)
        } else {
            (ink().field, k.c.white.alpha(0.25), k.c.text_faint)
        };
        let shape = Shape::new()
            .fill_path(&path, body)
            .stroke_path(&path, 1., LineCap::Butt, edge);
        let id = &ids[ids.len() - 1 - index];
        if let Some(sibling) = shown.node(id) {
            let sheet = el()
                .key(id.as_str())
                .size(INNER, 36.)
                .absolute(0., y - 18.)
                .shape(shape)
                .child(
                    text(sibling.name.as_str())
                        .font(k.ty.small)
                        .absolute(172., 11.)
                        .w(32.)
                        .truncate()
                        .color(label),
                );
            pile = pile.child(if held.is_some() || settings::reduced_motion() {
                sheet.instant_changes()
            } else {
                sheet.motion(spring)
            });
        }
    }
    if s.selection.len() != 1 || ids.len() <= 1 || shown.is_locked(&node.id) || is_virtual(&node.id)
    {
        return pile;
    }
    let id = node.id.clone();
    pile.role("slider")
        .label(t("Layer order"))
        .a11y_value(tf(
            "{0} of {1}",
            &[&(front + 1).to_string(), &ids.len().to_string()],
        ))
        .focusable(true)
        .keyboard_focus_only()
        .focus_ring(1., -1., k.c.border_focus)
        .on_key(|s: &mut Ink, e, _| {
            let order = match e.key {
                Key::Up => edit::Order::Forward,
                Key::Down => edit::Order::Backward,
                _ => return false,
            };
            edit::reorder(s, order);
            true
        })
        .on_drag(move |s: &mut Ink, d: &mut Drag, _| {
            if d.phase == Phase::Down {
                d.data_xy[0] = first as f32;
                d.data_xy[1] = front as f32;
                return;
            }
            let siblings = s.committed().siblings(&id);
            if d.cancelled() || !siblings.contains(&id) || s.single() != Some(id.as_str()) {
                s.ext.settings.listed.pile_drag = None;
                s.cancel_preview();
                return;
            }
            let last = siblings.len() - 1;
            let slot = (d.data_xy[0] + (d.y - CENTER) / PITCH).round().clamp(
                d.data_xy[0].min(last as f32),
                (d.data_xy[0] + (STACK - 1) as f32).min(last as f32),
            ) as usize;
            let index = last - slot;
            let unchanged = siblings[index] == id;
            s.ext.settings.listed.pile_drag = (d.phase != Phase::Up).then(|| {
                (
                    d.data_xy[0] as usize,
                    (d.y - 5.).clamp(8., 20. + PITCH * (last + 1).min(STACK) as f32),
                )
            });
            if d.phase != Phase::Up && d.data_xy[1] == slot as f32 {
                return;
            }
            d.data_xy[1] = slot as f32;
            if unchanged {
                s.cancel_preview();
                return;
            }
            let change = vec![Command::Reorder {
                id: id.clone(),
                index,
            }];
            if d.phase == Phase::Up {
                s.apply("Reorder", change);
            } else {
                s.preview(change);
            }
        })
}
