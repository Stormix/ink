//! Controls shared by every panel. They read their look from the kit.

mod button;
mod controls;

pub use button::Button;
pub use controls::{
    color_picker, labeled_slider, labeled_switch, radio_group, radio_item, slider, switch,
};

use rune::{
    Color, Drag, El, Icon, Key, Phase, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use crate::{
    design::tokens::{self, Subject},
    icons::icon,
    inspector,
    settings::{self, Action, t},
    state::{Ink, Open},
    theme::{
        ink, kit, menu_kit,
        space::{self, EDGE},
    },
    wet::{self, Pours as _},
};

/// A floating surface on the canvas.
pub fn surface(e: El) -> El {
    let k = &*kit();
    k.elevate(
        e.fill(k.c.bg_base)
            .radius(k.radius.xl)
            .border(1., k.c.border_base),
        &k.elevation.floating,
    )
    // Presses on a panel's own background stay out of the canvas under it.
    .hit()
    .on_background_press(|_: &mut Ink| {})
}

pub fn bar(key: &'static str) -> El {
    let k = &*kit();
    k.elevate(
        row().key(key).h(32.).items_center().fill(k.c.layer_01),
        &k.elevation.floating,
    )
    .hit()
    .wheel_passes_below()
    .on_background_press(|_: &mut Ink| {})
}

/// Rune registers each hit target separately, including children of a floating bar.
pub fn pass_wheel(mut control: El) -> El {
    fn visit(node: &mut El) {
        node.handlers.wheel_passes_below = true;
        for child in &mut node.children {
            visit(child);
        }
    }
    visit(&mut control);
    control
}

pub const PANEL_HEADER: f32 = 52.;
pub const PANEL_HEADING: f32 = 62.;
pub const PANEL_FOOTER: f32 = CONTROL + 2. * EDGE;
/// Keep at least one request visible between its heading and the Ask button.
pub const MIN_RIGHT_BODY: f32 = PANEL_HEADING + 40. + PANEL_FOOTER;
/// Every control that sits directly in a panel section.
pub const CONTROL: f32 = space::LARGE;

/// Whether the inspector is at its narrowest layout.
pub fn is_tight() -> bool {
    settings::inspector_width() < 276.
}

/// The space before a control's label.
pub fn control_inset() -> f32 {
    if is_tight() { space::ROW } else { space::FIELD }
}

pub fn panel_header(tabs: El, toggle: Option<El>, compact: bool) -> El {
    let size = if compact { space::MINI } else { space::BAR };
    row()
        .w_full()
        .h(PANEL_HEADER)
        .shrink_by(0.)
        .pl(EDGE - panel_tab_inset(compact))
        // Its icon is in the column of the icon buttons below it.
        .pr(EDGE - (size - space::MINI) / 2.)
        .items_center()
        .border_sides([0., 0., 1., 0.], kit().c.border_base)
        .child(
            tabs.role("tablist")
                .focus_group()
                .items_center()
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
        .children(toggle.map(|button| button.size(size, size)))
}

pub fn panel_tab_inset(compact: bool) -> f32 {
    if compact { space::TIGHT } else { space::ROW }
}

pub fn panel_tab(
    label: &'static str,
    active: bool,
    compact: bool,
    leading: Option<&'static Icon>,
) -> El {
    let k = &*kit();
    let color = if active {
        k.c.text_base
    } else {
        k.c.text_muted
    };
    let font = match (compact, active) {
        (true, true) => k.ty.small_medium,
        (true, false) => k.ty.small,
        (false, true) => ink().tab_active,
        (false, false) => ink().tab_label,
    };
    let tab = row().radius(k.radius.sm);
    let tab = if active {
        tab.fill(crate::theme::tab_kit().c.pressed)
    } else {
        k.interactive(tab)
    };
    let tab = tab
        .h(space::BAR)
        .min_w(0.)
        .shrink()
        .px(panel_tab_inset(compact))
        .gap(6.)
        .center()
        .role("tab")
        .label(label)
        .a11y_selected(active)
        .focus_selected(active)
        .keyboard_focus_only()
        .children(leading.map(|glyph| icon(glyph, 16.).color(color)))
        .child(
            text(label)
                .font(font)
                .color(color)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    wet::wet(
        label,
        wet::From::Foot,
        if active { ink().row } else { k.c.bg_base },
        color,
        tab,
    )
}

pub fn separator() -> El {
    el().w(1.).h(17.).mx(4.).fill(kit().c.border_strong)
}

pub fn soft_button(label: &str) -> Button {
    let colors = ink().context;
    Button::new(label).skin_with(move |skin| {
        skin.hover(colors.secondary_hover)
            .pressed(colors.secondary_pressed)
    })
}

pub fn keyboard_button(button: El) -> El {
    button
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .focus_ring(1., 1., kit().c.border_focus)
}

pub fn accent_button(button: El) -> El {
    let k = &*kit();
    k.interactive_with(
        button.fill(k.c.bg_accent),
        k.c.contrast_hover,
        k.c.contrast_pressed,
    )
}

pub fn tool_button(
    key: &'static str,
    glyph: &'static Icon,
    label: &str,
    keys: &[String],
    on: bool,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let button = IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .pressed(on)
        .on_press(press)
        .build(&kit())
        .key(key)
        .label(t(label))
        .help(t(label))
        .help_keys(keys.iter().cloned());
    wet::quiet(key, wet::From::Foot, kit().c.layer_01, button)
}

/// A small button in a panel.
pub fn mini(
    key: String,
    glyph: &'static Icon,
    label: &str,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let k = &*kit();
    let size = space::mini_size(ink().wet.is_some());
    let button = keyboard_button(
        k.interactive_with(
            row()
                .key(key.as_str())
                .size(size, size)
                .center()
                .radius(k.radius.sm)
                .role("button")
                .label(t(label))
                .help(t(label)),
            k.c.bg_button_neutral,
            ink().context.secondary_pressed,
        ),
    )
    .on_press(press)
    .child(icon(glyph, 16.).color(k.c.icon_muted));
    wet::wet(key, wet::From::Foot, k.c.bg_base, k.c.icon_muted, button)
}

/// `mini` for a command, with its name and keys in the tooltip.
pub fn mini_action(glyph: &'static Icon, id: &str) -> Option<El> {
    let action = Action::find(id)?;
    let press = |s: &mut Ink, tx: &mut Tx| action.perform(s, tx);
    Some(mini(id.into(), glyph, action.title, press).help_keys(action.caps()))
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size).fill(color)
}

/// The name stays available when only the session stripe fits.
pub fn avatar(s: &Ink, session: &str, name: &str) -> El {
    row()
        .key(format!("avatar/{session}"))
        .size(17., 17.)
        .center()
        .help(name)
        .child(crate::theme::stripe(s.colors.pair(session)).key("stripe"))
}

pub fn header(title: impl Into<String>, trailing: Vec<El>) -> El {
    let k = &*kit();
    row()
        .h(38.)
        .shrink_by(0.)
        .px(space::FIELD)
        .gap(8.)
        .items_center()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(
            text(t(&title.into()))
                .font(ink().title)
                .color(k.c.text_base)
                .truncate()
                .grow(1.),
        )
        .children(trailing)
}

/// `header` for a whole panel, on the same edges as the sections under it.
pub fn panel_title(title: impl Into<String>, trailing: Vec<El>) -> El {
    header(title, trailing).h(PANEL_HEADER).px(EDGE)
}

/// The large title under a panel's tabs, on the same line in every tab.
pub fn panel_heading(title: &str, trailing: Vec<El>) -> El {
    row()
        .w_full()
        .h(PANEL_HEADING)
        .shrink_by(0.)
        .px(EDGE)
        .pt(4.)
        .items_center()
        .child(
            text(t(title))
                .font(ink().panel_title)
                .color(kit().c.text_base)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .children(trailing)
}

/// The bar with a panel's main button, at the same place in every tab.
pub fn panel_footer(button: El) -> El {
    row()
        .w_full()
        .h(PANEL_FOOTER)
        .shrink_by(0.)
        .px(EDGE)
        .items_center()
        .border_sides([1., 0., 0., 0.], kit().c.border_base)
        .child(button.h(CONTROL).w_full())
}

/// A button without a fill, whose label lines up with the text around it.
pub fn text_action(button: El) -> El {
    button.h(space::SMALL).px(space::ROW).mx(-space::ROW)
}

/// The arrow at the end of a row that opens something, in the column of the panel's icon buttons.
pub fn row_chevron() -> El {
    row()
        .size(space::MINI, space::MINI)
        .shrink_by(0.)
        .center()
        .child(icon(&crate::icons::CHEVRON_RIGHT, 12.).color(kit().c.icon_muted))
}

/// A search field around its input. Add what follows the input as children.
pub fn search_shell(input: El) -> El {
    search_frame()
        .child(icon(&settings::SEARCH, 16.).color(kit().c.icon_muted))
        .child(input)
}

/// What is typed into a search field. Add `on_edit`, and put it in a `search_shell`.
pub fn search_input(edit: &TextEdit, key: &'static str, placeholder: &str) -> El {
    let k = &*kit();
    text_input(edit, k.ty.ui)
        .key(key)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .label(placeholder)
}

/// `search_shell` without its icon, for when there is no room.
pub fn search_frame() -> El {
    let k = &*kit();
    row()
        .w_full()
        .h(CONTROL)
        .px(12.)
        .gap(8.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .hover(ink().context.field_hover)
        .focus_within_ring(1., 0., k.c.border_focus)
}

fn fold(id: &str, starts_folded: bool) {
    settings::change(|p| {
        let ids = if starts_folded {
            &mut p.unfolded
        } else {
            &mut p.folded
        };
        match ids.iter().position(|toggled| toggled == id) {
            Some(at) => {
                ids.remove(at);
            }
            None => ids.push(id.into()),
        }
    });
}

/// A titled block of the inspector. Pressing the title folds it away, which is remembered.
pub fn section(title: &str, trailing: Vec<El>, body: Vec<El>) -> El {
    block(title, title, false, trailing, body)
}

/// `section` that shows only its title until someone opens it, which is remembered under `id`.
pub fn folded_section(id: &str, title: &str, body: Vec<El>) -> El {
    block(id, title, true, vec![], body)
}

pub(crate) fn block(
    id: &str,
    title: &str,
    starts_folded: bool,
    trailing: Vec<El>,
    body: Vec<El>,
) -> El {
    let k = &*kit();
    let folds = !body.is_empty();
    let prefs = settings::prefs();
    let toggled = if starts_folded {
        &prefs.unfolded
    } else {
        &prefs.folded
    };
    let folded = folds && toggled.iter().any(|toggled| toggled == id) != starts_folded;
    let mut name = row()
        .key("fold")
        .h_full()
        .grow(1.)
        .min_w(0.)
        .gap(space::LABEL)
        .items_center();
    if folds {
        let glyph = if folded {
            &crate::icons::CHEVRON_RIGHT
        } else {
            &crate::icons::CHEVRON_DOWN
        };
        let own = id.to_owned();
        name = k
            .interactive(name)
            .role("button")
            .label(t(title))
            .expanded(!folded)
            .keyboard_focus_only()
            .on_press(move |_: &mut Ink| fold(&own, starts_folded))
            .child(icon(glyph, 12.).color(k.c.icon_muted));
    }
    let head = row()
        .h(space::SMALL)
        .items_center()
        .gap(space::HAIR)
        .child(
            name.child(
                text(t(title))
                    .font(k.ty.ui_medium)
                    .color(if folds { k.c.text_base } else { k.c.text_muted })
                    .truncate(),
            ),
        )
        .children(trailing);
    col()
        .key(format!("section/{id}"))
        .px(EDGE)
        .pt(space::TIGHT)
        .pb(if folded || !folds {
            space::TIGHT
        } else {
            space::FIELD
        })
        .gap(space::TIGHT)
        .child(head)
        .children(if folded { vec![] } else { body })
}

pub fn pair(a: El, b: El) -> El {
    row()
        .gap(space::FIELD)
        .items_center()
        .child(a.grow(1.).min_w(0.))
        .child(b.grow(1.).min_w(0.))
}

/// `pair` for fields whose label is a word. They stack where two don't fit.
pub fn word_pair(a: El, b: El) -> El {
    if is_tight() {
        col().w_full().gap(8.).child(a).child(b)
    } else {
        pair(a, b)
    }
}

/// Rune places the pointer caret after focus handlers. Select the value once that
/// click has settled, unless a drag or typing has already changed the selection.
pub fn select_on_entry(
    s: &mut Ink,
    tx: &mut Tx,
    field: impl Fn(&mut Ink) -> Option<&mut rune::TextEdit> + 'static,
) {
    let Some(edit) = field(s) else { return };
    let initial = edit.text.clone();
    let tab = s.tab_id;
    tx.after_presented(move |s: &mut Ink, _, _| {
        if s.tab_id == tab
            && let Some(edit) = field(s)
            && edit.focused
            && edit.text == initial
            && edit.anchor == edit.focus
        {
            edit.set_selection(0, edit.text.len());
        }
    });
}

/// An inspector value: a label that scrubs, and text that commits on Return or when focus leaves.
pub fn field(s: &Ink, key: &'static str, label: &'static str, help: &str) -> El {
    let k = &*kit();
    let edit = &s.fields[key];
    let numeric = inspector::is_numeric(key);
    let cell = matches!(
        key,
        "x" | "y"
            | "width"
            | "height"
            | "rotation"
            | "radius"
            | "font_size"
            | "line_height"
            | "letter_spacing"
    );
    let full_wet = ink().wet.is_some() && !settings::prefs().compact;
    let geometry = full_wet && matches!(key, "x" | "y" | "width" | "height" | "rotation");
    let value_inset = if key == "rotation" { 45. } else { 28. };
    let mono = if geometry {
        rune::TextStyle {
            size: k.text_size(11.),
            ..k.ty.mono
        }
        .lh(k.text_size(14.))
    } else {
        k.ty.mono
    };
    let narrow = is_tight() || cell;
    let mut tag = row()
        .key(format!("scrub/{key}"))
        .h_full()
        .pl(if cell { space::LABEL } else { control_inset() })
        .pr(if cell { space::TIGHT } else { space::LABEL })
        .items_center()
        .child(
            text(t(label))
                .font(if cell { mono } else { k.ty.ui })
                .color(k.c.text_muted),
        );
    if geometry {
        tag = tag.pl(10.).pr(9.).w(value_inset).shrink_by(0.);
    } else if !narrow {
        tag = tag.min_w(40.);
    } else if !cell && numeric && label.chars().count() == 1 {
        tag = tag.w(26.);
    }
    if numeric {
        let liquid = ink().wet.is_some();
        tag = tag
            .cursor(rune::Cursor::ResizeEw)
            .on_drag(move |s: &mut Ink, d: &mut Drag, tx| match d.phase {
                Phase::Down => {
                    d.data_xy[0] = 0.;
                    s.finish_drafts();
                    s.cancel_preview();
                    let mut grab = inspector::grab(s);
                    grab.spacing = inspector::tidy::FIELDS.contains(&key);
                    s.grab = Some(grab);
                }
                Phase::Up if d.cancelled() => {
                    if liquid {
                        wet::scrub(key, false, tx);
                    }
                    s.cancel_preview();
                }
                phase => {
                    let by = if liquid {
                        if d.data_xy[0] == 0. && d.dx.abs() < 3. {
                            if phase == Phase::Up {
                                s.cancel_preview();
                                tx.focus(format!("field/{key}"), false);
                            }
                            return;
                        }
                        if d.data_xy[0] == 0. || phase == Phase::Up {
                            wet::scrub(key, phase != Phase::Up, tx);
                            d.data_xy[0] = 1.;
                        }
                        let scale = if key == "rotation" && tx.mods().shift {
                            15.
                        } else {
                            inspector::key_step(key, tx.mods().shift)
                        };
                        d.dx.round() * scale
                    } else {
                        let step = if tx.mods().shift { 10. } else { 1. } * inspector::step(key);
                        (d.dx / 2.).round() * step
                    };
                    if phase == Phase::Up && by == 0. {
                        s.cancel_preview();
                    } else {
                        inspector::offset(s, key, by, phase == Phase::Up);
                    }
                }
            });
    }
    let style = if key == "name" {
        ink().panel_title
    } else if numeric {
        mono
    } else if narrow {
        k.ty.ui
    } else {
        k.ty.text_small_medium
    };
    let scrub = geometry && !edit.focused;
    let inset = if scrub {
        value_inset
    } else if label.is_empty() && !(full_wet && key == "opacity") {
        7.
    } else {
        0.
    };
    let input = text_input(edit, style)
        .key(format!("field/{key}"))
        .single_line()
        .grow(1.)
        .min_w(0.)
        .pl(inset)
        .pr(if narrow { 2. } else { 6. })
        .color(k.c.text_base)
        .placeholder(
            if inspector::is_mixed(s, key) {
                t("Mixed")
            } else {
                ""
            },
            k.c.text_faint,
        )
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(t(help))
        .on_edit(move |s: &mut Ink| s.fields.get_mut(key).expect("every field has an editor"))
        .on_input_change(move |s: &mut Ink, _| inspector::typing(s, key))
        .on_submit(move |s: &mut Ink, tx| {
            inspector::commit(s, key);
            tx.blur();
        })
        .on_focus_change(move |s: &mut Ink, focused, tx| {
            if focused {
                inspector::begin(s, key);
                select_on_entry(s, tx, move |s| s.fields.get_mut(key));
            } else {
                inspector::leave(s, key);
            }
        })
        .on_input_key(move |s: &mut Ink, e, tx| match e.key {
            Key::Escape => {
                inspector::revert(s, key);
                tx.blur();
                true
            }
            Key::Up | Key::Down if numeric => {
                let sign = if e.key == Key::Up { 1. } else { -1. };
                inspector::step_by(s, key, sign * inspector::key_step(key, e.mods.shift));
                true
            }
            _ => false,
        });
    let base = if cell {
        ink().context.cell
    } else {
        ink().field
    };
    let input = if scrub && key == "rotation" && !edit.text.is_empty() {
        let value = edit.text.parse::<f32>().map_or_else(
            |_| edit.text.clone(),
            |v| {
                let degrees = v.rem_euclid(360.);
                format!(
                    "{:.1}",
                    if degrees > 180. {
                        degrees - 360.
                    } else {
                        degrees
                    }
                )
            },
        );
        input.h_full().color(Color::TRANSPARENT).child(
            row()
                .pin(Some(inset), Some(0.), Some(0.), Some(0.))
                .items_center()
                .a11y_hidden()
                .child(
                    text(format!("{}°", value.trim_end_matches(".0")))
                        .font(style)
                        .color(k.c.text_base)
                        .truncate(),
                ),
        )
    } else {
        input
    };
    let field = row()
        .h(CONTROL)
        .items_center()
        .radius(k.radius.sm)
        .fill(base)
        .hover(ink().context.field_hover)
        .focus_within_ring(1., 0., k.c.border_focus);
    let field = if scrub {
        field.child(input).child(tag.w_full().absolute(0., 0.))
    } else {
        field
            .children((!label.is_empty()).then_some(tag))
            .child(input)
    };
    let field = if geometry { field } else { field.help(t(help)) };
    if numeric {
        wet::field(key, base, field)
    } else {
        field
    }
}

/// `field` for a number that can follow a variable. It shows the variable's name while it does.
pub fn linked_field(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    path: &'static str,
    label: &'static str,
    help: &str,
) -> El {
    tokens::control(s, layer, Subject::Property(path), label, |_, link| {
        field(s, key, label, help).child(link)
    })
}

/// Commands as a row of icons, with their names and keys in the tooltips. Ones that can’t run now
/// are dimmed and say why when pressed.
pub fn action_choices(s: &Ink, key: &'static str, options: &[(&'static Icon, &str)]) -> El {
    let k = &*kit();
    let mut out = row()
        .key(key)
        .h(CONTROL)
        .padding(2.)
        .gap(2.)
        .radius(k.radius.sm)
        .fill(ink().field);
    for (glyph, id) in options {
        let Some(action) = Action::find(id) else {
            continue;
        };
        let color = if (action.ready)(s).is_ok() {
            k.c.icon_muted
        } else {
            k.c.text_faint
        };
        out = out.child(keyboard_button(
            k.interactive(
                row()
                    .key(action.id)
                    .grow(1.)
                    .center()
                    .radius(k.radius.xs)
                    .role("button")
                    .label(t(action.title))
                    .help(t(action.title))
                    .help_keys(action.caps())
                    .on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx))
                    .child(icon(*glyph, 16.).color(color)),
            ),
        ));
    }
    wet::segments(key, false, None, out)
}

