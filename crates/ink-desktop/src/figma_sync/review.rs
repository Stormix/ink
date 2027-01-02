//! Asks which version stays when both Ink and Figma changed the same thing.

use std::collections::BTreeMap;

use ink_model::{Command, Patch};
use ink_pen::figma::{
    merge::{About, Clash},
    outgoing::Stay,
};
use rune::{El, col, row, text};
use rune_kit::{ButtonVariant, Dialog, SegmentedControl};
use serde_json::{Value, json};

use super::design;
use crate::{
    design::review::swatch,
    icons,
    settings::{t, tf, tn},
    state::{Confirm, Ink, Offer},
    theme::{kit, space},
    widgets::{Button, mini},
};

const WIDTH: f32 = 560.;
const CHOICE: f32 = 160.;

/// The questions about a design, while someone answers them.
pub struct Review {
    design: String,
    items: Vec<Item>,
}

struct Item {
    clash: Clash,
    /// Whether the version that Ink didn't keep takes over.
    is_other: bool,
}

/// Keeps the open questions about the design on screen, from every page.
pub fn remember(s: &mut Ink, clashes: &BTreeMap<String, Vec<Clash>>) {
    let design = s.full().id.clone();
    let all: Vec<_> = clashes.values().flatten().cloned().collect();
    let last = s.ext.interchange.questions.get(&design);
    // Someone may be answering them while other edits keep coming.
    if last.is_some_and(|last| json!(last) == json!(all)) {
        return;
    }
    // The list on screen is about an older version now.
    s.confirm
        .take_if(|confirm| matches!(confirm, Confirm::Figma(review) if review.design == design));
    s.notice
        .take_if(|notice| matches!(notice.offer, Some(Offer::FigmaReview)));
    s.ext.interchange.questions.insert(design, all);
}

/// Whether one of these was not asked before.
pub fn has_new(s: &Ink, clashes: &[Clash]) -> bool {
    let open = open_questions(s);
    let is_known = |clash: &Clash| open.iter().any(|known| known.is_about_same(clash));
    clashes.iter().any(|clash| !is_known(clash))
}

fn open_questions(s: &Ink) -> &[Clash] {
    let questions = &s.ext.interchange.questions;
    questions.get(&s.full().id).map_or(&[], Vec::as_slice)
}

/// How many questions about the design on screen are open.
pub fn count(s: &Ink) -> usize {
    open_questions(s).len()
}

/// Keeps the list of what Figma didn't get from the design on screen.
pub fn keep(s: &mut Ink, stays: &[Stay]) {
    let design = s.full().id.clone();
    s.ext.interchange.stays.insert(design, stays.to_vec());
}

/// Each layer that has something Figma didn't get, with what that is.
pub fn stays(s: &Ink) -> Vec<(&str, String)> {
    let all = s.ext.interchange.stays.get(&s.full().id);
    let mut out: Vec<(&str, String)> = vec![];
    for Stay { name, what } in all.into_iter().flatten() {
        match out.iter_mut().find(|(own, _)| own == name) {
            Some((_, list)) => *list = format!("{list}, {}", t(what)),
            None => {
                let mut what = t(what).chars();
                let first = what.next().into_iter().flat_map(char::to_uppercase);
                out.push((name, first.chain(what).collect()));
            }
        }
    }
    out
}

/// Says what a sync did, and offers the questions it left. `sent` counts the edits that Figma took.
pub fn say(s: &mut Ink, name: &str, is_changed: bool, sent: usize) {
    let count = count(s);
    let stays = stays(s).len();
    let title = if sent > 0 {
        tf("Synced “{0}” with Figma", &[name])
    } else if is_changed || count > 0 {
        tf("Updated “{0}” from Figma", &[name])
    } else {
        tf("“{0}” is up to date with Figma", &[name])
    };
    if count == 0 {
        let mut detail = vec![];
        if sent > 0 {
            detail.push(tn(
                sent,
                "{0} change went to Figma.",
                "{0} changes went to Figma.",
            ));
        }
        if stays > 0 {
            detail.push(tn(
                stays,
                "{0} layer has changes that stay in Ink.",
                "{0} layers have changes that stay in Ink.",
            ));
        }
        s.say(title, detail.join(" "));
        if stays > 0 {
            s.offer(Offer::FigmaStays);
        }
        return;
    }
    let design = s.full().id.clone();
    s.ext.interchange.later.remove(&design);
    offer(s, title, count);
}

fn offer(s: &mut Ink, title: String, count: usize) {
    s.say(
        title,
        tn(
            count,
            "{0} thing changed on both sides. Ink kept its own version.",
            "{0} things changed on both sides. Ink kept its own version.",
        ),
    );
    s.offer(Offer::FigmaReview);
}

/// Brings open questions back after another message took their place, or after the design was in
/// the back when they came up. True when it did.
pub fn ask_again(s: &mut Ink) -> bool {
    let count = count(s);
    let is_later = s.ext.interchange.later.contains(&s.full().id);
    if count == 0 || is_later || s.at_home || s.notice.is_some() || s.confirm.is_some() {
        return false;
    }
    offer(s, t("Review changes from Figma").into(), count);
    true
}

