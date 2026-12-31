use super::*;
use crate::widgets::Button;
use crate::{
    settings::{t, tn},
    theme::{kit, space},
};
use rune::{El, ScrollSpec, SurfaceFit, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize, Dialog, TextArea};
use serde_json::Value;

type Press = fn(&mut Ink, &mut Tx);

const SURFACE_HEIGHT: f32 = 134.;

fn button(key: &str, label: &str, primary: bool, disabled: bool, press: Press) -> El {
    Button::new(t(label).to_owned())
        .variant(if primary {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Neutral
        })
        .control_size(ControlSize::Large)
        .disabled(disabled)
        .on_press(press)
        .build(&kit())
        .key(format!("paste-html/{key}"))
}

fn destination(s: &Ink, review: Option<&Review>) -> String {
    if s.at_home {
        return t("New draft, Page 1, At origin").to_owned();
    }
    let page = s
        .full()
        .pages
        .iter()
        .find(|p| p.id == s.page_id)
        .map_or("", |p| p.name.as_str());
    let place = match review {
        Some(review) => format!("X {:.0}, Y {:.0}", review.area.x, review.area.y),
        None => t("First open space on the page").to_owned(),
    };
    format!("{}, {page}, {place}", s.file_name())
}

pub fn dialog(s: &Ink, layer: &mut Vec<El>) {
    let state = &s.ext.paste_html;
    let Some(target) = &state.destination else {
        return;
    };
    let k = &*kit();
    let width = (s.view.size[0] - 2. * space::EDGE).clamp(230., space::DIALOG_MEDIUM);
    let [w, h] = VIEWPORT;
    let mut body = col().w_full().gap(space::FIELD).child(
        col()
            .w_full()
            .gap(space::ROW)
            .child(
                text(destination(s, state.review.as_ref()))
                    .font(k.ty.ui_medium)
                    .wrap_anywhere(),
            )
            .child(
                text(format!("Viewport  {w} × {h} px"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
    );
    let mut footer = row().gap(space::ROW).items_center();
    let title = if let Some(review) = &state.review {
        let changed = !target.current(&Destination::capture(s));
        body = body.child(summary(review, width));
        if changed {
            body = body.child(text(t(CHANGED)).color(k.c.danger.fg).wrap());
        }
        let add = if s.at_home {
            "Create draft"
        } else {
            "Add layers"
        };
        footer = footer
            .child(button("back", "Back", false, false, back).w(72.))
            .child(button("confirm", add, true, changed, confirm).w(114.));
        "Review HTML"
    } else {
        let busy = state.job.is_some();
        let markup = TextArea::new(&state.input)
            .label(t("HTML"))
            .placeholder(t("Paste rendered HTML and inline CSS"))
            .return_inserts_newline(true)
            .width(None)
            .rows(7)
            .max_height(SURFACE_HEIGHT)
            .scroll_bar(true)
            .read_only(busy)
            .on_edit(|s: &mut Ink| &mut s.ext.paste_html.input)
            .on_change(|s: &mut Ink, _| {
                let state = &mut s.ext.paste_html;
                state.error = None;
                state.clipboard = state.clipboard.wrapping_add(1);
            })
            .on_submit(preview)
            .build(k)
            .key(INPUT);
        body = body
            .child(markup)
            .child(button("clipboard", "Paste from clipboard", false, busy, clipboard).w(150.));
        if state.needs_browser {
            body = body.child(browser::panel::download(s));
        }
        footer = footer
            .child(button("cancel", "Cancel", false, false, |s, _| close(s)).w(72.))
            .child(
                button(
                    "preview",
                    if busy { "Previewing…" } else { "Preview" },
                    true,
                    busy || state.needs_browser || state.input.text.trim().is_empty(),
                    preview,
                )
                .w(114.),
            );
        "Paste HTML"
    };
    if let Some(error) = &state.error {
        body = body.child(
            text(error.as_str())
                .key("paste-html/error")
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap_anywhere(),
        );
    }
    let body = body
        .key("paste-html/body")
        .px(space::EDGE)
        .pt(space::TIGHT)
        .pb(if state.review.is_some() {
            space::LABEL
        } else {
            space::FIELD
        })
        .max_h((s.view.size[1] - 160.).max(100.))
        .scroll(ScrollSpec::default());
    Dialog::new("paste-html", t(title))
        .open(true)
        .fit()
        .body_padded(false)
        .width(width)
        .child(k.scroll_bar(body))
        .footer(footer)
        .on_close(close)
        .build(k, layer);
}

fn summary(review: &Review, width: f32) -> El {
    let k = &*kit();
    let report = &review.edit.report;
    let Rect {
        width: w,
        height: h,
        ..
    } = review.area;
    let scale = ((width - 2. * space::EDGE) / w)
        .min(SURFACE_HEIGHT / h)
        .min(1.);
    let preview = el()
        .w_full()
        .h(SURFACE_HEIGHT)
        .fill(k.c.bg_base)
        .radius(k.radius.sm)
        .center()
        .child(
            el().key("paste-html/thumbnail")
                .size((w * scale).max(1.), (h * scale).max(1.))
                .pixels_fit(&review.image, SurfaceFit::Fit)
                .label(t("HTML preview")),
        );
    let layers = tn(
        report["layers"].as_u64().unwrap_or_default() as usize,
        "{0} layer",
        "{0} layers",
    );
    let mut details = col()
        .w_full()
        .gap(space::ROW)
        .child(text(format!("{layers}, {w:.0} × {h:.0} px")).font(k.ty.ui_medium));
    for note in notes(report) {
        details = details.child(
            text(note)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap_anywhere(),
        );
    }
    col()
        .w_full()
        .gap(space::FIELD)
        .child(preview)
        .child(details)
}

fn notes(report: &Value) -> Vec<String> {
    let mut notes = Vec::new();
    for (label, values) in [
        ("Blocked resource", &report["blocked_resources"]),
        ("Blocked resource", &report["blocked"]["addresses"]),
        ("Skipped", &report["skipped"]),
        ("Skipped style", &report["skipped_styles"]),
        ("No local utility", &report["unsupported"]),
        ("Font fallback", &report["missing_fonts"]),
        ("Rasterized", &report["pictures"]),
        ("Omitted", &report["left_out"]),
        ("Positioned layers", &report["layout"]["fixed"]),
        ("Note", &report["notes"]),
    ] {
        for detail in values.as_array().into_iter().flatten() {
            if let Some(value) = detail.as_str() {
                notes.push(format!("{label}, {value}"));
            } else if let (Some(name), Some(reason)) =
                (detail["name"].as_str(), detail["reason"].as_str())
            {
                notes.push(format!("{label}, {name} ({reason})"));
            }
        }
    }
    for variable in report["variables"].as_array().into_iter().flatten() {
        let action = match (variable["renamed"] == true, variable["new"] == true) {
            (true, true) => "Renamed variable",
            (_, false) => "Reuse variable",
            _ => "New variable",
        };
        if let (Some(css), Some(name)) = (variable["css"].as_str(), variable["name"].as_str()) {
            notes.push(format!("{action}, {css} → {name}"));
        }
    }
    notes
}
