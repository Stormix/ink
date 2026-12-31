use std::borrow::Cow;

use crate::widgets::Button;
use rune::{Cursor, Drag, El, GrowthSpec, Phase, ScrollSpec, Tx, col, el, row, text};

use super::{Preview, Step, panel::WIDTH, time};
use crate::{
    icons,
    link::guard,
    overlay,
    render::Renderer,
    settings::{self, t},
    state::Ink,
    theme::{ink, kit},
    widgets::{bar, keyboard_button, mini},
};

impl Preview {
    fn left(&self) -> f32 {
        if self.frame.is_none() && self.view.size[0] >= 1100. {
            264.
        } else {
            0.
        }
    }

    fn center(&self) -> [f32; 2] {
        [
            (self.view.size[0] + self.left() - WIDTH) / 2.,
            self.view.size[1] / 2.,
        ]
    }

    pub(super) fn fit(&mut self) {
        if let Some(bounds) = self.page.as_ref().and_then(|page| match &self.frame {
            Some(f) => page.scene.get(&f.id).map(|item| item.bounds),
            None => page.scene.extent(),
        }) {
            let (top, bottom) = if self.left() > 0. {
                (132., 72.)
            } else {
                (76., 110.)
            };
            self.view.camera =
                self.view
                    .fit(bounds, [self.left() + 32., top, WIDTH + 32., bottom], 2.);
        }
    }
}

pub(super) fn zoom(s: &mut Ink, factor: f32) {
    if let Some(p) = s.ext.preview.as_mut() {
        p.view.camera = p.view.zoom_at(p.center(), p.view.camera.zoom * factor);
    }
}

fn drag(s: &mut Ink, d: &mut Drag, _: &mut Tx) {
    let Some(p) = s.ext.preview.as_mut() else {
        return;
    };
    match d.phase {
        Phase::Down => p.drag = p.view.camera,
        Phase::Up if d.cancelled() => p.view.camera = p.drag,
        _ => {
            p.view.camera.x = p.drag.x - d.dx / p.drag.zoom;
            p.view.camera.y = p.drag.y - d.dy / p.drag.zoom;
        }
    }
}

fn page(s: &mut Ink, id: String) {
    let Some(p) = s.ext.preview.as_mut() else {
        return;
    };
    let Some(frozen) = p.frozen.clone() else {
        return;
    };
    if p.busy() || matches!(p.step, Step::Confirm | Step::Reading) || p.page_id == id {
        return;
    }
    let request = p.request;
    p.step = Step::Reading;
    s.link.run(
        move || {
            guard(|| {
                frozen
                    .snapshot()
                    .page(&id)
                    .map(|page| (page, id))
                    .map_err(anyhow::Error::msg)
            })
        },
        move |s, result, _| {
            let Some(p) = s.ext.preview.as_mut().filter(|p| p.request == request) else {
                return;
            };
            p.step = Step::Reviewing;
            match result {
                Ok((page, id)) => {
                    p.renderer = Renderer::new(s.link.clone());
                    p.page = Some(page);
                    p.page_id = id;
                    p.failed_image = false;
                    p.fit();
                }
                Err(_) => p.failed_image = true,
            }
        },
    );
}

