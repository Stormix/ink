//! The script panel and the inspector section for a generated frame.

use crate::widgets::Button;
use ink_model::Command;
use ink_script::{Input, InputKind, PRESETS, Preset};
use rune::{El, Key, ScrollSpec, col, el, row, text, text_input};
use rune_kit::{ButtonVariant, Hsv, headless::ColorPicker};
use serde_json::{Value, json};

use super::{BACK, Form, KEEP, Other, Place, RELOAD, SCRIPT, State, note, run, shelf};
use crate::{
    icons::icon,
    settings::{self, t, tf},
    state::{Ink, patch},
    theme::space::EDGE,
    theme::{ink, kit},
    widgets::{CONTROL, control_inset, mini, section as block, text_action},
};

const SOURCE_HEIGHT: f32 = 220.;
const ROW: f32 = 38.;
const ACTIONS: f32 = CONTROL + 20.;

/// Scripts to choose from, or the chosen one with its inputs.
pub fn panel(s: &Ink) -> El {
    let state = &s.ext.scripts;
    let mut panel = col().w_full();
    let mut height = s.right_panel_height();
    if let Some(status) = status_row(state) {
        panel = panel.child(status);
        height -= ROW;
    }
    panel.child(match &state.chosen {
        Some(form) => chosen(s, form, height),
        None => {
            state.watched.set(true);
            scroll(browse(s), height)
        }
    })
}

fn scroll(body: El, height: f32) -> El {
    kit().scroll_bar(
        col()
            .key("scripts")
            .w_full()
            .max_h(height)
            .scroll(ScrollSpec::default())
            .child(body.shrink_by(0.)),
    )
}

fn status_row(state: &State) -> Option<El> {
    let k = &*kit();
    let (form, status, action) = match &state.other {
        Some(Other::Draft(form)) => (form, t("Draft"), Some(("script-result-back", t("Return")))),
        _ if let Some(form) = &state.running => {
            if state
                .chosen
                .as_ref()
                .is_some_and(|active| active.run_id == form.run_id)
            {
                return None;
            }
            (form, t("Running"), None)
        }
        Some(Other::Result(form)) => {
            let status = if form.error.is_some() {
                t("Failed")
            } else {
                t("Finished")
            };
            (form, status, Some(("script-result-open", t("Reopen"))))
        }
        None => return None,
    };
    let mut line = row()
        .key("script-status")
        .w_full()
        .h(ROW)
        .px(EDGE)
        .gap(8.)
        .items_center()
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(
            text(form.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help(form.name.clone()),
        )
        .child(
            text(status)
                .font(k.ty.small)
                .color(
                    if form.error.is_some() && matches!(state.other, Some(Other::Result(_))) {
                        k.c.danger.fg
                    } else {
                        k.c.text_muted
                    },
                )
                .role("status"),
        );
    if let Some((key, action)) = action {
        line = line.child(text_action(
            Button::new(action)
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Ink, tx: &mut rune::Tx| s.ext.scripts.swap(tx))
                .build(k)
                .key(key)
                .label(format!("{action} {}", form.name)),
        ));
    }
    Some(line)
}