/// Leaves the questions alone until the next sync asks something.
pub fn put_off(s: &mut Ink) {
    let design = s.full().id.clone();
    s.ext.interchange.later.insert(design);
}

pub fn show(s: &mut Ink) {
    let items: Vec<_> = open_questions(s)
        .iter()
        .map(|clash| {
            let mut clash = clash.clone();
            // An update can rename a layer, and the layers panel shows its new name.
            if let Some(node) = s.full().nodes.get(&clash.id) {
                clash.name.clone_from(&node.name);
            }
            Item {
                clash,
                is_other: false,
            }
        })
        .collect();
    if !items.is_empty() && !s.at_home && s.confirm.is_none() {
        let design = s.full().id.clone();
        s.confirm = Some(Confirm::Figma(Review { design, items }));
    }
}

fn later(s: &mut Ink) {
    s.confirm = None;
    put_off(s);
}

fn finish(s: &mut Ink) {
    let Some(Confirm::Figma(review)) = s.confirm.take() else {
        return;
    };
    if review.design != s.full().id {
        return;
    }
    let here = s.full().clone();
    let taken = review.items.iter().filter(|item| item.is_other);
    // Someone may have deleted a layer since the sync, which answers what was asked about it.
    let is_there =
        |id: &str| here.nodes.contains_key(id) || here.pages.iter().any(|page| page.id == id);
    let taken: Vec<&Clash> = taken
        .map(|item| &item.clash)
        .filter(|clash| is_there(&clash.id))
        .collect();
    let deletes =
        |clash: &&&Clash| matches!(clash.about, About::DeletedInFigma | About::DeletedInInk);
    // What goes comes last, because other answers can be about layers inside.
    let ordered = taken
        .iter()
        .filter(|clash| !deletes(clash))
        .chain(taken.iter().filter(|clash| deletes(clash)));
    let mut commands: Vec<Command> = ordered.flat_map(|clash| clash.other.clone()).collect();
    if !commands.is_empty() {
        commands.insert(0, Command::DocumentScope);
        if !s.commit(here.revision, "Choose versions from Figma", commands) {
            // The message about it says why, and the questions stay open.
            return;
        }
    }
    s.ext.interchange.questions.remove(&review.design);
    design::answered(s, review.items.into_iter().map(|item| item.clash).collect());
    s.say(t("Changes from Figma are settled"), "");
}

pub fn build(s: &Ink, review: &Review, layer: &mut Vec<El>) {
    let k = &*kit();
    let footer = row()
        .w_full()
        .gap(space::ROW)
        .items_center()
        .child(
            text(t("You can undo this in one step."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.),
        )
        .child(
            Button::new(t("Later"))
                .variant(ButtonVariant::Ghost)
                .on_press(later)
                .build(k)
                .key("figma-review/later"),
        )
        .child(
            Button::new(t("Done"))
                .variant(ButtonVariant::Contrast)
                .on_press(finish)
                .build(k)
                .key("figma-review/done"),
        );
    let lines = review.items.iter().enumerate();
    let body = col()
        .w_full()
        .gap(space::EDGE)
        .children(lines.map(|(index, item)| line(index, item)));
    Dialog::new("figma-review", t("Review changes from Figma"))
        .description(t(
            "You both changed these since the last update. Choose what stays in Ink.",
        ))
        .open(true)
        .width((s.view.size[0] - 48.).clamp(320., WIDTH))
        .fit()
        .close_button(false)
        .header_action(
            mini("close".into(), &icons::CLOSE, "Close", |s, _| later(s))
                .mt(-3.)
                .mr(-1.),
        )
        .body_padded(true)
        .body_scrollable(true)
        .child(body)
        .footer(footer)
        .on_close(later)
        .build(k, layer);
}

fn line(index: usize, item: &Item) -> El {
    let k = &*kit();
    let Clash { name, about, .. } = &item.clash;
    let (what, deletes) = match about {
        About::Property { part, .. } => (label(part), false),
        About::Parent => (t("Moved to another frame on both sides").to_owned(), false),
        About::Order => (t("Order of its layers").to_owned(), false),
        About::Kind => (t("Another kind of layer in Figma").to_owned(), false),
        About::DeletedInFigma => (t("Deleted in Figma, edited in Ink").to_owned(), true),
        About::DeletedInInk => (t("Deleted in Ink, edited in Figma").to_owned(), true),
    };
    let sides = if deletes {
        [t("Delete"), t("Keep")]
    } else {
        ["Figma", "Ink"]
    };
    let choice = SegmentedControl::new(&sides, Some(usize::from(!item.is_other)))
        .width(Some(CHOICE))
        .key(format!("figma-side/{index}"))
        .label(tf("Version to keep for {0}", &[name]))
        .on_pick(move |s: &mut Ink, side, _| {
            if let Some(Confirm::Figma(review)) = &mut s.confirm
                && let Some(item) = review.items.get_mut(index)
            {
                item.is_other = side == 0;
            }
        })
        .build(k);
    let head = row()
        .w_full()
        .gap(space::ROW)
        .items_center()
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .gap(space::LABEL)
                .items_center()
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .help_when_truncated(name.clone()),
                )
                .child(text(what).font(k.ty.ui).color(k.c.text_muted).shrink_by(0.)),
        )
        .child(choice.shrink_by(0.));
    let out = col().w_full().gap(space::ROW).child(head);
    let About::Property {
        part,
        before,
        ink,
        figma,
    } = about
    else {
        return out;
    };
    let versions = [(t("Last update"), before), ("Figma", figma), ("Ink", ink)];
    out.child(
        row()
            .w_full()
            .gap(space::FIELD)
            .items_start()
            .children(versions.map(|(side, values)| version(side, &shown(part, values)))),
    )
}

