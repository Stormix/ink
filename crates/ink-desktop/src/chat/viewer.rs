//! One image of a chat over the whole window, to look at it properly.

use crate::wet::Pours;
use std::path::PathBuf;

use rune::{
    Color, Cursor, El, FileDialogOptions, Image, Key, KeyEvent, Pixels, SurfaceFit, Tx, col, el,
    row, text,
};
use rune_kit::{Menu, MenuItem, Placement};

use super::{
    Chat,
    images::{Attached, LIMITS, Shown},
    reading,
};
use crate::{
    chrome::TITLEBAR,
    exports, files, icons,
    icons::icon,
    settings::{t, tf},
    state::{Ink, Open},
    theme::{dark_menu_kit, kit},
};

const SCROLL: &str = "viewer/scroll";
const SIZES: &str = "viewer/sizes";
const EDGE: f32 = 20.;
const BUTTON: f32 = 36.;
/// Room for the window's own buttons on macOS.
const LEADING: f32 = 96.;
/// The longest side of the picture that is loaded, in pixels.
const LONGEST: f32 = 8192.;
/// A small icon grows to about this, so it is easier to see than its preview.
const SMALL: f32 = 480.;

#[derive(Clone, Copy, PartialEq)]
enum Zoom {
    Fit,
    /// Points for each pixel of the image.
    Exact(f32),
}

impl Zoom {
    fn label(self) -> String {
        match self {
            Zoom::Fit => t("Fit").into(),
            Zoom::Exact(scale) => format!("{:.0}%", scale * 100.),
        }
    }
}

struct Viewed {
    id: u64,
    name: String,
    shown: Shown,
}

impl Viewed {
    fn new(file: &Attached) -> Option<Self> {
        Some(Self {
            id: file.id,
            name: file.name.clone(),
            shown: file.shown.clone()?,
        })
    }
}

pub(super) struct Viewer {
    images: Vec<Viewed>,
    at: usize,
    full: Image,
    /// Whether the whole image had been read, or had failed, when it was last drawn.
    settled: bool,
    zoom: Zoom,
    /// The part of the image to put in the middle of the window, from 0 to 1 on each side.
    middle: [f32; 2],
    /// An image too tall to load in one piece, from top to bottom at its actual size.
    strips: Vec<Pixels>,
}

/// The middle of the top edge, where a tall page starts.
const TOP: [f32; 2] = [0.5, 0.];

impl Viewer {
    /// True once, when the whole image can replace its preview.
    pub(super) fn poll(&mut self) -> bool {
        let settled = self.full.size().is_some() || self.full.error().is_some();
        settled && !std::mem::replace(&mut self.settled, settled)
    }

    fn image(&self) -> &Viewed {
        &self.images[self.at]
    }

