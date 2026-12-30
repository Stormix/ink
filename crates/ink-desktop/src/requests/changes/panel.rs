use super::{Review, Token, additions::additions, close, commit, edit, refresh, toggle, values};
use crate::{
    chat::previews,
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
use rune_kit::{Button, ButtonVariant, Checkbox};

pub(super) fn caption(label: impl Into<String>) -> El {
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

pub(in crate::requests) fn panel(s: &Ink, review: &Review) -> El {
    let k = &*kit();
    let height = s.view.size[1];
    let compact = height < 720.
        || review.set.layers().len() > 5
        || review.checks
        || review.choices.selected.is_empty() && review.proposal.is_some();
    let mut list = col()
        .w_full()
        .px(ROW)
        .pb(EDGE)
        .gap(if compact { 4. } else { 22. })
        .key(format!("changes/list/{}/{}", review.key(), review.checks))
        .h((height - 142. - 104.).max(60.))
        .scroll(ScrollSpec::default());
    if review.checks
        && let Some(ready) = &review.ready
    {
        list = list.child(findings(&ready.report));
    } else {
        for layer in review.set.layers() {
            list = list.child(layer_row(review, layer, compact));
        }
        if let Some(ready) = &review.ready {
            if let Token::Draft(draft) = &ready.token {
                if !draft.adds.is_empty() {
                    list = list.child(additions(&draft.adds).px(ROW));
                }
                if !ready.frames.is_empty() {
                    list = list.child(
                        col()
                            .w_full()
                            .px(ROW)
                            .gap(6.)
                            .child(single(t("Over time")))
                            .children(
                                ready
                                    .frames
                                    .iter()
                                    .map(|image| photo(image).w_full().h(80.)),
                            ),
                    );
                }
            } else {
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
        }
        if review.proposal.is_none()
            && review.choices.selected.is_empty()
            && let Some(image) = &review.applied_image
        {
            list = list.child(
                row()
                    .w_full()
                    .gap(12.)
                    .px(12.)
                    .py(12.)
                    .fill(k.c.layer_01)
                    .child(photo(image).size(76., 114.))
                    .child(single(t("On the canvas"))),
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
        .child(header(s, review))
        .child(k.scroll_bar(list))
        .child(footer(s, review));
    right_panel(s, surface(col().key("requests").child(body)))
}

fn header(s: &Ink, review: &Review) -> El {
    let k = &*kit();
    let mut by = row()
        .w_full()
        .items_center()
        .h(28.)
        .gap(6.)
        .child(review.mark())
        .child(single(&review.author))
        .child(el().grow(1.));
    if let Some((index, count)) = previews::position(s, review.key()).filter(|(_, n)| *n > 1) {
        by = by
            .child(mini(
                "changes/previous".into(),
                &icons::CHEVRON_LEFT,
                "Previous proposal",
                |s, tx| previews::step(s, tx, false),
            ))
            .child(caption(format!("{} of {count}", index + 1)).font(k.ty.mono))
            .child(mini(
                "changes/next".into(),
                &icons::CHEVRON_RIGHT,
                "Next proposal",
                |s, tx| previews::step(s, tx, true),
            ));
    } else if let Some(time) = &review.time {
        by = by.child(caption(time).font(k.ty.mono));
    }
    let total = review.set.layers().len();
    let n = review.choices.selected.len();
    let blocked = review.choices.blocked.len();
    let status = if review.proposal.is_none() {
        format!("Already applied by {}", review.author)
    } else if blocked > 0 {
        format!(
            "{} available, {}",
            total - blocked,
            tn(blocked, "{0} conflict", "{0} conflicts")
        )
    } else if n == 0 {
        t("No layers selected").into()
    } else if review.new_frames() {
        tn(
            frame_count(review),
            "{0} new frame selected",
            "{0} new frames selected",
        )
    } else if n != total {
        format!("{n} of {total} layers selected")
    } else {
        tn(total, "{0} proposed change", "{0} proposed changes")
    };
    col()
        .w_full()
        .h(142.)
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
                    format!("chat/review-back/{}", review.key()),
                    &icons::CLOSE,
                    "Close changes",
                    close,
                )),
        )
        .child(by)
        .child(single(&review.title))
        .child(caption(&status).truncate().help_when_truncated(status))
}

fn layer_row(review: &Review, layer: &LayerChange, compact: bool) -> El {
    let k = &*kit();
    let id = layer.id.clone();
    let blocked = review.choices.blocked.contains(&id);
    let checked = review.choices.checked(&id);
    let live = review.proposal.is_none();
    let mut line = row()
        .w_full()
        .h(28.)
        .items_center()
        .gap(6.)
        .px(ROW)
        .hover(k.c.hover);
    if blocked {
        line = line
            .child(icon(&icons::ALERT, 16.))
            .child(single(&layer.name));
    } else {
        line = line.child(
            Checkbox::new(checked)
                .label(&layer.name)
                .on_toggle(move |s: &mut Ink| toggle(s, &id))
                .build(k)
                .min_w(0.)
                .shrink()
                .key(format!("changes/layer/{}", layer.id)),
        );
    }
    let status = if blocked {
        "Changed"
    } else if live {
        if checked { "Keep" } else { "Undo" }
    } else if !checked {
        "Yours"
    } else if !layer.dependencies.is_empty() {
        "Required"
    } else {
        ""
    };
    line = line.child(el().grow(1.)).child(if status.is_empty() {
        review.mark()
    } else {
        caption(t(status))
    });
    let mut item = col()
        .key(format!("changes/row/{}", layer.id))
        .w_full()
        .shrink_by(0.)
        .child(line);
    let mut details = col().w_full().pl(ROW + 24.).pr(ROW).gap(2.);
    if blocked {
        for conflict in &layer.conflicts {
            let field = values::field(&conflict.field);
            let current = values::value(&conflict.field, Some(&conflict.current));
            details = details.child(caption(format!("{field} is now {current}.")).wrap_anywhere());
        }
        details = details.child(
            caption(if live {
                "Undo would replace a later edit."
            } else {
                "A later edit blocks this change."
            })
            .wrap_anywhere(),
        );
    }
    if !layer.dependencies.is_empty() {
        let names = review
            .set
            .layers()
            .filter(|r| layer.dependencies.contains(&r.id))
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        details = details.child(caption(format!("Requires {names}")).wrap_anywhere());
    }
    if !compact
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
        details = details.child(
            row()
                .w_full()
                .items_center()
                .gap(4.)
                .mt(4.)
                .mb(8.)
                .child(photo(&pair[0]))
                .child(icon(&icons::CHEVRON_RIGHT, 12.))
                .child(photo(&pair[1])),
        );
    }
    if compact || layer.kind != LayerKind::Changed {
        let summary = values::summary(layer);
        let all = layer
            .properties
            .iter()
            .map(|prop| {
                let [field, before, after] = values::pair(prop);
                format!("{field} from {before} to {after}")
            })
            .collect::<Vec<_>>()
            .join("\n");
        details = details.child(caption(summary).wrap_anywhere().help(all));
    } else {
        for prop in &layer.properties {
            let [field, before, after] = values::pair(prop);
            details = details.child(
                row()
                    .w_full()
                    .h(18.)
                    .items_center()
                    .gap(6.)
                    .child(caption(&field).w(58.).truncate().help_when_truncated(field))
                    .child(
                        caption(&before)
                            .font(k.ty.mono)
                            .min_w(0.)
                            .grow(1.)
                            .truncate()
                            .help_when_truncated(before),
                    )
                    .child(
                        text(&after)
                            .font(k.ty.mono)
                            .min_w(0.)
                            .grow(1.)
                            .truncate()
                            .help_when_truncated(after),
                    ),
            );
        }
    }
    item = item.child(details);
    item
}

fn frame_count(review: &Review) -> usize {
    review.proposal.as_ref().map_or(0, |p| {
        p.targets
            .iter()
            .filter(|id| review.choices.selected.contains(*id))
            .count()
    })
}

fn issues(report: &Report) -> (usize, usize) {
    let count = |status| {
        report
            .findings
            .iter()
            .filter(|f| f.status == status)
            .count()
    };
    (count(Status::New), count(Status::Worsened))
}

fn findings(report: &Report) -> El {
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
        list = list
            .child(single(&format!("{} ({n})", t(title))))
            .children(group.map(|finding| {
                caption(&finding.message)
                    .wrap_anywhere()
                    .help(format!("{}, {}", finding.id, finding.property))
            }));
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
    let n = review.choices.selected.len();
    let total = review.set.layers().len();
    let live = review.proposal.is_none();
    let current = review.current(s);
    let enabled = current && n > 0 && review.ready.is_some();
    let primary = if live {
        if n == 0 {
            t("Undo changes").into()
        } else {
            tn(n, "Undo {0} change", "Undo {0} changes")
        }
    } else if review.new_frames() {
        tn(frame_count(review), "Add {0} frame", "Add {0} frames")
    } else if n == total && n > 1 {
        format!("Take all {n}")
    } else {
        format!("Take {n} of {total}")
    };
    let secondary = if !live {
        "Keep mine"
    } else if n == 0 {
        "Close"
    } else {
        "Cancel"
    };
    let (label, glyph) = if review.error.is_some() || !current {
        (t("Preview out of date").to_owned(), &icons::ALERT)
    } else if n == 0 {
        (t("No changes selected").into(), &icons::MINUS)
    } else if let Some(ready) = &review.ready {
        match issues(&ready.report) {
            (0, 0) => (t("No new issues").into(), &icons::CHECK),
            (new, 0) => (tn(new, "{0} new issue", "{0} new issues"), &icons::ALERT),
            (0, worse) => (
                tn(worse, "{0} issue worsened", "{0} issues worsened"),
                &icons::ALERT,
            ),
            (new, worse) => (
                format!(
                    "{}, {worse} worsened",
                    tn(new, "{0} new issue", "{0} new issues")
                ),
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
        .child(single(&label))
        .child(el().grow(1.));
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
    } else if n == 0 && live {
        "Uncheck layers to preview an undo."
    } else if n == 0 {
        "Keep mine declines this proposal."
    } else if !enabled {
        "Updating the preview."
    } else if live {
        "Only unchecked layers will change."
    } else {
        "Only checked layers will change."
    };
    let id = review.key().to_owned();
    col()
        .w_full()
        .h(104.)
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
                .child(
                    Button::new(primary)
                        .variant(ButtonVariant::Contrast)
                        .disabled(!enabled)
                        .on_press(commit)
                        .build(k)
                        .key(format!("chat/apply/{id}"))
                        .min_w(0.)
                        .grow(1.)
                        .h(32.),
                )
                .child(
                    Button::new(t(secondary))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            if !live {
                                previews::decline(s, &id);
                            }
                            close(s, tx);
                        })
                        .build(k)
                        .key(format!("chat/decline/{}", review.key()))
                        .h(32.),
                ),
        )
}
