use super::{Review, close, commit, edit, refresh, toggle, values};
use crate::widgets::Button;
use crate::{
    icons::{self, icon},
    settings::{t, tn},
    state::Ink,
    theme::{
        ink, kit,
        space::{EDGE, ROW},
    },
    widgets::{keyboard_button, mini, right_panel, surface},
};
use ink_engine::{LayerChange, LayerKind};
use ink_review::lint::{Report, Status};
use rune::{El, Image, ScrollSpec, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox};

fn caption(label: impl Into<String>) -> El {
    let k = &*kit();
    text(label.into()).font(k.ty.ui).color(k.c.text_muted)
}

fn single(label: &str) -> El {
    text(label)
        .font(kit().ty.ui_medium)
        .min_w(0.)
        .shrink()
        .truncate()
        .help_when_truncated(label)
}

fn photo(image: &Image) -> El {
    el().pixels_fit(image.pixels(), SurfaceFit::Fit)
        .fill(kit().c.layer_01)
}

const HEADER: f32 = 132.;
const FOOTER: f32 = 104.;

pub(in crate::requests) fn panel(s: &Ink, review: &Review) -> El {
    let k = &*kit();
    let height = s.view.size[1];
    let mut list = col()
        .w_full()
        .px(ROW)
        .pb(EDGE)
        .gap(4.)
        .key(format!("changes/list/{}", review.checks))
        .h((height - HEADER - FOOTER).max(60.))
        .scroll(ScrollSpec::default());
    if review.checks
        && let Some(ready) = &review.ready
    {
        list = list.child(findings(review, ready));
    } else {
        for layer in review.set.layers() {
            if !review.choices.replaced.contains(&layer.id) {
                list = list.child(layer_row(s, review, layer));
            }
        }
        if let Some(ready) = &review.ready {
            list = list.child(
                row()
                    .w_full()
                    .gap(12.)
                    .px(12.)
                    .py(12.)
                    .fill(k.c.layer_01)
                    .child(photo(&ready.pictures.after).size(76., 114.))
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .gap(6.)
                            .child(single(t("After undo")))
                            .child(
                                caption(tn(
                                    review.choices.selected.len(),
                                    "{0} layer will change.",
                                    "{0} layers will change.",
                                ))
                                .wrap_anywhere(),
                            ),
                    ),
            );
        }
        if let Some(error) = &review.error {
            list = list.child(
                col()
                    .w_full()
                    .px(ROW)
                    .gap(8.)
                    .child(single(t("Nothing applied")))
                    .child(caption(error).wrap_anywhere())
                    .child(
                        Button::new(t("Check again"))
                            .on_press(refresh)
                            .build(k)
                            .key("changes/refresh"),
                    ),
            );
        }
    }
    let body = col()
        .key("changes")
        .w_full()
        .h(height)
        .child(header(review).h(HEADER))
        .child(k.scroll_bar(list))
        .child(footer(s, review));
    right_panel(s, surface(col().key("requests").child(body)))
}

fn header(review: &Review) -> El {
    let k = &*kit();
    let status = t("Select changes to undo");
    col()
        .w_full()
        .px(EDGE)
        .gap(6.)
        .child(
            row()
                .w_full()
                .h(42.)
                .items_center()
                .gap(12.)
                .child(text(t("Changes")).font(ink().title))
                .child(mini(
                    "changes/close".into(),
                    &icons::CLOSE,
                    "Close changes",
                    close,
                )),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .h(28.)
                .gap(6.)
                .child(review.mark())
                .child(single(&review.author).font(k.ty.ui_medium))
                .child(el().grow(1.))
                .children(
                    review
                        .time
                        .as_ref()
                        .map(|time| caption(time).font(k.ty.mono)),
                ),
        )
        .child(single(&review.title))
        .child(caption(status).truncate().help_when_truncated(status))
}