/// One of a few choices, as icons.
pub fn choices(
    key: &'static str,
    options: &[(&'static Icon, &'static str)],
    current: Option<usize>,
    pick: impl Fn(&mut Ink, usize) + Clone + 'static,
) -> El {
    let k = &*kit();
    let mut out = row()
        .key(key)
        .h(CONTROL)
        .padding(2.)
        .gap(2.)
        .radius(k.radius.sm)
        .fill(ink().field);
    for (index, (glyph, label)) in options.iter().enumerate() {
        let on = current == Some(index);
        let pick = pick.clone();
        let button = keyboard_button(
            row()
                .key(format!("{key}/{index}"))
                .grow(1.)
                .center()
                .radius(k.radius.xs)
                .role("button")
                .label(t(label))
                .help(t(label))
                .a11y_selected(on)
                .on_press(move |s: &mut Ink| pick(s, index))
                .child(icon(*glyph, 16.).color(if on { ink().on_row } else { k.c.icon_muted })),
        );
        out = out.child(if on {
            button.fill(ink().row)
        } else {
            k.interactive(button)
        });
    }
    wet::segments(key, false, current, out)
}

/// A menu's trigger that looks like a field with a value.
pub fn select_trigger(label: &str, shown: &str) -> El {
    let k = &*kit();
    let (font, label_width) = if is_tight() {
        (k.ty.small, 0.)
    } else {
        (k.ty.ui, 23.)
    };
    keyboard_button(
        k.interactive(
            row()
                .w_full()
                .h(CONTROL)
                .pl(control_inset())
                .pr(6.)
                .gap(6.)
                .items_center()
                .radius(k.radius.sm)
                .fill(ink().field),
        ),
    )
    .hover(ink().context.field_hover)
    .children((!label.is_empty()).then(|| {
        text(label.to_owned())
            .font(font)
            .color(k.c.text_muted)
            .min_w(label_width)
    }))
    .child(
        text(shown.to_owned())
            .font(font)
            .color(k.c.text_base)
            .truncate()
            .grow(1.),
    )
    .child(icon(&crate::icons::CHEVRON_DOWN, 12.).color(k.c.icon_muted))
}

