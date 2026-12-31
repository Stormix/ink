use super::*;
use crate::widgets::Button;
use crate::{theme::ink, widgets::keyboard_button};
use ink_owner::FramePreview;
use rune::{ScrollSpec, col, text};
use rune_kit::ButtonVariant;

pub(super) struct Browse {
    pub(super) id: String,
    versions: Arc<Vec<FrameVersion>>,
    index: usize,
    frozen: Option<Arc<FramePreview>>,
    error: Option<String>,
}

pub(crate) fn selected(s: &Ink) -> Option<&String> {
    let [id] = s.selection.as_slice() else {
        return None;
    };
    (s.full().nodes.get(id)?.kind == ink_model::Kind::Frame).then_some(id)
}

pub(crate) fn open(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let Some(id) = selected(s).cloned() else {
        return;
    };
    let owner = s.owner.clone();
    let library = s.library.clone().ok();
    let tab = s.tab_id;
    tx.blur();
    s.link.run(
        move || {
            guard(|| {
                owner
                    .frame_versions(&id, library.as_ref())
                    .map(|versions| (id, versions))
            })
        },
        move |s, result, tx| {
            if s.tab_id != tab || !extensions::history_open(s) || active(s) {
                return;
            }
            match result {
                Ok((id, versions)) if selected(s) == Some(&id) => {
                    if versions.is_empty() {
                        s.say(
                            t("No earlier versions"),
                            t("Edit the frame or save a checkpoint to start its history."),
                        );
                    } else {
                        load(s, tx, id, Arc::new(versions), 0);
                    }
                }
                Ok(_) => {}
                Err(error) => s.fail(t("Couldn’t load frame history"), error.to_string()),
            }
        },
    );
}

fn load(s: &mut Ink, tx: &mut Tx, id: String, versions: Arc<Vec<FrameVersion>>, index: usize) {
    let request = uuid::Uuid::new_v4();
    let version = versions[index].clone();
    let owner = s.owner.clone();
    let library = s.library.clone().ok();
    let frame = Browse {
        id: id.clone(),
        versions,
        index,
        frozen: None,
        error: None,
    };
    settings::navigate::stop(s);
    begin(s, request, version.clone(), Some(frame));
    tx.blur();
    s.link.run(
        move || {
            guard(|| {
                let frozen = owner.preview_frame(&id, &version, library.as_ref())?;
                let snap = frozen.snapshot();
                let page = snap
                    .page(
                        snap.document
                            .page_of(&id)
                            .ok_or_else(|| anyhow::anyhow!("The frame is missing."))?,
                    )
                    .map_err(anyhow::Error::msg)?;
                Ok((Arc::new(frozen), page))
            })
        },
        move |s, result, _| {
            let Some(p) = s.ext.preview.as_mut().filter(|p| p.request == request) else {
                return;
            };
            let frame = p.frame.as_mut().unwrap();
            p.step = Step::Reviewing;
            match result {
                Ok((frozen, page)) => {
                    frame.frozen = Some(frozen);
                    p.page = Some(page);
                    p.fit();
                }
                Err(error) => {
                    frame.error = Some(error.to_string());
                    p.failed_image = true;
                }
            }
        },
    );
}

fn apply(s: &mut Ink, tx: &mut Tx, copy: bool) {
    let Some(p) = s
        .ext
        .preview
        .as_mut()
        .filter(|p| p.step == Step::Reviewing && !p.failed_image)
    else {
        return;
    };
    let Some(frozen) = p.frame.as_ref().and_then(|f| f.frozen.clone()) else {
        return;
    };
    let request = p.request;
    let owner = s.owner.clone();
    p.step = Step::Restore;
    tx.blur();
    s.link.run(
        move || {
            guard(|| owner.apply_frame_preview(&frozen, copy, &uuid::Uuid::new_v4().to_string()))
        },
        move |s, result, tx| {
            let Some(p) = s.ext.preview.as_mut().filter(|p| p.request == request) else {
                return;
            };
            match result {
                Ok(id) => {
                    let original = p.frame.as_ref().unwrap().id.clone();
                    back_after_write(s, tx);
                    s.reload();
                    s.select(vec![id.clone()]);
                    if copy {
                        s.zoom_to(Some(&[original, id]), 1.);
                    } else {
                        s.zoom_to(Some(&[id]), 1.);
                    }
                }
                Err(error) => {
                    p.step = Step::Reviewing;
                    p.frame.as_mut().unwrap().error = Some(error.to_string());
                }
            }
        },
    );
}