fn disclosure(id: String, label: &str, count: String, open: bool) -> El {
    let k = &*kit();
    keyboard_button(
        k.interactive(
            row()
                .w_full()
                .h(32.)
                .px(ROW)
                .gap(6.)
                .items_center()
                .key(&id)
                .role("button")
                .label(label)
                .expanded(open)
                .hover(k.c.hover)
                .child(icon(
                    if open {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    12.,
                ))
                .child(single(label))
                .child(el().grow(1.))
                .child(caption(count)),
        ),
    )
    .on_press(move |s: &mut Ink| {
        if let Some(review) = edit(s)
            && !review.expanded.remove(&id)
        {
            review.expanded.insert(id.clone());
        }
    })
}

fn layer_row(s: &Ink, review: &Review, layer: &LayerChange) -> El {
    let k = &*kit();
    let id = layer.id.clone();
    let blocked = review.choices.blocked.contains(&id);
    let open = review.inspecting.as_ref() == Some(&id);
    let old = review.choices.replacements.get(&id);
    let mut line = row()
        .w_full()
        .h(32.)
        .items_center()
        .gap(ROW)
        .px(ROW)
        .hover(k.c.hover);
    if blocked {
        line = line.child(icon(&icons::ALERT, 16.));
    } else {
        let target = id.clone();
        line = line.child(
            Checkbox::new(review.choices.checked(&id))
                .label(format!("Undo changes to {}", layer.name))
                .hide_label()
                .on_toggle(move |s: &mut Ink| toggle(s, &target))
                .build(k)
                .size(16., 32.)
                .key(format!("changes/layer/{id}")),
        );
    }
    let summary = if old.is_some() {
        "Replaced".into()
    } else {
        values::summary(layer)
    };
    let short = if s.place().right_width < 264. {
        summary.trim_end_matches(" changed")
    } else {
        &summary
    };
    let button = row()
        .key(format!("changes/inspect/{id}"))
        .role("button")
        .label(format!("{}, {summary}", layer.name))
        .expanded(open)
        .h(32.)
        .min_w(0.)
        .grow(1.)
        .items_center()
        .gap(6.)
        .child(single(&layer.name).w(0.).grow(2.1))
        .child(
            caption(short)
                .w(0.)
                .grow(3.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(summary),
        )
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                12.,
            )
            .color(k.c.text_muted),
        );
    let line = line.child(
        keyboard_button(k.interactive(button))
            .on_press(move |s: &mut Ink, tx: &mut Tx| super::inspect(s, &id, tx)),
    );

    let item = col()
        .key(format!("changes/row/{}", layer.id))
        .w_full()
        .shrink_by(0.)
        .child(line);
    let mut details = col().w_full().pl(ROW + 24.).pr(ROW).gap(2.);
    if blocked {
        details = details.child(caption(t("Undo would replace a later edit.")).wrap_anywhere());
    }
    if !open {
        return if blocked { item.child(details) } else { item };
    }
    details = details.pt(4.).pb(10.);
    for conflict in &layer.conflicts {
        let field = values::field(&conflict.field);
        let current = values::value(&conflict.field, Some(&conflict.current));
        details = details.child(caption(format!("{field} is now {current}.")).wrap_anywhere());
    }
    if !layer.dependencies.is_empty() {
        let names = review
            .set
            .layers()
            .filter(|r| layer.dependencies.contains(&r.id))
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        details = details.child(caption(format!("Included with {names}")).wrap_anywhere());
    }
    if layer.kind != LayerKind::Changed
        && !blocked
        && let Some(pair) = review.thumbnails.get(&layer.id)
    {
        let photo = |image: &Option<Image>| {
            image
                .as_ref()
                .map_or_else(el, photo)
                .grow(1.)
                .min_w(0.)
                .h(66.)
        };
        let before = old.and_then(|id| review.thumbnails.get(id)).unwrap_or(pair);
        details = details.child(
            row()
                .w_full()
                .items_center()
                .gap(4.)
                .mt(4.)
                .mb(8.)
                .child(photo(&before[0]))
                .child(icon(&icons::CHEVRON_RIGHT, 12.))
                .child(photo(&pair[1])),
        );
    }
    if let Some(previous) = old.and_then(|id| review.set.layers().find(|r| &r.id == id)) {
        for prop in &layer.properties {
            let before = previous
                .properties
                .iter()
                .find(|p| p.field == prop.field)
                .and_then(|p| p.before.as_ref());
            if before != prop.after.as_ref() {
                let mut change = prop.clone();
                change.before = before.cloned();
                details = details.children(values::details(&change).into_iter().map(detail));
            }
        }
    } else if layer.kind != LayerKind::Changed {
        let dimensions = |name| {
            layer
                .properties
                .iter()
                .find(|p| p.field == name)
                .map(|p| values::value(name, p.after.as_ref().or(p.before.as_ref())))
        };
        if let (Some(w), Some(h)) = (dimensions("width"), dimensions("height")) {
            details = details.child(caption(format!("{w} × {h}")));
        }
    } else {
        let lines = layer.properties.iter().flat_map(values::details);
        details = details.children(lines.map(detail));
    }
    item.child(details)
}