/// The inputs behind the selected frame, for the inspector.
pub fn section(s: &Ink) -> Option<El> {
    let form = s.ext.scripts.layer.as_ref()?;
    let mut body = vec![
        text(form.name.clone())
            .font(kit().ty.ui)
            .color(kit().c.text_base)
            .truncate(),
    ];
    body.extend(inputs(s, form, Place::Layer));
    body.push(note(t(
        "Running it again replaces everything inside this frame.",
    )));
    body.push(
        row()
            .gap(8.)
            .child(run_button(s, form, Place::Layer, t("Run again")))
            .child(
                Button::new(t("Detach script"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Ink| detach(s))
                    .build(&kit())
                    .h(CONTROL)
                    .help(t("Keep the layers and forget the script")),
            ),
    );
    body.extend(report(form));
    body.push(code_toggle(form, Place::Layer));
    body.extend(source(form, Place::Layer));
    Some(block(t("Script"), vec![], body))
}

fn detach(s: &mut Ink) {
    let Some((id, _)) = s
        .ext
        .scripts
        .layer
        .as_ref()
        .and_then(|form| form.target.clone())
    else {
        return;
    };
    if s.finish_drafts() {
        let patch = patch([("script", Value::Null)]);
        s.apply("Detach script", vec![Command::Update { id, patch }]);
    }
}

// Choosing

fn browse(s: &Ink) -> El {
    let k = &*kit();
    let mut out = col().w_full().child(
        row().key("scripts-open").px(EDGE).py(8.).child(
            Button::new(t("Open script"))
                .leading_with(|color| icon(&SCRIPT, 16.).color(color))
                .on_press(shelf::open_file)
                .build(k)
                .h(CONTROL)
                .help(t("Choose a JavaScript file. It won’t run until you say so")),
        ),
    );
    let own = &s.ext.scripts.shelf.own;
    let reload = mini(
        "scripts-reload".into(),
        &RELOAD,
        t("Look for new scripts"),
        |s, _| shelf::list(s),
    );
    let mine = if own.is_empty() {
        vec![note(t(
            "Open a preset and choose Save a copy to start one of your own.",
        ))]
    } else {
        own.iter().map(mine).collect()
    };
    out = out.child(block(t("Your scripts"), vec![reload], mine));

    let mut categories: Vec<&str> = vec![];
    for preset in PRESETS {
        if !categories.contains(&preset.category) {
            categories.push(preset.category);
        }
    }
    for category in categories {
        let cards = PRESETS
            .iter()
            .filter(|preset| preset.category == category)
            .map(|preset| card(s, preset));
        let grid = el().mx(-4.).equal_columns(2).gap(8.).children(cards);
        out = out.child(block(t(category), vec![], vec![grid]));
    }
    out
}

fn mine(script: &shelf::Own) -> El {
    let k = &*kit();
    let path = script.path.clone();
    k.interactive(
        row()
            .key(format!("script/{}", script.path.display()))
            .h(26.)
            .mx(-8.)
            .px(8.)
            .gap(8.)
            .items_center()
            .radius(k.radius.sm)
            .role("button")
            .label(script.name.clone()),
    )
    .keyboard_focus_only()
    .on_press(move |s: &mut Ink| shelf::open(s, path.clone()))
    .child(icon(&SCRIPT, 16.).color(k.c.icon_muted))
    .child(
        text(script.name.clone())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .truncate()
            .grow(1.)
            .min_w(0.),
    )
}

fn card(s: &Ink, preset: &'static Preset) -> El {
    let k = &*kit();
    let [width, height] = shelf::BOX;
    let paper = row()
        .w_full()
        .h(height)
        .center()
        .radius(k.radius.xs)
        .fill(k.c.white);
    let paper = match s.ext.scripts.shelf.preview(preset.id) {
        Some(pixels) => paper.child(
            el().size(width, height)
                .pixels_fit(pixels, rune::SurfaceFit::Fit),
        ),
        None => paper,
    };
    k.interactive(
        col()
            .key(format!("preset/{}", preset.id))
            .min_w(0.)
            .padding(4.)
            .gap(4.)
            .radius(k.radius.sm)
            .role("button")
            .label(t(preset.name)),
    )
    .keyboard_focus_only()
    .on_press(move |s: &mut Ink, tx: &mut rune::Tx| shelf::choose(s, preset, tx))
    .child(paper)
    .child(
        text(t(preset.name))
            .font(k.ty.small)
            .color(k.c.text_base)
            .truncate(),
    )
}

// The chosen script

fn chosen(s: &Ink, form: &Form, height: f32) -> El {
    let k = &*kit();
    let mut head = row()
        .key("script-head")
        .h(ROW)
        .pl(12.)
        .pr(EDGE)
        .gap(4.)
        .items_center()
        .child(mini(
            "script-back".into(),
            &BACK,
            if matches!(s.ext.scripts.other, Some(Other::Draft(_))) {
                t("Return to draft")
            } else {
                t("All scripts")
            },
            |s, tx| {
                let state = &mut s.ext.scripts;
                if matches!(state.other, Some(Other::Draft(_))) {
                    state.swap(tx);
                    return;
                }
                state.chosen = None;
                tx.scroll_to_instant("scripts", 0., 0.);
            },
        ))
        .child(
            text(form.name.clone())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        );
    if form.path.is_none() && form.target.is_none() {
        head = head.child(mini(
            "script-keep".into(),
            &KEEP,
            t("Save a copy to your scripts"),
            |s, _| {
                if let Some(form) = &s.ext.scripts.chosen {
                    let (name, source) = (form.name.clone(), form.source.clone());
                    shelf::keep(s, name, source);
                }
            },
        ));
    }
    let mut body = report(form);
    if !form.header.description.is_empty() {
        body.push(note(form.header.description.clone()));
    }
    if form.target.is_none() {
        body.extend(inputs(s, form, Place::Panel));
    }
    if let Some(path) = &form.path {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        body.push(note(tf("Each run reads {0} again.", &[&file])).help(path.display().to_string()));
    }
    body.extend(source(form, Place::Panel));
    col()
        .w_full()
        .child(head)
        .child(scroll(
            col().px(EDGE).pb(12.).gap(8.).children(body),
            height - ROW - ACTIONS,
        ))
        .child(actions(s, form))
}

fn actions(s: &Ink, form: &Form) -> El {
    let k = &*kit();
    let mut actions = row()
        .w_full()
        .h(ACTIONS)
        .px(EDGE)
        .gap(12.)
        .items_center()
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(code_toggle(form, Place::Panel))
        .child(el().grow(1.));
    if let Some(id) = form
        .result_frame
        .as_ref()
        .or_else(|| form.target.as_ref().map(|(id, _)| id))
    {
        let id = id.clone();
        let active = s.full().nodes.contains_key(&id);
        actions = actions.child(
            Button::new(t("Show frame"))
                .variant(if form.target.is_some() {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .disabled(!active)
                .on_press(move |s: &mut Ink| {
                    if s.finish_drafts() {
                        s.reveal_layer(&id);
                    }
                })
                .build(k)
                .key("script-show-frame")
                .h(CONTROL),
        );
    }
    if form.target.is_none() {
        let label = if form.error.is_some() {
            t("Try again")
        } else {
            t("Run script")
        };
        actions = actions.child(run_button(s, form, Place::Panel, label));
    }
    actions
}

fn run_button(s: &Ink, form: &Form, place: Place, label: &str) -> El {
    let state = &s.ext.scripts;
    let running = state
        .running
        .as_ref()
        .is_some_and(|run| form.run_id == run.run_id);
    Button::new(if running { t("Running") } else { label })
        .variant(ButtonVariant::Contrast)
        .disabled(state.running.is_some())
        .on_press(move |s: &mut Ink| run::start(s, place))
        .build(&kit())
        .key(format!("script-run/{place:?}"))
        .h(CONTROL)
}

/// What the last run said.
fn report(form: &Form) -> Vec<El> {
    let k = &*kit();
    let mut out = vec![];
    if let Some(error) = &form.error {
        out.push(
            text(error.clone())
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .selectable(true)
                .role("alert"),
        );
    }
    if !form.logs.is_empty() {
        out.push(
            text(form.logs.join("\n"))
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .wrap()
                .max_lines(40)
                .selectable(true),
        );
    }
    out
}

/// The code, so it can be read before it runs.
fn code_toggle(form: &Form, place: Place) -> El {
    let k = &*kit();
    let label = if form.source_open {
        t("Hide code")
    } else {
        t("Show code")
    };
    let toggle = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Ink, tx: &mut rune::Tx| {
            if let Some(form) = s.ext.scripts.form_mut(place) {
                form.source_open = !form.source_open;
                if place == Place::Panel && form.source_open {
                    tx.scroll_into_view_in("scripts", "script-source/Panel");
                }
            }
        })
        .build(k)
        .key(format!("script-code/{place:?}"));
    text_action(toggle)
}

fn source(form: &Form, place: Place) -> Option<El> {
    let k = &*kit();
    if !form.source_open {
        return None;
    }
    Some(
        k.scroll_bar(
            col()
                .key(format!("script-source/{place:?}"))
                .w_full()
                .max_h(SOURCE_HEIGHT)
                .padding(8.)
                .radius(k.radius.sm)
                .fill(ink().field)
                .scroll(ScrollSpec::default())
                .child(
                    text(form.source.clone())
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .wrap()
                        .selectable(true),
                ),
        ),
    )
}

// Inputs

fn inputs(s: &Ink, form: &Form, place: Place) -> Vec<El> {
    form.header
        .inputs
        .iter()
        .map(|input| {
            let k = &*kit();
            let control = match &input.kind {
                InputKind::Boolean => return toggle(form, input, place),
                InputKind::Number { .. } | InputKind::String => typed(form, input, place),
                InputKind::Color => color(form, input, place),
                InputKind::Enum(options) => {
                    let options = options
                        .iter()
                        .map(|option| (option.clone(), option.clone()));
                    pick(form, input, place, options)
                }
                InputKind::Ref => {
                    let nodes = s.committed().document.nodes.values();
                    let components = nodes
                        .filter(|node| node.component)
                        .map(|node| (node.id.clone(), node.name.clone()))
                        .take(100);
                    let none = (String::new(), t("None").to_owned());
                    pick(form, input, place, std::iter::once(none).chain(components))
                }
            };
            let mut out = col()
                .key(format!("script-input/{place:?}/{}", input.name))
                .w_full()
                .gap(4.)
                .child(text(input.label()).font(k.ty.small).color(k.c.text_muted))
                .child(control);
            if let Some(message) = form.wrong.get(&input.name) {
                out = out.child(
                    text(message.clone())
                        .font(k.ty.small)
                        .color(k.c.danger.fg)
                        .wrap(),
                );
            }
            out
        })
        .collect()
}

fn set(s: &mut Ink, place: Place, name: &str, value: Value) {
    if let Some(form) = s.ext.scripts.form_mut(place) {
        form.set(name, value);
    }
}

fn commit(s: &mut Ink, place: Place, name: &str) {
    if let Some(form) = s.ext.scripts.form_mut(place) {
        form.commit(name);
    }
}

fn toggle(form: &Form, input: &Input, place: Place) -> El {
    let on = form.values.get(&input.name).and_then(Value::as_bool) == Some(true);
    let name = input.name.clone();
    let switch = crate::widgets::labeled_switch(on, input.label())
        .on_toggle(move |s: &mut Ink| set(s, place, &name, json!(!on)))
        .build();
    row()
        .key(format!("script-input/{place:?}/{}", input.name))
        .h(CONTROL)
        .items_center()
        .child(switch)
}

fn typed(form: &Form, input: &Input, place: Place) -> El {
    let k = &*kit();
    let Some(edit) = form.edits.get(&input.name) else {
        return el();
    };
    let key = format!("script-field/{place:?}/{}", input.name);
    let step = match input.kind {
        InputKind::Number { step, .. } => Some(step),
        _ => None,
    };
    let (edited, submitted, left, keyed) = (
        input.name.clone(),
        input.name.clone(),
        input.name.clone(),
        input.name.clone(),
    );
    let field = text_input(edit, if step.is_some() { k.ty.mono } else { k.ty.ui })
        .key(key)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .px(control_inset())
        .color(k.c.text_base)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(step.is_some())
        .label(input.label())
        .on_edit(move |s: &mut Ink| {
            let scripts = &mut s.ext.scripts;
            let form = match place {
                Place::Panel => scripts.chosen.as_mut(),
                Place::Layer => scripts.layer.as_mut(),
            };
            form.and_then(|form| form.edits.get_mut(&edited))
                .unwrap_or(&mut scripts.spare)
        })
        .on_submit(move |s: &mut Ink, _| commit(s, place, &submitted))
        .on_focus_change(move |s: &mut Ink, focused, _| {
            if !focused {
                commit(s, place, &left);
            }
        })
        .on_input_key(move |s: &mut Ink, e, _| {
            let (Some(step), Key::Up | Key::Down) = (step, &e.key) else {
                return false;
            };
            commit(s, place, &keyed);
            let Some(form) = s.ext.scripts.form_mut(place) else {
                return true;
            };
            let by = if e.key == Key::Up { step } else { -step };
            let by = if e.mods.shift { by * 10. } else { by };
            let next = form.values.get(&keyed).and_then(Value::as_f64);
            let accepted = next
                .zip(form.input(&keyed))
                .and_then(|(value, input)| input.kind.accept(&json!(value + by)).ok());
            if let Some(value) = accepted {
                form.set(&keyed, value);
            }
            true
        });
    row()
        .w_full()
        .h(CONTROL)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .focus_within_ring(1., 0., k.c.border_focus)
        .child(field)
}

fn hex(form: &Form, name: &str) -> String {
    let value = form.values.get(name).and_then(Value::as_str);
    value.unwrap_or("#000000").to_owned()
}

fn color(form: &Form, input: &Input, place: Place) -> El {
    let k = &*kit();
    let value = hex(form, &input.name);
    let name = input.name.clone();
    let swatch = row()
        .key(format!("script-swatch/{place:?}/{name}"))
        .size(CONTROL, CONTROL)
        .shrink_by(0.)
        .center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .role("button")
        .label(t("Choose a colour"))
        .hover(k.c.hover)
        .on_press(move |s: &mut Ink| {
            let Some(form) = s.ext.scripts.form_mut(place) else {
                return;
            };
            let open = form.picking.as_ref().is_some_and(|(open, _)| *open == name);
            let hsv = || Hsv::from_hex(&hex(form, &name)[..7]).unwrap_or(Hsv::new(0., 0., 0.));
            form.picking = (!open).then(|| (name.clone(), hsv()));
        })
        .child(
            el().size(16., 16.)
                .radius(k.radius.xs)
                .fill(rune::color::hex(&value).unwrap_or(k.c.black))
                .border(1., k.c.border_strong),
        );
    let line = row()
        .gap(6.)
        .child(swatch)
        .child(typed(form, input, place).grow(1.).min_w(0.));
    let Some((_, hsv)) = form
        .picking
        .as_ref()
        .filter(|(open, _)| *open == input.name)
    else {
        return line;
    };
    let (changed, committed) = (input.name.clone(), input.name.clone());
    let width = match place {
        Place::Panel => 320.,
        Place::Layer => settings::inspector_width() - 34.,
    };
    let picker = crate::widgets::color_picker(
        ColorPicker::new(*hsv)
            .on_change(move |s: &mut Ink, hsv, _| recolor(s, place, &changed, hsv))
            .on_commit(move |s: &mut Ink, hsv, _| recolor(s, place, &committed, hsv)),
        width,
        110.,
    );
    col().w_full().gap(8.).child(line).child(picker)
}

/// Keeps the transparency the value already has, which the picker doesn't show.
fn recolor(s: &mut Ink, place: Place, name: &str, hsv: Hsv) {
    let Some(form) = s.ext.scripts.form_mut(place) else {
        return;
    };
    let [r, g, b] = hsv.to_srgb().map(|c| (c * 255.).round() as u8);
    let alpha = hex(form, name).get(7..).unwrap_or_default().to_owned();
    form.set(name, json!(format!("#{r:02X}{g:02X}{b:02X}{alpha}")));
    form.picking = Some((name.to_owned(), hsv));
}

fn pick(
    form: &Form,
    input: &Input,
    place: Place,
    options: impl Iterator<Item = (String, String)>,
) -> El {
    let k = &*kit();
    let current = form.values.get(&input.name).and_then(Value::as_str);
    let choices = options.map(|(value, label)| {
        let on = current == Some(value.as_str());
        let name = input.name.clone();
        let choice = row()
            .key(format!("script-choice/{place:?}/{name}/{value}"))
            .h(CONTROL)
            .px(control_inset())
            .max_w(190.)
            .items_center()
            .radius(k.radius.sm)
            .role("radio")
            .label(label.clone())
            .a11y_selected(on)
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| set(s, place, &name, json!(value)))
            .child(
                text(label)
                    .font(k.ty.small)
                    .color(if on { ink().on_row } else { k.c.text_base })
                    .truncate(),
            );
        if on {
            choice.fill(ink().row)
        } else {
            k.interactive(choice.fill(ink().field))
        }
    });
    row()
        .w_full()
        .flex_wrap()
        .gap(4.)
        .role("radiogroup")
        .label(input.label())
        .children(choices)
}
