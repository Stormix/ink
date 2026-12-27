//! One image of a chat over the whole window, to look at it properly.

use rune::{Cursor, El, Image, Key, KeyEvent, SurfaceFit, Tx, col, el, icon, row, text};

use super::{Chat, images::Attached};
use crate::{
    chrome::TITLEBAR,
    icons,
    settings::{t, tf},
    state::Ink,
    theme::kit,
};

const SCROLL: &str = "viewer/scroll";
const EDGE: f32 = 20.;
const BUTTON: f32 = 36.;
/// Room for the window's own buttons on macOS.
const LEADING: f32 = 96.;
/// The longest side of the picture that is loaded, in pixels.
const LONGEST: f32 = 8192.;
/// A small icon grows to about this, so it is easier to see than its preview.
const SMALL: f32 = 480.;

pub(super) struct Viewer {
    images: Vec<Attached>,
    at: usize,
    full: Image,
    /// Whether the whole image had been read, or had failed, when it was last drawn.
    settled: bool,
    actual: bool,
}

impl Viewer {
    /// True once, when the whole image can replace its preview.
    pub(super) fn poll(&mut self) -> bool {
        let settled = self.full.size().is_some() || self.full.error().is_some();
        settled && !std::mem::replace(&mut self.settled, settled)
    }

    fn image(&self) -> &Attached {
        &self.images[self.at]
    }

    /// The size of the whole image. A photo can be stored on its side, so the shape comes from
    /// the picture itself.
    fn size(&self) -> [f32; 2] {
        let (w, h) = self.image().picture.size();
        let longest = w.max(h) as f32;
        let drawn = self.full.intrinsic_size();
        let [dw, dh] = drawn
            .or_else(|| self.image().preview.intrinsic_size())
            .unwrap_or([w as f32, h as f32]);
        [dw, dh].map(|side| side * longest / dw.max(dh))
    }
}

/// How much to scale an image so that all of it shows.
fn fit([w, h]: [f32; 2], room: [f32; 2]) -> f32 {
    let most = (SMALL / w.max(h)).max(1.);
    (room[0] / w).min(room[1] / h).min(most)
}

impl Chat {
    pub fn is_viewing(&self) -> bool {
        self.viewer.is_some()
    }
}

/// Opens an image of the chat on screen, among the others of its message.
pub(super) fn open(s: &mut Ink, id: u64) {
    let Some(thread) = s.chat.threads.first() else {
        return;
    };
    let sent = thread.turns.iter().rev().map(|turn| &turn.images);
    let mut messages = std::iter::once(&thread.mentions.images).chain(sent);
    let Some(images) = messages.find(|images| images.iter().any(|image| image.id == id)) else {
        return;
    };
    let images = images.clone();
    let at = images.iter().position(|image| image.id == id).unwrap_or(0);
    show(s, images, at);
}

fn show(s: &mut Ink, images: Vec<Attached>, at: usize) {
    let data = images[at].picture.data().clone();
    let full = s.chat.images(&s.link).load_scaled(data, LONGEST, 1.);
    s.chat.viewer = Some(Viewer {
        images,
        at,
        full,
        settled: false,
        actual: false,
    });
}

fn close(s: &mut Ink) {
    s.chat.viewer = None;
}

fn step(s: &mut Ink, forward: bool) {
    let Some(viewer) = s.chat.viewer.take() else {
        return;
    };
    let count = viewer.images.len();
    let at = (viewer.at + if forward { 1 } else { count - 1 }) % count;
    if at == viewer.at {
        s.chat.viewer = Some(viewer);
    } else {
        show(s, viewer.images, at);
    }
}

fn zoom(s: &mut Ink) {
    if let Some(viewer) = &mut s.chat.viewer {
        viewer.actual = !viewer.actual;
    }
}

/// Nothing behind the image hears the keyboard. Escape closes it by itself.
pub fn key(s: &mut Ink, e: &KeyEvent) -> bool {
    match e.key {
        Key::Left => step(s, false),
        Key::Right => step(s, true),
        _ => return false,
    }
    true
}

/// Light on dark in both themes, because the button can be over any image.
fn button(key: &str, label: &str, width: f32, press: impl Fn(&mut Ink) + 'static) -> El {
    let k = &*kit();
    let button = row()
        .key(format!("viewer/{key}"))
        .h(BUTTON)
        .min_w(width)
        .center()
        .radius(BUTTON / 2.)
        .fill(k.c.black.alpha(0.6))
        .border(1., k.c.white.alpha(0.16))
        .role("button")
        .label(t(label));
    k.interactive_with(button, k.c.white.alpha(0.12), k.c.white.alpha(0.2))
        .on_press(move |s: &mut Ink| press(s))
}

