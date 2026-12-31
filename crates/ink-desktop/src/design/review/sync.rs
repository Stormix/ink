use crate::widgets::Button;
use ink_model::ThemedValue;
use ink_owner::token_sync::Conflict;
use rune::{El, col, row, text};
use rune_kit::{ButtonVariant, Dialog, SegmentedControl};

use crate::{
    files::{TokenReview, TokenSource, resolve_tokens},
    icons,
    settings::{t, tf, tn},
    state::Ink,
    theme::kit,
    widgets::mini,
};

fn later(s: &mut Ink) {
    s.token_review = None;
}

pub(super) fn build(s: &Ink, review: &TokenReview, layer: &mut Vec<El>) {
    let k = &*kit();
    let remaining = review.remaining();
    let hint = if remaining == 0 {
        t("Ready to sync").to_owned()
    } else {
        tn(remaining, "{0} choice left", "{0} choices left")
    };
    let footer = row()
        .w_full()
        .pt(k.metrics.divider_thickness.unwrap_or(1.))
        .gap(8.)
        .items_center()
        .child(
            text(hint)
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
                .key("sync-review/later")
                .px(8.)
                .min_w(51.),
        )
        .child(
            Button::new(t("Sync"))
                .variant(ButtonVariant::Contrast)
                .skin_with(|skin| skin.sheen(None).shadows(Vec::new()))
                .disabled(s.saving || remaining > 0)
                .on_press(resolve_tokens)
                .build(k)
                .key("sync-review/sync")
                .min_w(63.),
        );
    let body = col()
        .w_full()
        .gap(16.)
        .children(review.conflicts.0.iter().map(|item| line(review, item)));
    Dialog::new("sync-review", tf("Review changes in {0}", &["Ink UI"]))
        .description(t(
            "Design saved. Choose which value to keep in both Ink and code.",
        ))
        .open(true)
        .width((s.view.size[0] - 48.).clamp(320., 560.))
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

fn line(review: &TokenReview, item: &Conflict) -> El {
    let k = &*kit();
    let id = item.id.clone();
    let selected = review
        .choices
        .get(&id)
        .map(|side| usize::from(*side == TokenSource::Ink));
    let labels = [t("Code"), t("Ink")];
    let choice = SegmentedControl::new(&labels, selected)
        .width(Some(160.))
        .key(format!("sync-side/{id}"))
        .label(tf("Version to keep for {0}", &[&id]))
        .on_pick(move |s: &mut Ink, index, _| {
            if let Some(review) = &mut s.token_review {
                let source = if index == 0 {
                    TokenSource::Code
                } else {
                    TokenSource::Ink
                };
                review.choices.insert(id.clone(), source);
            }
        })
        .build(k);
    let head = row()
        .w_full()
        .gap(8.)
        .items_center()
        .child(
            text(&item.id)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
        .child(choice.shrink_by(0.));
    col().w_full().gap(8.).child(head).child(
        row()
            .w_full()
            .gap(12.)
            .child(values(t("Last sync"), &item.base))
            .child(values(t("Code"), &item.code))
            .child(values(t("Ink"), &item.ink)),
    )
}

fn values(label: &str, values: &[ThemedValue]) -> El {
    let k = &*kit();
    let mut group = col()
        .min_w(0.)
        .grow(1.)
        .flex_basis(0.)
        .gap(4.)
        .child(super::note(label));
    if values.is_empty() {
        return group.child(super::note(t("None")));
    }
    for entry in values {
        for (axis, theme) in &entry.theme {
            group = group.child(super::note(format!("{axis}, {theme}")));
        }
        let value = entry.value.to_string();
        group = group.child(
            row()
                .w_full()
                .gap(6.)
                .items_center()
                .children(super::swatch(&value))
                .child(
                    text(value)
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .min_w(0.)
                        .wrap(),
                ),
        );
    }
    group
}
