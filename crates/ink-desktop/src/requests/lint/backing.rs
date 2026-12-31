use super::{detail, edit, label, recheck, run};
use crate::widgets::Button;
use crate::{
    link,
    settings::{t, tf, tn},
    state::Ink,
    theme::{kit, space},
};
use ink_model::{Document, Theme};
use ink_review::{
    capture::MAX_CAPTURES,
    repair::{self, Proposal, Request},
};
use ink_scene::film::{Cancel, checks::Level};
use rune::{El, Pixels, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, ControlSize};
use std::sync::Arc;

pub(super) struct Preview {
    target: String,
    worst_ms: f64,
    sizes: bool,
    aaa: bool,
    cancel: Arc<Cancel>,
    result: Option<Result<(Proposal, Pixels), String>>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) fn button(index: usize) -> El {
    Button::new(t("Preview backing"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            let Some(group) = run(s)
                .and_then(|r| r.results.as_ref())
                .and_then(|data| data.groups.get(index))
            else {
                return;
            };
            if let Some(ms) = group.worst_ms {
                start(s, group.ids[0].clone(), ms, false, false);
                tx.scroll_to_instant("request-list", 0., 0.);
            }
        })
        .build(&kit())
        .key(format!("lint/backing/{index}"))
        .w_full()
}

fn themes(doc: &Document) -> anyhow::Result<Vec<Theme>> {
    let mut themes = vec![Theme::new()];
    for (axis, values) in &doc.design.themes {
        anyhow::ensure!(
            !values.is_empty() && themes.len().saturating_mul(values.len()) <= MAX_CAPTURES,
            t("There are too many theme combinations to check. Adjust the background manually.")
        );
        let mut next = Vec::new();
        for theme in themes {
            for value in values {
                let mut selected = theme.clone();
                selected.insert(axis.clone(), value.clone());
                next.push(selected);
            }
        }
        themes = next;
    }
    Ok(themes)
}

fn start(s: &mut Ink, target: String, worst_ms: f64, sizes: bool, aaa: bool) {
    if !s.finish_drafts() || !run(s).is_some_and(|r| r.current(s)) {
        return;
    }
    let doc = s.full().clone();
    let selection = s.selection.clone();
    let Some(r) = edit(s) else { return };
    let cancel = Arc::new(Cancel::default());
    r.selection = selection;
    r.backing = Some(Preview {
        target: target.clone(),
        worst_ms,
        sizes,
        aaa,
        cancel: cancel.clone(),
        result: None,
    });
    let task = cancel.clone();
    s.link.run(
        move || {
            link::guard(|| {
                let themes = themes(&doc)?;
                let request = Request {
                    target: &target,
                    widths: if sizes { &[390., 768., 1440.] } else { &[] },
                    themes: &themes,
                    level: if aaa { Level::Aaa } else { Level::Aa },
                    worst_ms: Some(worst_ms),
                };
                let mut proposal =
                    repair::preview(&doc, &request, &task).map_err(anyhow::Error::msg)?;
                let picture = &mut proposal.picture;
                let pixels = Pixels::from_rgba(
                    picture.width,
                    picture.height,
                    std::mem::take(&mut picture.rgba),
                );
                Ok((proposal, pixels))
            })
        },
        move |s, result, _| {
            if run(s).is_some_and(|r| r.current(s))
                && let Some(view) = edit(s).and_then(|r| r.backing.as_mut())
                && Arc::ptr_eq(&cancel, &view.cancel)
            {
                view.result = Some(result.map_err(|error| error.to_string()));
            }
        },
    );
}

fn apply(s: &mut Ink) {
    if !s.finish_drafts() {
        return;
    }
    let Some(r) = run(s).filter(|r| r.current(s)) else {
        return;
    };
    let Some(view) = &r.backing else { return };
    let Some(Ok((proposal, _))) = &view.result else {
        return;
    };
    if proposal.target != view.target
        || s.shown().is_locked(&view.target)
        || s.full().page_of(&view.target) != Some(r.page.as_str())
    {
        return;
    }
    let Ok(command) = proposal.command(s.full()) else {
        return;
    };
    let verification = proposal.verification();
    let (page, roots) = (r.page_check, r.roots.clone());
    if s.commit_exact(s.full().revision, "Add contrast backing", vec![command]) {
        recheck(s, page, roots, Some(verification));
    }
}

pub(super) fn panel(s: &Ink, view: &Preview) -> El {
    let k = &*kit();
    let name = s
        .full()
        .nodes
        .get(&view.target)
        .map_or(&view.target, |node| &node.name);
    let mut body = col()
        .w_full()
        .pt(space::ROW)
        .gap(space::FIELD)
        .child(label(tf("Preview backing, {0}", &[name])));
    match &view.result {
        None => body = body.child(detail(t("Checking contrast across views…"))),
        Some(Err(message)) => body = body.child(detail(message)),
        Some(Ok((proposal, pixels))) => {
            let muted = |value: String| {
                text(value)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap_anywhere()
            };
            let ratio = |value: f32| format!("{:.2}", (value * 100.).floor() / 100.);
            let level = if view.aaa { "AAA" } else { "AA" };
            let paint = if proposal.black {
                t("Black")
            } else {
                t("White")
            };
            let views = tn(proposal.views, "{0} view checked", "{0} views checked");
            body = body
                .child(muted(tf(
                    "Worst view, {0}, {1} s",
                    &[&proposal.view, &format!("{:.2}", proposal.ms / 1000.)],
                )))
                .child(muted(tf(
                    "{0}:1 → {1}:1, {2} requires {3}:1",
                    &[
                        &ratio(proposal.before),
                        &ratio(proposal.after),
                        level,
                        &proposal.needed.to_string(),
                    ],
                )))
                .child(
                    el().key("lint-backing-picture")
                        .w_full()
                        .h(96.)
                        .pixels_fit(pixels, SurfaceFit::Fit)
                        .role("img")
                        .label(tf("Backing behind {0}", &[name])),
                )
                .child(muted(tf(
                    "{0} at {1}%, {2}",
                    &[paint, &proposal.percent.to_string(), &views],
                )));
        }
    }
    let (sizes, aaa) = (view.sizes, view.aaa);
    for (key, title, checked, next_sizes, next_aaa) in [
        (
            "lint-backing-sizes",
            "Include 390, 768 and 1440 px",
            sizes,
            !sizes,
            aaa,
        ),
        ("lint-backing-aaa", "Require WCAG AAA", aaa, sizes, !aaa),
    ] {
        let target = view.target.clone();
        let ms = view.worst_ms;
        body = body.child(
            Checkbox::new(checked)
                .label(t(title))
                .wrap_anywhere()
                .on_toggle(move |s: &mut Ink| start(s, target.clone(), ms, next_sizes, next_aaa))
                .build(k)
                .key(key),
        );
    }
    let cancel = Button::new(t("Cancel"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(|s: &mut Ink| {
            if let Some(r) = edit(s) {
                r.backing = None;
            }
        })
        .build(k)
        .key("lint-backing-cancel");
    let submit = Button::new(t("Add backing"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .disabled(!matches!(&view.result, Some(Ok(_))))
        .on_press(apply)
        .build(k)
        .key(ink_agent::operations::Operation::ApplyBacking.id())
        .grow(1.);
    body.child(
        row()
            .gap(space::ROW)
            .flex_wrap()
            .w_full()
            .child(cancel)
            .child(submit),
    )
}