/// A value picked from a list, drawn like a field.
pub fn select(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &'static str,
    options: &[(&str, &str)],
    current: Option<&str>,
    pick: impl Fn(&mut Ink, &str, &mut Tx) + Clone + 'static,
) -> El {
    let options: Vec<(&str, &str)> = options.iter().map(|(id, name)| (*id, t(name))).collect();
    select_names(s, layer, key, label, &options, current, pick)
}

/// `select` for options the user named, such as fonts or variables, shown exactly as they are.
pub fn select_names(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &'static str,
    options: &[(&str, &str)],
    current: Option<&str>,
    pick: impl Fn(&mut Ink, &str, &mut Tx) + Clone + 'static,
) -> El {
    select_menu(s, layer, key, label, options, current, |el| el, pick)
}

/// `select_names` with its trigger changed by `dress`, such as inside a field that has a fill.
#[allow(clippy::too_many_arguments)]
pub fn select_menu(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &'static str,
    options: &[(&str, &str)],
    current: Option<&str>,
    dress: impl FnOnce(El) -> El,
    pick: impl Fn(&mut Ink, &str, &mut Tx) + Clone + 'static,
) -> El {
    let open = s.open == Some(Open::Select(key));
    let shown = options
        .iter()
        .find(|(id, _)| Some(*id) == current)
        .map_or(t("Mixed"), |(_, label)| label);
    let label = if label.is_empty() { "" } else { t(label) };
    let trigger = dress(select_trigger(label, shown).key(format!("{key}/value")));
    let mut menu = rune_kit::Menu::new(key)
        .label(label)
        .open(open)
        .min_width(128.)
        .trigger(trigger)
        .on_toggle(move |s: &mut Ink| {
            s.open = if s.open == Some(Open::Select(key)) {
                None
            } else {
                Some(Open::Select(key))
            }
        })
        .on_close(|s: &mut Ink| s.open = None);
    for (id, label) in options {
        let (value, pick) = (id.to_string(), pick.clone());
        menu = menu.item(
            rune_kit::MenuItem::new(*label)
                .checked(Some(*id) == current)
                .on_select_tx(move |s: &mut Ink, tx| {
                    s.open = None;
                    pick(s, &value, tx);
                }),
        );
    }
    menu.pour(&menu_kit(), layer)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A panel on the right. It is as wide as the inspector and resizes unless that is compact.
pub fn right_panel(s: &Ink, panel: El) -> El {
    let width = crate::extensions::right_width(s);
    let panel = fit_right_panel(s, panel.w(width));
    if settings::prefs().compact {
        panel
    } else {
        let most = s.place().right_most.min(settings::INSPECTOR_WIDTH[1]);
        resizable(
            panel,
            Side::Right,
            width,
            [settings::INSPECTOR_WIDTH[0], most],
        )
    }
}

// Short windows can leave less room than the fixed header and footer need.
pub fn fit_right_panel(s: &Ink, panel: El) -> El {
    let room = s.right_panel_room();
    if room >= MIN_RIGHT_BODY {
        return panel;
    }
    col()
        .key("right-panel-scroll")
        .w(crate::extensions::right_width(s))
        .max_h(PANEL_HEADER + room + crate::chrome::right_header_space(s))
        .clip_rounded(kit().radius.xl)
        .scroll(ScrollSpec::default())
        .child(panel.shrink_by(0.))
}

/// A side panel `width` wide whose inner edge drags. `side` is where in the window it sits.
/// Double-click the edge for the usual width. A window too small for the saved width keeps it.
pub fn resizable(panel: El, side: Side, width: f32, [low, high]: [f32; 2]) -> El {
    let k = &*kit();
    let set = move |p: &mut settings::Prefs, width: f32| match side {
        Side::Left => p.layers_width = width,
        Side::Right => p.inspector_width = width,
    };
    let usual = match side {
        Side::Left => settings::Prefs::default().layers_width,
        Side::Right => settings::Prefs::default().inspector_width,
    };
    let edge = el()
        .key("resize")
        .w(8.)
        .cursor(rune::Cursor::ResizeEw)
        .role("separator")
        .label(t("Resize panel"))
        .hover(k.c.hover)
        .on_drag(move |_: &mut Ink, d: &mut Drag, tx| {
            tx.instant();
            match d.phase {
                Phase::Down => {
                    let prefs = settings::prefs();
                    let saved = match side {
                        Side::Left => prefs.layers_width,
                        Side::Right => prefs.inspector_width,
                    };
                    d.data_xy = [width, saved];
                }
                Phase::Up if d.cancelled() => settings::preview(|p| set(p, d.data_xy[1])),
                phase => {
                    let [start, saved] = d.data_xy;
                    let by = if side == Side::Left { d.dx } else { -d.dx };
                    let next = if d.clicks == 2 {
                        usual
                    } else if by == 0. || low >= high {
                        saved
                    } else {
                        (start + by).clamp(low, high)
                    };
                    if phase == Phase::Up {
                        settings::change(|p| set(p, next));
                    } else {
                        settings::preview(|p| set(p, next));
                    }
                }
            }
        });
    // The edge straddles the panel’s border, so it doesn’t cover the scroll bar.
    let edge = match side {
        Side::Left => edge.pin(None, Some(13.), Some(0.), Some(13.)),
        Side::Right => edge.pin(Some(0.), Some(13.), None, Some(13.)),
    };
    el().key(match side {
        Side::Left => "left-panel-bounds",
        Side::Right => "right-panel-bounds",
    })
    .w(width + 6.)
    .pl(if side == Side::Right { 6. } else { 0. })
    .child(panel.w(width).shrink_by(0.))
    .child(edge)
}