    /// The size of the whole image. A photo can be stored on its side, so the shape comes from
    /// the picture itself.
    fn size(&self) -> [f32; 2] {
        let (w, h) = self.image().shown.picture.size();
        let longest = w.max(h) as f32;
        let drawn = self.full.intrinsic_size();
        let [dw, dh] = drawn
            .or_else(|| self.image().shown.preview.intrinsic_size())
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
    let images: Vec<_> = images.iter().filter_map(Viewed::new).collect();
    if let Some(at) = images.iter().position(|image| image.id == id) {
        show(s, images, at);
    }
}

fn show(s: &mut Ink, images: Vec<Viewed>, at: usize) {
    let data = images[at].shown.picture.data().clone();
    let full = s
        .chat
        .images(&s.link)
        .load_scaled_with_limits(data, LONGEST, 1., LIMITS);
    s.chat.viewer = Some(Viewer {
        images,
        at,
        full,
        settled: false,
        zoom: Zoom::Fit,
        middle: TOP,
        strips: vec![],
    });
}

fn close(s: &mut Ink) {
    s.open = None;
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

fn scroll_key(viewer: &Viewer) -> String {
    format!("{SCROLL}/{}/{}", viewer.image().id, viewer.zoom.label())
}

/// The scrolled area for an image drawn this large.
fn area(size: [f32; 2], room: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|side| size[side].max(room[side]))
}

/// Shows the image at another size, around the part that is in the middle of the window now.
fn resize(s: &mut Ink, zoom: Zoom, tx: &mut Tx) {
    let Some(viewer) = &mut s.chat.viewer else {
        return;
    };
    let Zoom::Exact(scale) = viewer.zoom else {
        viewer.zoom = zoom;
        viewer.middle = TOP;
        return load_strips(s);
    };
    let drawn = viewer.size().map(|side| side * scale);
    tx.read_scroll_offset(scroll_key(viewer), move |s: &mut Ink, at, _| {
        let Some(viewer) = &mut s.chat.viewer else {
            return;
        };
        if let Some(at) = at {
            let area = area(drawn, at.viewport);
            viewer.middle = [0, 1].map(|side| {
                let before = (area[side] - drawn[side]) / 2.;
                (at.offset[side] + at.viewport[side] / 2. - before) / drawn[side]
            });
        }
        viewer.zoom = zoom;
        load_strips(s);
    });
}

/// Reads an image too tall to load in one piece, once it shows at a size of its own.
fn load_strips(s: &mut Ink) {
    let Some(viewer) = &s.chat.viewer else {
        return;
    };
    let [w, h] = viewer.size();
    if viewer.zoom == Zoom::Fit || !viewer.strips.is_empty() || w > LONGEST || h <= LONGEST {
        return;
    }
    let (id, picture) = (viewer.image().id, viewer.image().shown.picture.clone());
    s.link.run(
        move || picture.strips(LONGEST as u32 / 2).unwrap_or_default(),
        move |s, strips, _| {
            if let Some(viewer) = &mut s.chat.viewer
                && viewer.image().id == id
            {
                let pixels = |(w, h, rgba)| Pixels::from_rgba(w, h, rgba);
                viewer.strips = strips.into_iter().map(pixels).collect();
            }
        },
    );
}

/// What to call the file. A pasted image has no ending, and one from the web can have a wrong one.
fn file_name(name: &str, endings: &[&str]) -> PathBuf {
    let mut path = PathBuf::from(exports::clean(name));
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let was_image = files::is_image(&path) || ending.as_deref().is_some_and(reading::is_converted);
    if was_image && !ending.is_some_and(|e| endings.contains(&e.as_str())) {
        path.set_extension("");
    }
    exports::with_ending(path, endings)
}

/// Asks for a new file and writes the image to it, exactly as it was attached.
fn save(s: &mut Ink, tx: &mut Tx) {
    let Some(viewer) = &s.chat.viewer else {
        return;
    };
    let image = viewer.image();
    let picture = image.shown.picture.clone();
    let endings = picture.endings();
    let name = file_name(&image.name, endings);
    let options = FileDialogOptions {
        title: t("Save image").into(),
        file_name: Some(name.to_string_lossy().into_owned()),
        filters: vec![(
            t("Images").into(),
            endings.iter().map(|&kind| kind.into()).collect(),
        )],
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => exports::with_ending(path, endings),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        s.link.run(
            move || {
                exports::write_new(&path, picture.data())?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                Ok(name.into_owned())
            },
            |s, result: Result<String, String>, _| match result {
                Ok(name) => s.say(t("Image saved"), name),
                Err(error) => s.fail(t("The image couldn’t be saved"), error),
            },
        );
    });
}

/// Nothing behind the image hears the keyboard. Escape closes it by itself.
pub fn key(s: &mut Ink, e: &KeyEvent) -> bool {
    if s.open == Some(Open::Select(SIZES)) {
        return false;
    }
    match e.key {
        Key::Left => step(s, false),
        Key::Right => step(s, true),
        _ => return false,
    }
    true
}

/// Light on dark in both themes, because the button can be over any image.
fn button(key: &str, label: &str, fill: Color) -> El {
    let k = &*kit();
    let button = row()
        .key(format!("viewer/{key}"))
        .h(BUTTON)
        .min_w(BUTTON)
        .center()
        .radius(k.radius.sm)
        .fill(fill)
        .border(1., k.c.white.alpha(0.16))
        .role("button")
        .label(t(label));
    k.interactive_with(button, k.c.white.alpha(0.2), k.c.white.alpha(0.28))
}