fn pages(p: &Preview) -> El {
    let k = &*kit();
    let mut dock = col()
        .key("preview-layers")
        .w(p.left())
        .pin(Some(0.), Some(0.), None, Some(0.))
        .hit()
        .fill(k.c.bg_base)
        .border_sides([0., 1., 0., 0.], k.c.border_muted)
        .pt(52.)
        .pb(22.)
        .child(text(t("Layers")).font(ink().panel_title).ml(16.).h(36.))
        .child(text(t("Pages")).font(k.ty.ui_medium).ml(16.).h(28.));
    if let Some(frozen) = &p.frozen {
        let pages = &frozen.snapshot().document.pages;
        dock = dock.child(
            k.scroll_bar(
                col()
                    .key("preview-pages")
                    .w_full()
                    .px(8.)
                    .max_h((p.view.size[1] * 0.26).min(220.))
                    .scroll(ScrollSpec::default())
                    .children(pages.iter().map(|item| {
                        let id = item.id.clone();
                        let mut control = row()
                            .key(format!("preview-page/{id}"))
                            .w_full()
                            .h(28.)
                            .px(8.)
                            .items_center()
                            .role("button")
                            .label(item.name.clone())
                            .child(
                                text(item.name.clone())
                                    .truncate()
                                    .min_w(0.)
                                    .help_when_truncated(item.name.clone()),
                            );
                        if p.page_id == id {
                            control = control.fill(ink().row);
                        }
                        keyboard_button(control).on_press(move |s: &mut Ink| page(s, id.clone()))
                    })),
            ),
        );
    }
    let count = p.page.as_ref().map_or(0, |page| page.scene.items.len());
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        count,
        26.,
        |_: &Ink, i| Cow::Owned(format!("preview-layer/{i}")),
        |s: &Ink, i| {
            let p = s.ext.preview.as_ref().unwrap();
            let items = &p.page.as_ref().unwrap().scene.items;
            let item = &items[items.len() - 1 - i];
            let title = item.node.name.clone();
            let bounds = item.bounds;
            keyboard_button(
                row()
                    .role("button")
                    .label(title.clone())
                    .w_full()
                    .h(26.)
                    .items_center()
                    .pl(if item.parent.is_some() { 28. } else { 16. })
                    .pr(8.)
                    .child(
                        text(title.clone())
                            .min_w(0.)
                            .truncate()
                            .help_when_truncated(title),
                    ),
            )
            .on_press(move |s: &mut Ink| {
                if let Some(p) = &mut s.ext.preview {
                    p.view.camera =
                        p.view
                            .fit(bounds, [p.left() + 48., 136., WIDTH + 48., 80.], 4.);
                }
            })
        },
    );
    dock.child(
        k.scroll_bar(
            col()
                .key("preview-layer-list")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .border_sides([1., 0., 0., 0.], k.c.border_muted)
                .scroll(ScrollSpec::default())
                .child(list),
        ),
    )
    .child(
        text(t("Read-only preview"))
            .ml(16.)
            .mt(16.)
            .font(k.ty.ui_medium),
    )
    .child(
        text(t("Agents still edit the live design."))
            .ml(16.)
            .mt(8.)
            .color(k.c.text_muted),
    )
}

fn banner(p: &Preview) -> El {
    let k = &*kit();
    let narrow = p.left() == 0.;
    let width = if narrow { 340. } else { 432. };
    let label = if narrow {
        time::clock(p.version.time())
    } else {
        format!(
            "{}   r{}",
            time::precise(p.version.time()),
            p.version.revision()
        )
    };
    let banner = bar("preview-banner")
        .w(width)
        .h(36.)
        .pl(12.)
        .pr(4.)
        .gap(12.)
        .child(text(t("Read-only preview")).font(k.ty.ui_medium))
        .child(
            text(label.clone())
                .min_w(0.)
                .grow(1.)
                .truncate()
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .help_when_truncated(label),
        )
        .child(
            Button::new(t("Back to live"))
                .disabled(p.busy())
                .on_press(super::back)
                .build(k)
                .key("preview-back")
                .press_on_return()
                .size(104., 28.),
        );
    banner.absolute(
        p.center()[0] - width / 2.,
        if narrow { p.view.size[1] - 88. } else { 68. },
    )
}

