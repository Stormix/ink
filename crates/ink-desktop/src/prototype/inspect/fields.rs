//! Small controls for the prototype section.

use std::{
    collections::BTreeSet,
    rc::Rc,
    sync::{LazyLock, Mutex},
};

use rune::{El, Key, TextEdit, Tx, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    settings::t,
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, control_inset},
};

const FIELD: &str = "prototype-field";

/// The one text being typed in the section.
pub struct Editing {
    key: String,
    /// The tab and the layer it is about.
    place: (u64, Option<String>),
    edit: TextEdit,
    before: String,
    commit: Rc<dyn Fn(&mut Ink, &str)>,
}

/// Menus are told apart by a name that lives as long as the program. There are only as many as
/// there are places in a list of steps.
pub fn name(name: String) -> &'static str {
    static NAMES: LazyLock<Mutex<BTreeSet<&'static str>>> = LazyLock::new(Mutex::default);
    let mut names = NAMES.lock().unwrap();
    if let Some(known) = names.get(name.as_str()) {
        return known;
    }
    let name: &'static str = Box::leak(name.into_boxed_str());
    names.insert(name);
    name
}

pub fn button(
    key: impl Into<String>,
    label: &str,
    dress: impl FnOnce(Button) -> Button,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    dress(Button::new(t(label)))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(press)
        .build(&kit())
        .key(key.into())
        .h(CONTROL)
}

pub fn checkbox(label: &str, on: bool, press: impl Fn(&mut Ink, bool) + 'static) -> El {
    row().h(24.).items_center().child(
        rune_kit::Checkbox::new(on)
            .label(t(label))
            .on_toggle(move |s: &mut Ink| press(s, !on))
            .build(&kit()),
    )
}

fn place(s: &Ink) -> (u64, Option<String>) {
    (s.tab_id, s.single().map(str::to_owned))
}

/// Commits what is being typed.
pub fn finish(s: &mut Ink) {
    let Some(editing) = s.ext.prototype.field.take() else {
        return;
    };
    let typed = editing.edit.text.to_string();
    // What someone types is about the layer they began with.
    if typed != editing.before && editing.place == place(s) {
        (editing.commit)(s, &typed);
    }
}

/// A value that turns into a text field when it is pressed.
pub fn text_box(
    s: &Ink,
    key: String,
    label: &str,
    shown: &str,
    commit: impl Fn(&mut Ink, &str) + 'static,
) -> El {
    let k = &*kit();
    let base = row()
        .h(CONTROL)
        .min_w(0.)
        .grow(1.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field);
    let inset = control_inset();
    let label = t(label);
    if let Some(editing) = s
        .ext
        .prototype
        .field
        .as_ref()
        .filter(|e| e.key == key && e.place == place(s))
    {
        let input = text_input(&editing.edit, k.ty.ui)
            .key(FIELD)
            .single_line()
            .grow(1.)
            .min_w(0.)
            .px(inset)
            .color(k.c.text_base)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .select_all_on_focus(true)
            .label(label)
            .on_edit(|s: &mut Ink| match &mut s.ext.prototype.field {
                Some(editing) => &mut editing.edit,
                None => &mut s.ext.prototype.spare,
            })
            .on_submit(|s: &mut Ink, tx| {
                finish(s);
                tx.blur();
            })
            .on_focus_change(|s: &mut Ink, focused, _| {
                if !focused {
                    finish(s);
                }
            })
            .on_input_key(|s: &mut Ink, e, tx| {
                let cancel = e.key == Key::Escape;
                if cancel {
                    s.ext.prototype.field = None;
                    tx.blur();
                }
                cancel
            });
        return base
            .focus_within_ring(1., 0., k.c.border_focus)
            .child(input);
    }
    let commit: Rc<dyn Fn(&mut Ink, &str)> = Rc::new(commit);
    let value = shown.to_owned();
    let empty = shown.is_empty();
    k.interactive(base.key(key.clone()).px(inset).role("button"))
        .keyboard_focus_only()
        .label(label)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            finish(s);
            let mut edit = TextEdit::default();
            edit.replace_text(value.clone());
            s.ext.prototype.field = Some(Editing {
                key: key.clone(),
                place: place(s),
                edit,
                before: value.clone(),
                commit: commit.clone(),
            });
            tx.focus(FIELD, false);
        })
        .child(
            text(if empty { label } else { shown }.to_owned())
                .font(k.ty.ui)
                .color(if empty { k.c.text_faint } else { k.c.text_base })
                .truncate()
                .grow(1.),
        )
}
