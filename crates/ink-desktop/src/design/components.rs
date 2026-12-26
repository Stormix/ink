//! The list of components to insert, from this design and its libraries.

use std::collections::HashMap;

use ink_model::ComponentHit;
use rune::{El, col, icon, row, text};

use super::{Found, REFRESH, RETURN, back_to_instance, can_go_back, note, scrolls, search_input};
use crate::{
    edit, icons,
    layers::Component,
    settings::{Action, layers_width, shortcut_label, t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{mini, search_shell},
};

const TOP: f32 = 50.;
/// Rows drawn at once. Searching reaches the rest.
const MOST: usize = 300;

pub fn panel(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.design;
    state.watched.set(true);
    let changed = state
        .libraries
        .values()
        .any(|found| matches!(found, Found::Known { pending: true, .. }));
    let extras = usize::from(can_go_back(s)) + usize::from(changed);
    let hint = if layers_width() < 206. + 26. * extras as f32 {
        "Find"
    } else {
        "Find a component"
    };
    let mut bar = row().h(TOP).px(17.).gap(4.).items_center().child(
        search_shell(
            search_input(&state.search, "design/search", t(hint), |s| {
                &mut s.ext.design.search
            })
            .label(t("Find a component")),
        )
        .grow(1.)
        .min_w(0.),
    );
    bar = bar.child(mini(
        "manage-variables".into(),
        &super::BOUND,
        "Variables and styles",
        super::manager::open,
    ));
    if can_go_back(s) {
        bar = bar.child(mini(
            "back-to-instance".into(),
            &RETURN,
            t("Back to instance"),
            back_to_instance,
        ));
    }
    if changed {
        bar = bar.child(mini(
            "load-libraries".into(),
            &REFRESH,
            t("A library changed. Refresh"),
            super::refresh_libraries,
        ));
    }

    let query = state.search.text.trim();
    let mut hits = s.full().search_components(query);
    hits.sort_by_key(|hit| hit.library.is_some());
    let mut list = col().w_full().pt(4.).pb(12.);
    if hits.is_empty() {
        let empty = note(if query.is_empty() {
            tf(
                "Select a layer and press {0} to make a component you can reuse.",
                &[&shortcut_label(Action::binding("make-component"))],
            )
        } else {
            tf("Nothing matches {0}.", &[query])
        });
        list = list.child(col().px(17.).py(4.).child(empty.font(k.ty.ui)));
    }
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for node in s.full().nodes.values() {
        let held = node.design.replacements.values();
        let inside = held
            .flat_map(|content| content.nodes.values())
            .filter_map(|inner| inner.master.as_deref());
        for master in node.master.as_deref().into_iter().chain(inside) {
            *uses.entry(master).or_default() += 1;
        }
    }
    let total = hits.len();
    let mut group: Option<Option<String>> = None;
    for hit in hits.into_iter().take(MOST) {
        if group.as_ref() != Some(&hit.library) {
            // The design's own components only need a heading next to a library's.
            if hit.library.is_some() || group.is_some() {
                let title = hit.library.as_deref().unwrap_or(t("This design"));
                list = list.child(
                    row()
                        .key(format!("group/{title}"))
                        .px(17.)
                        .pt(10.)
                        .pb(4.)
                        .child(
                            text(title.to_owned())
                                .font(k.ty.small_medium)
                                .color(k.c.text_muted)
                                .truncate(),
                        ),
                );
            }
            group = Some(hit.library.clone());
        }
        let count = uses.get(hit.id.as_str()).copied().unwrap_or(0);
        list = list.child(line(hit, count));
    }
    if total > MOST {
        list = list.child(col().px(17.).py(8.).child(note(tn(
            total - MOST,
            "{0} more. Type to narrow the list.",
            "{0} more. Type to narrow the list.",
        ))));
    }
    col()
        .w_full()
        .child(bar)
        .child(scrolls("components", s.panel_height() - TOP, list))
}

fn line(hit: ComponentHit, uses: usize) -> El {
    let k = &*kit();
    let (insert, show) = (hit.id.clone(), hit.id.clone());
    row()
        .key(format!("component/{}", hit.id))
        .h(34.)
        .mx(8.)
        .px(9.)
        .gap(8.)
        .items_center()
        .radius(k.radius.sm)
        .role("button")
        .label(tf("Insert {0}", &[&hit.name]))
        .help(t("Press to insert, or drag onto the canvas"))
        .hover(k.c.hover)
        .cursor(rune::Cursor::Grab)
        .drag_payload(Component(hit.id))
        .drag_preview_label(hit.name.as_str())
        .on_press(move |s: &mut Ink| {
            let at = s.view.to_world(s.view.size.map(|side| side / 2.));
            edit::instantiate(s, &insert, at);
        })
        .child(icon(&icons::COMPONENT, 14.).color(ink().component))
        .child(
            text(hit.name)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.),
        )
        .child(
            text(uses.to_string())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .help(t("Instances")),
        )
        .child(mini(
            format!("show/{show}"),
            &super::SOURCE,
            t("Go to component"),
            move |s, _| {
                let from = (s.tab_id, s.single().map(str::to_owned));
                if s.reveal_layer(&show)
                    && let (tab, Some(id)) = from
                {
                    super::remember(s, tab, id);
                }
            },
        ))
}