pub fn build(s: &Ink) -> Option<El> {
    let viewer = s.chat.viewer.as_ref()?;
    let k = &*kit();
    let image = viewer.image();
    let several = viewer.images.len() > 1;
    let [width, height] = s.view.size;
    let height = height - TITLEBAR;
    let side = if several { EDGE * 2. + BUTTON } else { EDGE };
    let size = viewer.size();
    let scale = fit(
        size,
        [width - side * 2., height - EDGE * 2.].map(|v| v.max(1.)),
    );
    let damaged = viewer.full.error().is_some();
    let zooms = scale < 1. && !damaged;
    let actual = zooms && viewer.actual;
    let [w, h] = size.map(|v| v * if actual { 1. } else { scale });

    // The preview stands in until the whole image is read.
    let ready = viewer.full.size().is_some();
    let pixels = if ready { &viewer.full } else { &image.preview };
    let mut picture = el()
        .key("viewer/image")
        .size(w, h)
        .shrink_by(0.)
        .pixels_fit(pixels.pixels(), SurfaceFit::Fit)
        .role("img")
        .label(&image.name)
        // A press on the picture is not one beside it.
        .on_press(move |s: &mut Ink| {
            if zooms {
                zoom(s)
            }
        });
    picture = if zooms {
        picture.cursor(Cursor::Pointer)
    } else {
        picture
    };
    if !actual {
        picture = picture.radius(k.radius.md);
    }
    let body = if damaged {
        let problem = t("This image is damaged and can’t be shown.");
        row()
            .w_full()
            .h_full()
            .center()
            .child(text(problem).font(k.ty.ui).color(k.c.white))
    } else if actual {
        let middle = ((w - width) / 2.).max(0.);
        row()
            .key(format!("{SCROLL}/{}", image.id))
            .w_full()
            .h_full()
            .scroll_xy()
            .on_mount_any({
                let key = format!("{SCROLL}/{}", image.id);
                move |tx: &mut Tx| tx.scroll_to_instant(key.clone(), middle, 0.)
            })
            .child(
                row()
                    .w(w.max(width))
                    .h(h.max(height))
                    .center()
                    .child(picture),
            )
    } else {
        row().w_full().h_full().center().child(picture)
    };

    let white = k.c.white;
    let mut bar = row()
        .pin(Some(0.), Some(0.), Some(0.), None)
        .h(TITLEBAR)
        .fill(k.c.black.alpha(0.8))
        .pl(LEADING)
        .pr(EDGE)
        .gap(12.)
        .items_center()
        .child(
            text(&image.name)
                .font(k.ty.ui_medium)
                .color(white)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    if several {
        let place = [viewer.at + 1, viewer.images.len()].map(|n| n.to_string());
        bar = bar.child(
            text(tf("{0} of {1}", &[&place[0], &place[1]]))
                .font(k.ty.ui)
                .color(white.alpha(0.65)),
        );
    }
    bar = bar.child(el().grow(1.));
    if zooms {
        let label = if actual {
            "Fit to window"
        } else {
            "Actual size"
        };
        bar = bar.child(
            button("zoom", label, BUTTON, zoom)
                .px(14.)
                .child(text(t(label)).font(k.ty.ui_medium).color(white)),
        );
    }
    bar = bar.child(
        button("close", "Close", BUTTON, close).child(icon(&icons::CLOSE, 18.).color(white)),
    );

    let arrow = |key, label, forward: bool| {
        let glyph = if forward {
            &icons::CHEVRON_RIGHT
        } else {
            &icons::CHEVRON_LEFT
        };
        let (left, right) = if forward {
            (None, Some(EDGE))
        } else {
            (Some(EDGE), None)
        };
        let top = TITLEBAR + (height - BUTTON) / 2.;
        button(key, label, BUTTON, move |s| step(s, forward))
            .child(icon(glyph, 18.).color(white))
            .pin(left, Some(top), right, None)
    };
    let arrows = several.then(|| {
        [
            arrow("previous", "Previous image", false),
            arrow("next", "Next image", true),
        ]
    });
    Some(
        el().key("viewer")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(k.c.black.alpha(0.88))
            .role("dialog")
            .label(&image.name)
            .modal(false, close)
            .on_press(close)
            .child(
                col()
                    .pin(Some(0.), Some(TITLEBAR), Some(0.), Some(0.))
                    .child(body),
            )
            .child(bar)
            .children(arrows.into_iter().flatten()),
    )
}