fn foot(p: &Preview) -> El {
    let k = &*kit();
    let zoom_bar = bar("zoom-bar")
        .w(108.)
        .pin(None, None, Some(WIDTH + 16.), Some(12.))
        .child(
            mini("preview-out".into(), &icons::MINUS, "Zoom out", |s, _| {
                zoom(s, 0.8)
            })
            .size(30., 32.),
        )
        .child(
            keyboard_button(
                row()
                    .size(48., 32.)
                    .center()
                    .key("preview-fit")
                    .label(t("Fit everything"))
                    .role("button")
                    .child(text(format!("{:.0}%", p.view.camera.zoom * 100.)).font(k.ty.mono)),
            )
            .on_press(|s: &mut Ink| {
                if let Some(p) = &mut s.ext.preview {
                    p.fit();
                }
            }),
        )
        .child(
            mini("preview-in".into(), &icons::PLUS, "Zoom in", |s, _| {
                zoom(s, 1.25)
            })
            .size(30., 32.),
        );
    let mut controls = el().absolute(0., 0.).w_full().h_full().child(zoom_bar);
    if let Some(frozen) = &p.frozen {
        let pages = &frozen.snapshot().document.pages;
        if let Some(i) = pages.iter().position(|page| page.id == p.page_id) {
            let next = pages[(i + 1) % pages.len()].id.clone();
            let name = &pages[i].name;
            let picker = bar("preview-page")
                .w(86.)
                .px(8.)
                .pin(Some(p.left() + 16.), None, None, Some(12.))
                .child(
                    text(name.clone())
                        .truncate()
                        .help_when_truncated(name.clone()),
                );
            if pages.len() > 1 {
                controls = controls.child(
                    keyboard_button(picker.role("button").label(t("Next page")))
                        .on_press(move |s: &mut Ink| page(s, next.clone())),
                );
            } else if p.left() > 0. {
                controls = controls.child(picker);
            }
        }
        if p.left() > 0. {
            controls = controls.child(p.strip.view().pin(
                Some(p.left() + 110.),
                None,
                None,
                Some(12.),
            ));
        }
    }
    controls
}

pub(super) fn view(s: &Ink, p: &Preview) -> El {
    let k = &*kit();
    let mut stage = el()
        .key("preview-canvas")
        .w_full()
        .h_full()
        .hit()
        .cursor(Cursor::Grab)
        .on_drag(drag)
        .on_wheel(|s: &mut Ink, e, _| {
            let Some(p) = s.ext.preview.as_mut() else {
                return false;
            };
            let speed = settings::prefs().scroll_speed;
            p.view.camera.x -= e.dx * speed / p.view.camera.zoom;
            p.view.camera.y -= e.dy * speed / p.view.camera.zoom;
            true
        })
        .on_magnify(|s: &mut Ink, e, _| {
            let Some(p) = s.ext.preview.as_mut() else {
                return false;
            };
            p.view.camera = p
                .view
                .zoom_at([e.x, e.y], p.view.camera.zoom * (1. + e.delta));
            true
        })
        .child(overlay::dots());
    if let Some(page) = &p.page
        && !p.failed_image
    {
        stage = stage.child(overlay::artwork(&p.renderer, p.view));
        for root in page
            .scene
            .items
            .iter()
            .filter(|item| item.parent.is_none() && item.visible)
        {
            let [x, y, w, _] = p.view.rect(root.bounds);
            if x + w > p.left() && x < p.view.size[0] - WIDTH && y >= 20. && y < p.view.size[1] {
                stage = stage.child(
                    text(root.node.name.clone())
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .absolute(x, y - 20.)
                        .w(w)
                        .truncate(),
                );
            }
        }
    }
    let mut base = el().w_full().h_full().clip_rounded(0.).child(stage);
    if p.left() > 0. {
        base = base.child(pages(p));
    }
    let active = crate::tabs::home_tabs(s)
        .position(|(id, _, _)| id == s.tab_id)
        .unwrap_or(0);
    let tabs = bar("preview-tabs")
        .w(332.)
        .px(8.)
        .gap(12.)
        .absolute(p.center()[0] - 166., 20.)
        .children(
            crate::tabs::home_tabs(s)
                .skip(active.saturating_sub(1))
                .take(2)
                .map(|(id, name, _)| {
                    let mut tab = row().min_w(0.).grow(1.).h(26.).px(8.).items_center().child(
                        text(name.to_owned())
                            .truncate()
                            .help_when_truncated(name.to_owned()),
                    );
                    if s.tab_id == id {
                        tab = tab.fill(ink().row);
                    }
                    tab
                }),
        );
    base.child(tabs).child(banner(p)).child(foot(p))
}