fn detail(line: String) -> El {
    caption(&line)
        .wrap_anywhere()
        .max_lines(3)
        .help_when_truncated(line)
}

fn issues(report: &Report) -> (usize, usize) {
    let mut warnings = 0;
    let mut suggestions = 0;
    for finding in &report.findings {
        if matches!(finding.status, Status::New | Status::Worsened) {
            match finding.rule.as_str() {
                "token_exact" | "token_near" | "spacing_off_scale" => suggestions += 1,
                _ => warnings += 1,
            }
        }
    }
    (warnings, suggestions)
}

fn findings(review: &Review, ready: &super::Ready) -> El {
    let report = &ready.report;
    let preview = &ready.preview;
    let mut list = col()
        .w_full()
        .px(ROW)
        .gap(12.)
        .child(text(t("Design checks")).font(ink().title));
    for (status, title) in [
        (Status::New, "New"),
        (Status::Worsened, "Worsened"),
        (Status::Existing, "Existing"),
        (Status::Resolved, "Resolved"),
    ] {
        let group = report.findings.iter().filter(|f| f.status == status);
        let n = group.clone().count();
        if n == 0 {
            continue;
        }
        list = list.child(single(&format!("{} ({n})", t(title))));
        let mut rules = std::collections::BTreeMap::<_, Vec<_>>::new();
        for finding in group {
            rules
                .entry(finding.rule.as_str())
                .or_default()
                .push(finding);
        }
        for (rule, findings) in rules {
            let category = match rule {
                "token_exact" => "Matches a variable",
                "token_near" => "Close to a variable",
                "spacing_off_scale" => "Spacing off scale",
                "contrast.low" => "Low contrast",
                "target.small" => "Small targets",
                "layout.hidden" => "Hidden layers",
                "layout.clipped" => "Clipped layers",
                "layout.overflow" => "Layout overflow",
                "layout.text_overflow" => "Text overflow",
                "reference.invalid" => "Missing references",
                "component.repeated" => "Component suggestions",
                "prototype.no_exit" => "Overlays without exits",
                "prototype.test_failed" => "Failed prototype tests",
                "prototype.unreachable" => "Unreachable screens",
                _ => "Other checks",
            };
            if findings.len() > 1 {
                let key = format!("changes/check/{title}/{rule}");
                let open = review.expanded.contains(&key);
                list = list.child(disclosure(
                    key,
                    t(category),
                    findings.len().to_string(),
                    open,
                ));
                if !open {
                    continue;
                }
            }
            for finding in findings {
                let node = preview
                    .after()
                    .nodes
                    .get(&finding.id)
                    .or_else(|| preview.before().nodes.get(&finding.id));
                let message = match node {
                    Some(layer) if !finding.message.contains(&layer.name) => {
                        format!("{} · {}", layer.name, finding.message)
                    }
                    _ => finding.message.clone(),
                };
                list = list.child(
                    caption(message)
                        .wrap_anywhere()
                        .help(format!("{}, {}", finding.id, finding.property)),
                );
                if finding.component.is_some() {
                    list = list.child(
                        caption(t("Run Design checks on the page to create a component."))
                            .wrap_anywhere(),
                    );
                }
            }
        }
    }
    let skipped: std::collections::BTreeSet<_> = report
        .coverage
        .iter()
        .filter_map(|c| c.skipped.as_deref())
        .collect();
    if report.findings.is_empty() {
        list = list.child(caption(t("No findings")));
    }
    if !skipped.is_empty() {
        list = list
            .child(single(t("Skipped")))
            .children(skipped.into_iter().map(|v| caption(v).wrap_anywhere()));
    }
    list
}