/// The size of the image, and the menu that changes it.
fn sizes(s: &Ink, zoom: Zoom, fill: Color, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(SIZES));
    let trigger = button("zoom", "Image size", fill)
        .pl(16.)
        .pr(12.)
        .gap(8.)
        .child(
            text(zoom.label())
                .font(k.ty.ui_medium.features("'tnum' 1"))
                .color(k.c.white),
        )
        .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.white));
    let item = |label: String, to: Zoom| {
        MenuItem::new(label)
            .checked(zoom == to)
            .on_select_tx(move |s: &mut Ink, tx| {
                s.open = None;
                resize(s, to, tx);
            })
    };
    let mut menu = Menu::new(SIZES)
        .label(t("Image size"))
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .min_width(160.)
        .open(open)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(SIZES)))
        .on_close(|s: &mut Ink| s.open = None)
        .item(item(t("Fit to window").into(), Zoom::Fit))
        .separator();
    for scale in [0.5, 1., 2.] {
        let to = Zoom::Exact(scale);
        menu = menu.item(item(to.label(), to));
    }
    menu.pour(&dark_menu_kit(), layer)
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(viewer) = &s.chat.viewer else {
        return;
    };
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
    let room = [width, height];
    let exact = match viewer.zoom {
        Zoom::Exact(exact) => Some(exact),
        Zoom::Fit => None,
    };
    // A click goes to the actual size of an image that doesn’t fit, and back.
    let click = match viewer.zoom {
        Zoom::Exact(_) => Some(Zoom::Fit),
        Zoom::Fit => (scale < 1.).then_some(Zoom::Exact(1.)),
    };
    let [w, h] = size.map(|v| v * exact.unwrap_or(scale));

    // The preview stands in until the whole image is read.
    let ready = viewer.full.size().is_some();
    let pixels = if ready {
        &viewer.full
    } else {
        &image.shown.preview
    };
    let picture = if let Some(exact) = exact
        && !viewer.strips.is_empty()
    {
        col().children(viewer.strips.iter().map(|strip| {
            let (_, h) = strip.size();
            el().size(w, h as f32 * exact)
                .shrink_by(0.)
                .pixels_fit(strip, SurfaceFit::Stretch)
        }))
    } else {
        el().pixels_fit(pixels.pixels(), SurfaceFit::Fit)
    };
    let mut picture = picture
        .key("viewer/image")
        .size(w, h)
        .shrink_by(0.)
        .role("img")
        .label(&image.name)
        // A press on the picture is not one beside it.
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            if let Some(zoom) = click {
                resize(s, zoom, tx)
            }
        });
    picture = if click.is_some() {
        picture.cursor(Cursor::Pointer)
    } else {
        picture
    };
    if w <= width && h <= height {
        picture = picture.radius(k.radius.md);
    }
    let body = if damaged {
        let problem = t("This image is damaged and can’t be shown.");
        row()
            .w_full()
            .h_full()
            .center()
            .child(text(problem).font(k.ty.ui).color(k.c.white))
    } else if exact.is_some() {
        let area = area([w, h], room);
        let [x, y] = [0, 1].map(|side| {
            let before = (area[side] - [w, h][side]) / 2.;
            let middle = before + viewer.middle[side] * [w, h][side];
            (middle - room[side] / 2.).clamp(0., area[side] - room[side])
        });
        let key = scroll_key(viewer);
        row()
            .key(&key)
            .w_full()
            .h_full()
            .scroll_xy()
            .on_mount_any(move |tx: &mut Tx| tx.scroll_to_instant(key.clone(), x, y))
            .child(row().w(area[0]).h(area[1]).center().child(picture))
    } else {
        row().w_full().h_full().center().child(picture)
    };

    let white = k.c.white;
    let mut bar = row()
        .pin(Some(0.), Some(0.), Some(0.), None)
        .h(TITLEBAR)
        .fill(k.c.black.alpha(0.92))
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
    let mut menus = vec![];
    let fill = white.alpha(0.12);
    let mut actions = row().gap(6.).shrink_by(0.);
    if !damaged {
        actions = actions.child(sizes(s, viewer.zoom, fill, &mut menus));
    }
    bar = bar.child(
        actions
            .child(
                button("save", "Save image", fill)
                    .help(t("Save image"))
                    .on_press(save)
                    .child(icon(&icons::IMPORT, 20.).color(white)),
            )
            .child(
                button("close", "Close", fill)
                    .on_press(close)
                    .child(icon(&icons::CLOSE, 20.).color(white)),
            ),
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
        button(key, label, k.c.black.alpha(0.6))
            .on_press(move |s: &mut Ink| step(s, forward))
            .child(icon(glyph, 20.).color(white))
            .pin(left, Some(top), right, None)
    };
    let arrows = several.then(|| {
        [
            arrow("previous", "Previous image", false),
            arrow("next", "Next image", true),
        ]
    });
    layer.push(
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
    );
    layer.append(&mut menus);
}
