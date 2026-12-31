//! Effect and blend previews share the same selection and commit path as the list menus.
mod thumbnail;

use ink_model::Command;
use rune::{El, Key, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Placement, Popover};

use super::act;
use crate::{
    settings::t,
    state::{Ink, Open},
    theme::{ink, kit},
    wet::{self, Pours},
    widgets::{keyboard_button, select, select_trigger},
};

type OptionRow = (&'static str, &'static str);

const BLENDS: [OptionRow; ink_model::Blend::ALL.len()] = [
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("darken", "Darken"),
    ("lighten", "Lighten"),
    ("color-dodge", "Dodge"),
    ("color-burn", "Burn"),
    ("hard-light", "Hard light"),
    ("difference", "Difference"),
    ("exclusion", "Exclusion"),
    ("luminosity", "Luminosity"),
    ("linear-dodge", "Linear dodge"),
    ("linear-burn", "Linear burn"),
    ("soft-light", "Soft light"),
    ("hue", "Hue"),
    ("saturation", "Saturation"),
    ("color", "Colour"),
];

const EFFECTS: [OptionRow; 10] = [
    ("drop_shadow", "Shadow"),
    ("glow", "Glow"),
    ("layer_blur", "Blur"),
    ("gray", "Gray"),
    ("sharpen", "Sharpen"),
    ("invert", "Invert"),
    ("inner_shadow", "Inner shadow"),
    ("backdrop_blur", "Backdrop blur"),
    ("glass", "Glass"),
    ("shader", "Shader"),
];

fn leave(s: &mut Ink) {
    if s.ext.appearance.tile.take().is_some() {
        s.cancel_preview();
    }
}

fn close(s: &mut Ink) {
    leave(s);
    s.open = None;
}

#[allow(clippy::too_many_arguments)]
pub(super) fn choose(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &'static str,
    options: &[OptionRow],
    current: Option<&str>,
    action: &'static str,
    commands: impl Fn(&Ink, &[String], &str) -> Vec<Command> + Copy + 'static,
) -> El {
    let commit = move |s: &mut Ink, value: &str, _: &mut Tx| {
        close(s);
        act(s, action, |s, ids| commands(s, ids, value));
    };
    if ink().wet.is_none() {
        return select(s, layer, key, label, options, current, commit);
    }
    let effects = key == "effect-kind";
    let (choices, columns, width, height): (&[OptionRow], usize, f32, f32) = if effects {
        (&EFFECTS, 3, 242., 170.)
    } else {
        (&BLENDS, 4, 318., 256.)
    };
    let title = if effects { "Effect" } else { "Blend mode" };
    let shown = options
        .iter()
        .find(|(id, _)| Some(*id) == current)
        .map_or("Mixed", |(_, label)| *label);
    let open = s.open == Some(Open::Select(key));
    let trigger = select_trigger(t(label), t(shown)).label(t(title)).on_press(
        move |s: &mut Ink, tx: &mut Tx| {
            if s.open == Some(Open::Select(key)) {
                close(s);
            } else {
                s.finish_drafts();
                s.cancel_preview();
                s.ext.appearance.tile = None;
                s.open = Some(Open::Select(key));
                if tx.by_keys() {
                    tx.focus(format!("{key}/tile/0"), true);
                }
            }
        },
    );
    let mut popup = Popover::new(key)
        .label(t(title))
        .open(open)
        .placement(Placement::Left)
        .gutter(12.)
        .padding(8.)
        .width(width)
        .trigger(trigger)
        .on_close(close);
    if open {
        let k = &*kit();
        let scroll = format!("{key}/options");
        let count = choices.len();
        let mut grid = col().gap(2.).shrink_by(0.);
        for (r, chunk) in choices.chunks(columns).enumerate() {
            let mut line = row().gap(2.).h(84.).shrink_by(0.);
            for (c, &(value, caption)) in chunk.iter().enumerate() {
                let index = r * columns + c;
                let id = format!("{key}/tile/{index}");
                let checked = !effects && current == Some(value);
                let mut tile = col()
                    .key(id.clone())
                    .size(74., 84.)
                    .pt(5.)
                    .gap(5.)
                    .items_center()
                    .role("button")
                    .label(t(caption))
                    .help(t(caption))
                    .child(
                        el().size(64., 52.)
                            .pixels(&thumbnail::image(value))
                            .a11y_hidden(),
                    )
                    .child(
                        text(t(caption))
                            .font(k.ty.small.lh(16.))
                            .color(k.c.text_muted)
                            .truncate(),
                    )
                    .on_hover_change(move |s: &mut Ink, on, _| {
                        if s.open != Some(Open::Select(key)) {
                            return;
                        }
                        if on {
                            let preview = commands(s, &s.selection, value);
                            s.ext.appearance.tile = Some((key, value));
                            s.preview(preview);
                        } else if s.ext.appearance.tile == Some((key, value)) {
                            leave(s);
                        }
                    })
                    .on_key(move |_: &mut Ink, e, tx| {
                        let next = match e.key {
                            Key::Left => index.saturating_sub(1),
                            Key::Right => (index + 1).min(count - 1),
                            Key::Up => index.saturating_sub(columns),
                            Key::Down => (index + columns).min(count - 1),
                            Key::Home => 0,
                            Key::End => count - 1,
                            _ => return false,
                        };
                        let name = format!("{key}/tile/{next}");
                        tx.focus(name.clone(), true);
                        tx.scroll_into_view_in(format!("{key}/options"), name);
                        true
                    })
                    .on_press(move |s: &mut Ink, tx: &mut Tx| commit(s, value, tx));
                if checked {
                    tile = tile.fill(k.c.hover);
                }
                line = line.child(wet::row(
                    id,
                    k.c.layer_01,
                    k.c.text_muted,
                    keyboard_button(tile),
                ));
            }
            grid = grid.child(line);
        }
        let body = col()
            .key(scroll)
            .size(width - 16., height)
            .scroll(ScrollSpec::default())
            .child(grid);
        popup = popup.child(k.scroll_bar(body));
    }
    popup.pour_left(&kit(), layer)
}