pub(super) fn panel(s: &Ink, p: &Preview, f: &Browse) -> El {
    let k = &*kit();
    let mut list = col()
        .key("frame-versions")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(8.)
        .scroll(ScrollSpec::default());
    for (i, v) in f.versions.iter().enumerate() {
        let caption = match v {
            FrameVersion::Edit(e) => format!("{} · r{}", e.author, e.revision),
            FrameVersion::Checkpoint(c) => tf("Checkpoint · {0}", &[&c.name]),
        };
        let row = col()
            .key(format!("frame-version/{i}"))
            .w_full()
            .px(8.)
            .h(54.)
            .justify_center()
            .gap(4.)
            .child(text(caption.clone()).font(k.ty.ui_medium).truncate())
            .child(
                text(format!(
                    "{} · {}",
                    time::day(v.time()),
                    time::clock(v.time())
                ))
                .font(k.ty.small)
                .color(k.c.text_muted),
            );
        list = list.child(if i == f.index {
            row.fill(ink().row)
        } else if p.busy() {
            row
        } else {
            let id = f.id.clone();
            let versions = f.versions.clone();
            keyboard_button(row.role("button").label(caption)).on_press(
                move |s: &mut Ink, tx: &mut Tx| load(s, tx, id.clone(), versions.clone(), i),
            )
        });
    }
    let name = s.full().nodes.get(&f.id).map_or(f.id.as_str(), |n| &n.name);
    let stale = f
        .frozen
        .as_ref()
        .is_some_and(|v| Some(v.stamp()) != s.owner.activity_stamp());
    let blocked = p.step != Step::Reviewing || p.failed_image || stale;
    let detail = if stale {
        t("The live design changed. Reopen frame history before copying or restoring.").to_owned()
    } else if let Some(reason) = &f.error {
        reason.clone()
    } else if p.failed_image {
        t("Couldn’t draw the preview. Choose another version.").to_owned()
    } else if p.busy() {
        t("Updating frame…").to_owned()
    } else if p.step == Step::Reading {
        t("Opening preview…").to_owned()
    } else {
        tf(
            "Add an editable copy beside {0} or restore only this frame. You can undo either change.",
            &[name],
        )
    };
    let actions = col()
        .key("frame-actions")
        .w_full()
        .px(16.)
        .pt(16.)
        .pb(8.)
        .gap(8.)
        .h(236.)
        .shrink_by(0.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(
            text(format!("{name} · r{}", p.version.revision()))
                .font(k.ty.ui_medium)
                .truncate(),
        )
        .child(
            col()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .child(
                    text(detail)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap_anywhere(),
                ),
        )
        .child(
            Button::new(t("Add copy beside frame"))
                .variant(ButtonVariant::Neutral)
                .disabled(blocked)
                .on_press(|s: &mut Ink, tx: &mut Tx| apply(s, tx, true))
                .build(k)
                .key("frame-copy")
                .w_full()
                .h(34.),
        )
        .child(
            Button::new(t("Restore frame"))
                .variant(ButtonVariant::Neutral)
                .disabled(blocked)
                .on_press(|s: &mut Ink, tx: &mut Tx| apply(s, tx, false))
                .build(k)
                .key("frame-restore")
                .w_full()
                .h(34.),
        )
        .child(
            Button::new(t("Back to current"))
                .variant(ButtonVariant::Neutral)
                .disabled(p.busy())
                .on_press(back)
                .build(k)
                .key("frame-back")
                .w_full()
                .h(34.),
        );
    col()
        .key("history-panel")
        .pin(None, Some(0.), Some(0.), Some(0.))
        .w(panel::WIDTH)
        .fill(k.c.bg_base)
        .hit()
        .border_sides([0., 0., 0., 1.], k.c.border_muted)
        .child(
            text(t("Frame history"))
                .font(ink().panel_title)
                .ml(16.)
                .mt(32.)
                .h(32.),
        )
        .child(k.scroll_bar(list))
        .child(actions)
}