fn version(side: &str, value: &str) -> El {
    let k = &*kit();
    col()
        .min_w(0.)
        .grow(1.)
        .flex_basis(0.)
        .gap(space::TIGHT)
        .child(text(side).font(k.ty.small).color(k.c.text_muted))
        .child(
            row()
                .w_full()
                .gap(space::LABEL)
                .items_center()
                .children(swatch(value))
                .child(
                    text(value)
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .wrap_anywhere()
                        .max_lines(3)
                        .help_when_truncated(value.to_owned()),
                ),
        )
}

/// What a person calls a property.
fn label(part: &str) -> String {
    let known = match part {
        "name" => "Name",
        "position" => "Position",
        "size" => "Size",
        "text" => "Text",
        "fill" => "Fill",
        "stroke" => "Stroke",
        "shadow" => "Shadow",
        "corners" => "Corner radius",
        "path" => "Shape",
        "layout" => "Layout",
        "opacity" => "Opacity",
        "visible" => "Visibility",
        "font_size" => "Font size",
        "font_family" => "Font",
        "font_weight" => "Font weight",
        "typography.line_height" => "Line height",
        "typography.letter_spacing" => "Letter spacing",
        "appearance.effects" => "Effects",
        "appearance.blend" => "Blend mode",
        other => {
            let words = other.rsplit('.').next().unwrap_or(other).replace('_', " ");
            let mut letters = words.chars();
            let first = letters.next().map(|letter| letter.to_uppercase());
            return first.into_iter().flatten().chain(letters).collect();
        }
    };
    t(known).to_owned()
}

/// One side of a property in a few words.
fn shown(part: &str, values: &Patch) -> String {
    let number = |path: &str| {
        let value = values.get(path).and_then(Value::as_f64).unwrap_or_default();
        ((value * 100.).round() / 100.).to_string()
    };
    match part {
        "position" => {
            let place = tf("X {0}, Y {1}", &[&number("x"), &number("y")]);
            match number("rotation").as_str() {
                "0" | "-0" => place,
                turn => format!("{place}, {turn}°"),
            }
        }
        "size" => format!("{} × {}", number("width"), number("height")),
        "corners" => match values.get("shape.corners") {
            Some(Value::Array(corners)) => {
                let corners: Vec<_> = corners.iter().map(Value::to_string).collect();
                corners.join(", ")
            }
            _ => number("radius"),
        },
        "text" => plain(values.get("text")),
        "fill" => paint(values.get("fill"), values.get("appearance.fills")),
        "stroke" => match values.get("stroke") {
            Some(Value::Object(stroke)) => plain(stroke.get("color")),
            _ => t("None").to_owned(),
        },
        "opacity" => {
            let share = values.get(part).and_then(Value::as_f64).unwrap_or(1.);
            format!("{}%", (share * 100.).round())
        }
        _ => plain(values.get(part)),
    }
}

fn paint(fill: Option<&Value>, more: Option<&Value>) -> String {
    let above = more.and_then(Value::as_array).map_or(0, Vec::len);
    let Some(fill) = fill.filter(|fill| !fill.is_null()) else {
        return match above {
            0 => t("None").to_owned(),
            count => tn(count, "{0} fill", "{0} fills"),
        };
    };
    if above > 0 {
        return tn(above + 1, "{0} fill", "{0} fills");
    }
    match fill["type"].as_str() {
        Some("solid") => plain(fill.get("color")),
        Some("image") => t("Image").to_owned(),
        _ => t("Gradient").to_owned(),
    }
}

/// A value that people can read, or that there is one.
fn plain(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(words)) if words.is_empty() => t("Empty").to_owned(),
        Some(Value::String(words)) => words.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(true)) => t("On").to_owned(),
        Some(Value::Bool(false)) => t("Off").to_owned(),
        None | Some(Value::Null) => t("None").to_owned(),
        Some(Value::Array(all)) if all.is_empty() => t("None").to_owned(),
        Some(Value::Array(_) | Value::Object(_)) => t("Other settings").to_owned(),
    }
}