fn footer(s: &Ink, review: &Review) -> El {
    let k = &*kit();
    let n = review.choices.count();
    let current = review.current(s);
    let enabled = current && n > 0 && review.ready.is_some();
    let primary = if n == 0 {
        t("Undo changes").into()
    } else {
        tn(n, "Undo {0} change", "Undo {0} changes")
    };
    let secondary = if n == 0 { "Close" } else { "Cancel" };
    let checks_summary = review.ready.as_ref().map(|r| issues(&r.report));
    let narrow = s.place().right_width < 248.;
    let (label, glyph) = if review.error.is_some() || !current {
        (t("Preview out of date").to_owned(), &icons::ALERT)
    } else if n == 0 {
        (t("No changes selected").into(), &icons::MINUS)
    } else if let Some((warnings, suggestions)) = checks_summary {
        let warnings_label = tn(warnings, "{0} warning", "{0} warnings");
        let suggestions_label = tn(suggestions, "{0} suggestion", "{0} suggestions");
        match (warnings, suggestions) {
            (0, 0) => (t("No new issues").into(), &icons::CHECK),
            (0, _) => (suggestions_label, &icons::INFO),
            (_, 0) => (warnings_label, &icons::ALERT),
            _ if narrow => (
                format!("{warnings_label}\n{suggestions_label}"),
                &icons::ALERT,
            ),
            _ => (
                format!("{warnings_label}, {suggestions_label}"),
                &icons::ALERT,
            ),
        }
    } else {
        (
            tn(n, "Checking {0} layer…", "Checking {0} layers…"),
            &icons::REFRESH_PAGE,
        )
    };
    let mut checks = row()
        .key("chat/review/checks")
        .w_full()
        .h(28.)
        .gap(6.)
        .items_center()
        .child(icon(glyph, 16.))
        .child(
            text(&label)
                .font(k.ty.ui_medium.lh(14.))
                .min_w(0.)
                .grow(1.)
                .wrap(),
        );
    if enabled {
        checks = keyboard_button(
            k.interactive(checks.role("button").label(&label).expanded(review.checks)),
        )
        .child(icon(
            if review.checks {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            12.,
        ))
        .on_press(|s: &mut Ink| {
            if let Some(review) = edit(s) {
                review.checks = !review.checks;
            }
        });
    }
    let hint = if review.error.is_some() {
        "Check the latest changes."
    } else if n == 0 {
        "Click a layer name for details."
    } else if !enabled {
        "Updating the preview."
    } else {
        "Undo affects checked layers only."
    };
    let cancel = Button::new(t(secondary))
        .variant(ButtonVariant::Ghost)
        .on_press(close)
        .build(k)
        .key("changes/cancel")
        .h(32.);
    let apply = Button::new(primary)
        .variant(ButtonVariant::Contrast)
        .disabled(!enabled)
        .on_press(commit)
        .build(k)
        .key("changes/apply")
        .min_w(0.)
        .grow(1.)
        .h(32.);
    col()
        .w_full()
        .h(FOOTER)
        .px(EDGE)
        .pt(6.)
        .gap(6.)
        .fill(k.c.layer_01)
        .child(checks)
        .child(caption(t(hint)).truncate().help_when_truncated(t(hint)))
        .child(
            row()
                .w_full()
                .gap(6.)
                .items_center()
                .child(apply)
                .child(cancel),
        )
}
