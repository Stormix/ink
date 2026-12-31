//! A check belongs to this tab, page and revision. Locating a group is the only
//! operation that moves the designer's selection.

mod backing;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Weak},
};

use crate::widgets::Button;
use ink_model::Document;
use ink_review::lint::{self, Fix, Report, tokens};
use ink_scene::film::Cancel;
use rune::{El, Tx, col, row, text};
use rune_kit::{ButtonVariant, Checkbox, ControlSize};

use crate::{
    extensions::history,
    link,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit, space},
};

pub(super) struct Run {
    tab: u64,
    page: String,
    source: Weak<Document>,
    selection: Vec<String>,
    roots: Vec<String>,
    page_check: bool,
    cancel: Arc<Cancel>,
    results: Option<Results>,
    backing: Option<backing::Preview>,
    preview: bool,
    applying: bool,
    skipped: bool,
    error: Option<String>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Run {
    fn current(&self, s: &Ink) -> bool {
        self.tab == s.tab_id
            && self.page == s.page_id
            && self.source.ptr_eq(&Arc::downgrade(s.full()))
            && (self.page_check && !self.preview && self.backing.is_none()
                || self.selection == s.selection)
    }
}

struct Results {
    count: usize,
    groups: Vec<Group>,
    fixes: Vec<Fix>,
    selected: BTreeSet<usize>,
    skipped: Vec<String>,
}

struct Group {
    component: Option<lint::components::Suggestion>,
    worst_ms: Option<f64>,
    title: String,
    detail: String,
    ids: Vec<String>,
}

fn results(doc: &Document, report: Report, moments: &BTreeMap<String, f64>) -> Results {
    let count = report.findings.len();
    let mut groups = Vec::<Group>::new();
    let mut causes = BTreeMap::<(&str, &str), usize>::new();
    let mut fixes = vec![];
    for f in &report.findings {
        let token = f.rule.starts_with("token_") || f.rule == "spacing_off_scale";
        let key = (f.rule.as_str(), f.message.as_str());
        if let Some(fix) = &f.fix {
            fixes.push(fix.clone());
        }
        if token && let Some(&index) = causes.get(&key) {
            groups[index].ids.push(f.id.clone());
            continue;
        }
        let title: &str = match f.rule.as_str() {
            "layout.hidden" => t("Fully clipped"),
            "layout.clipped" => t("Clipping"),
            "layout.overflow" => t("Overflow"),
            "layout.text_overflow" => t("Text overflow"),
            "reference.invalid" => t("Missing reference"),
            "target.small" => t("Small target"),
            "contrast.low" => t("Low contrast"),
            "prototype.no_exit" => t("Overlay without an exit"),
            "prototype.test_failed" => &f.interaction,
            "prototype.unreachable" => t("Unreachable screen"),
            _ => &f.message,
        };
        if token {
            causes.insert(key, groups.len());
        }
        groups.push(Group {
            component: f.component.clone(),
            worst_ms: if f.rule == "contrast.low" {
                moments.get(&f.id).copied()
            } else {
                None
            },
            title: f
                .fix
                .as_ref()
                .map_or_else(|| title.to_owned(), |fix| tf("Use {0}", &[&fix.token])),
            detail: if let Some(c) = &f.component {
                c.detail(doc)
            } else if token {
                String::new()
            } else {
                f.message.clone()
            },
            ids: f
                .component
                .as_ref()
                .map_or_else(|| vec![f.id.clone()], |c| c.occurrences.clone()),
        });
    }
    for group in &mut groups {
        if group.detail.is_empty() {
            if group.ids.len() > 1 {
                group.title = format!("{}, {}", group.title, group.ids.len());
            }
            let mut seen = BTreeSet::new();
            group.ids.retain(|id| seen.insert(id.clone()));
            group.detail = group
                .ids
                .iter()
                .take(3)
                .map(|id| doc.nodes.get(id).map_or(id.as_str(), |n| n.name.as_str()))
                .collect::<Vec<_>>()
                .join(", ");
        }
    }
    let selected = (0..fixes.len()).collect();
    fixes.extend(tokens::alternatives(doc, &report));
    let mut skipped: Vec<_> = report
        .coverage
        .into_iter()
        .filter_map(|c| c.skipped)
        .collect();
    skipped.sort();
    skipped.dedup();
    Results {
        count,
        groups,
        fixes,
        selected,
        skipped,
    }
}

fn run(s: &Ink) -> Option<&Run> {
    s.request_review.as_ref()?.checks.as_ref()
}
fn edit(s: &mut Ink) -> Option<&mut Run> {
    s.request_review.as_mut()?.checks.as_mut()
}

fn start(s: &mut Ink, page_check: bool) {
    if !s.finish_drafts() {
        return;
    }
    let roots = if page_check {
        s.full()
            .roots
            .iter()
            .filter(|id| s.full().nodes[*id].page_id == s.page_id)
            .cloned()
            .collect()
    } else {
        s.selection.clone()
    };
    check(s, page_check, roots);
}

fn check(s: &mut Ink, page_check: bool, roots: Vec<String>) {
    recheck(s, page_check, roots, None);
}

fn recheck(
    s: &mut Ink,
    page_check: bool,
    roots: Vec<String>,
    backing: Option<ink_review::repair::Verification>,
) {
    let cancel = Arc::new(Cancel::default());
    let tab = s.tab_id;
    let page = s.page_id.clone();
    let selection = s.selection.clone();

    let doc = s.full().clone();
    let source = Arc::downgrade(&doc);
    let Some(panel) = s.request_review.as_mut() else {
        return;
    };
    panel.checks = Some(Run {
        tab,
        page,
        source,
        selection,
        roots: roots.clone(),
        page_check,
        cancel: cancel.clone(),
        results: None,
        backing: None,
        preview: false,
        applying: false,
        skipped: false,
        error: None,
    });
    let task = cancel.clone();
    s.link.run(
        move || {
            link::guard(|| {
                let (report, moments) = if roots.is_empty() {
                    (Report::default(), BTreeMap::new())
                } else {
                    lint::review(&doc, &roots, &task)
                };
                let mut data = results(&doc, report, &moments);
                if let Some(verification) = backing
                    && let Err(reason) = verification.check(&doc, &task)
                {
                    data.count += 1;
                    data.groups.insert(
                        0,
                        Group {
                            component: None,
                            title: t("Check the backing").into(),
                            detail: reason,
                            ids: vec![verification.target().to_owned()],
                            worst_ms: None,
                        },
                    );
                }
                Ok(data)
            })
        },
        move |s, result, _| {
            if run(s).is_some_and(|r| r.current(s) && Arc::ptr_eq(&r.cancel, &cancel))
                && let Some(r) = edit(s)
            {
                match result {
                    Ok(data) => r.results = Some(data),
                    Err(_) => {
                        r.error = Some(t("Couldn’t check the design. Run the check again.").into())
                    }
                }
            }
        },
    );
}

fn locate(s: &mut Ink, index: usize) {
    let Some(r) = run(s).filter(|r| r.current(s)) else {
        return;
    };
    let Some(group) = r.results.as_ref().and_then(|data| data.groups.get(index)) else {
        return;
    };
    let ids: Vec<_> = group
        .ids
        .iter()
        .filter(|id| s.committed().node(id).is_some())
        .cloned()
        .collect();
    if let Some(first) = ids.first()
        && history::inspect(s, first)
    {
        if ids.len() > 1 {
            s.select(ids.clone());
            s.zoom_to(Some(&ids), 1.);
        }
        let selection = s.selection.clone();
        if let Some(r) = edit(s) {
            r.selection = selection;
        }
    }
}

fn convert(s: &mut Ink, index: usize) {
    if !s.finish_drafts() {
        return;
    }
    let Some(r) = run(s).filter(|r| r.current(s)) else {
        return;
    };
    let Some(c) = r
        .results
        .as_ref()
        .and_then(|d| d.groups.get(index))
        .and_then(|g| g.component.as_ref())
    else {
        return;
    };
    let (page, roots, ids) = (r.page_check, r.roots.clone(), c.occurrences.clone());
    match lint::components::convert(s.full(), c) {
        Err(reason) => s.fail(t("Couldn’t create component"), &reason),
        Ok(commands) => {
            if s.commit_exact(
                s.full().revision,
                "Create component and instances",
                commands,
            ) {
                s.select(ids);
                check(s, page, roots);
            }
        }
    }
}

fn toggle(s: &mut Ink, index: usize) {
    let Some(data) = edit(s).and_then(|r| r.results.as_mut()) else {
        return;
    };
    let Some(fix) = data.fixes.get(index) else {
        return;
    };
    if !data.selected.remove(&index) {
        data.selected.retain(|n| {
            let other = &data.fixes[*n];
            other.id != fix.id || other.property != fix.property
        });
        data.selected.insert(index);
    }
}

fn apply(s: &mut Ink) {
    if !s.finish_drafts() {
        return;
    }
    let Some(r) = run(s).filter(|r| r.preview && r.current(s) && !r.applying) else {
        return;
    };
    let Some(data) = &r.results else { return };
    let fixes: Vec<_> = data
        .selected
        .iter()
        .map(|n| data.fixes[*n].clone())
        .collect();
    let doc = s.full().clone();
    let base = doc.revision;
    let request = r.cancel.clone();
    if let Some(r) = edit(s) {
        r.applying = true;
    }
    s.link.run(
        move || tokens::apply(&doc, &fixes),
        move |s, result, _| {
            let Some(r) = run(s).filter(|r| Arc::ptr_eq(&request, &r.cancel)) else {
                return;
            };
            let current = r.current(s);
            let (page, roots) = (r.page_check, r.roots.clone());
            if let Some(r) = edit(s) {
                r.applying = false;
            }
            if !current || !s.finish_drafts() || !run(s).is_some_and(|r| r.current(s)) {
                return;
            }
            match result {
                Err(message) => {
                    if let Some(r) = edit(s) {
                        r.error = Some(message);
                    }
                }
                Ok(commands) => {
                    if s.commit_exact(base, "Bind design variables", commands) {
                        check(s, page, roots);
                    }
                }
            }
        },
    );
}

fn label(value: impl Into<String>) -> El {
    text(value.into())
        .font(kit().ty.ui_medium)
        .color(kit().c.text_base)
        .wrap_anywhere()
}

fn detail(value: impl Into<String>) -> El {
    text(value.into())
        .font(kit().ty.ui)
        .color(kit().c.text_muted)
        .wrap_anywhere()
}

pub(super) fn panel(s: &Ink) -> El {
    let k = &*kit();
    let mut buttons = row().w_full().gap(space::ROW);
    for (page, key, title) in [
        (false, "lint-selection", "Selection"),
        (true, "lint-page", "Page"),
    ] {
        buttons = buttons.child(
            Button::new(t(title))
                .control_size(ControlSize::Large)
                .variant(ButtonVariant::Neutral)
                .skin_with(|skin| skin.shadows(vec![]))
                .disabled(!page && s.selection.is_empty())
                .on_press(move |s: &mut Ink| start(s, page))
                .build(k)
                .key(key)
                .w(0.)
                .grow(1.)
                .help(if page {
                    t("Check the current page")
                } else {
                    t("Check the selected layers")
                }),
        );
    }
    let body = col()
        .key("design-checks")
        .fill(k.c.bg_base)
        .w_full()
        .padding(space::EDGE)
        .gap(space::ROW)
        .child(
            text(t("Design checks"))
                .key("lint-title")
                .font(ink().title)
                .color(k.c.text_base)
                .h(18.),
        )
        .child(buttons);
    let Some(r) = run(s) else { return body };
    if !r.current(s) {
        return body.child(detail(t(
            "The design or selection changed. Run the check again.",
        )));
    }
    if let Some(error) = &r.error {
        return body.child(detail(error));
    }
    let Some(data) = &r.results else {
        return body.child(detail(t("Checking design…")));
    };
    if let Some(view) = &r.backing {
        return body.child(backing::panel(s, view));
    }
    if r.preview {
        return body.child(preview(s, r, data));
    }
    let mut list = col()
        .w_full()
        .pt(space::ROW)
        .gap(space::FIELD)
        .child(label(tn(data.count, "{0} finding", "{0} findings")));
    for (index, group) in data.groups.iter().enumerate() {
        let row = col()
            .w_full()
            .key(format!("lint/group/{index}"))
            .gap(space::TIGHT)
            .child(label(if group.component.is_some() {
                tf("{0} matching groups", &[&group.ids.len().to_string()])
            } else {
                group.title.clone()
            }))
            .child(detail(&group.detail));
        list = list.child(
            k.interactive(
                row.role("button")
                    .label(tf("Show on canvas, {0}", &[&group.title])),
            )
            .keyboard_focus_only()
            .press_on_return()
            .on_press(move |s: &mut Ink| locate(s, index))
            .help(t("Show on canvas")),
        );
        if group.worst_ms.is_some() {
            list = list.child(backing::button(index));
        }
        if group.component.is_some() {
            let first = &s.full().nodes[&group.ids[0]].name;
            list = list.child(
                Button::new(t("Create component"))
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Large)
                    .on_press(move |s: &mut Ink| convert(s, index))
                    .build(k)
                    .key(format!("lint/component/{index}"))
                    .w_full()
                    .help(tf(
                        "Make {0} the component and keep each instance’s text. You can undo this.",
                        &[first],
                    )),
            );
        }
    }
    if !data.fixes.is_empty() {
        list = list.child(
            Button::new(t("Preview fixes"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    let selection = s.selection.clone();
                    if let Some(r) = edit(s) {
                        r.preview = true;
                        r.selection = selection;
                    }
                    tx.scroll_to_instant("request-list", 0., 0.);
                })
                .build(k)
                .key("lint-preview")
                .w_full(),
        );
    }
    if !data.skipped.is_empty() {
        list = list.child(
            Button::new(t("Skipped checks"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut Ink| {
                    if let Some(r) = edit(s) {
                        r.skipped = !r.skipped;
                    }
                })
                .build(k)
                .key("lint-skipped"),
        );
        if r.skipped {
            list = list.children(data.skipped.iter().map(detail));
        }
    }
    body.child(list)
}

fn preview(s: &Ink, r: &Run, data: &Results) -> El {
    let k = &*kit();
    let mut body = col()
        .pt(space::ROW)
        .gap(space::FIELD)
        .w_full()
        .child(label(t("Preview fixes")));
    for (index, fix) in data.fixes.iter().enumerate() {
        let name = s
            .committed()
            .node(&fix.id)
            .map_or(&fix.id, |node| &node.name);
        let title = format!("{name}, {}, {}", fix.property, fix.token);
        let mut item = col().w_full().child(
            Checkbox::new(data.selected.contains(&index))
                .label(title)
                .wrap_anywhere()
                .disabled(r.applying)
                .on_toggle(move |s: &mut Ink| toggle(s, index))
                .build(k)
                .key(format!("lint/fix/{index}")),
        );
        for change in &fix.preview {
            let theme = if change.theme.is_empty() {
                t("Default").to_owned()
            } else {
                change
                    .theme
                    .iter()
                    .map(|(key, value)| format!("{key} {value}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            item = item.child(
                text(format!("{theme}, {} → {}", change.before, change.after))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap_anywhere(),
            );
        }
        body = body.child(item);
    }
    let cancel = Button::new(t("Cancel"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .disabled(r.applying)
        .on_press(|s: &mut Ink| {
            if let Some(r) = edit(s) {
                r.preview = false;
            }
        })
        .build(k)
        .key("lint-cancel");
    let submit = Button::new(tn(data.selected.len(), "Apply {0} fix", "Apply {0} fixes"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .disabled(r.applying || data.selected.is_empty())
        .on_press(apply)
        .build(k)
        .key("lint-apply")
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
