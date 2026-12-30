//! Presenting: one slide at a time over the whole screen.

use ink_scene::deck::{Picture, Slide};
use rune::{Cursor, Drag, El, Icon, Key, KeyEvent, Phase, Pixels, Tx, col, el, row, text};

use super::{ACTUAL, FIT, NEXT, PREVIOUS, thumbs};
use crate::{
    chat::place,
    settings::{t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::{bar, keyboard_button, tool_button},
};

/// Seconds the controls stay after the pointer rests.
const LINGER: f64 = 2.5;
/// How far a press may slip and still count as a click.
const SLIP: f32 = 4.;
/// Points an arrow key moves a slide that is larger than the screen.
const PAN: f32 = 80.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Zoom {
    #[default]
    Fit,
    /// One document unit per point, as at 100% on the canvas.
    Actual,
}

/// What a drawn slide was made from.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    id: String,
    revision: u64,
    /// Pixels per document unit.
    scale: f32,
}

#[derive(Default)]
pub struct Show {
    slides: Vec<String>,
    at: usize,
    zoom: Zoom,
    /// How far the slide is moved from the middle of the screen.
    pan: [f32; 2],
    /// `pan` when a drag began.
    held: [f32; 2],
    size: [f32; 2],
    display: f32,
    /// The slide on screen and its neighbours, so stepping is immediate.
    drawn: Vec<(Source, Pixels)>,
    failed: Vec<(Source, String)>,
    busy: bool,
    /// A slide number being typed.
    typed: String,
    controls: bool,
    /// The pointer moved since the last frame.
    stirred: bool,
    until: f64,
    pointer: [f32; 2],
    /// The window was full screen before, and stays so afterwards.
    was_full: bool,
}

impl Show {
    fn id(&self) -> &str {
        &self.slides[self.at]
    }

    fn go(&mut self, to: usize) {
        let to = to.min(self.slides.len() - 1);
        if to != self.at {
            self.at = to;
            self.pan = [0.; 2];
        }
    }

    fn step(&mut self, by: isize) {
        self.go(self.at.saturating_add_signed(by));
    }

    /// Points per document unit.
    fn ratio(&self, [width, height]: [f32; 2]) -> f32 {
        match self.zoom {
            Zoom::Fit => {
                let room = place::show_room(self.size);
                (room.w / width).min(room.h / height).max(0.)
            }
            Zoom::Actual => 1.,
        }
    }

    /// How far a slide can move each way before its edge comes into view.
    fn slack(&self, slide: [f32; 2]) -> [f32; 2] {
        let ratio = self.ratio(slide);
        [0, 1].map(|axis| ((slide[axis] * ratio - self.size[axis]) / 2.).max(0.))
    }

    fn pan_to(&mut self, pan: [f32; 2], slide: [f32; 2]) {
        let slack = self.slack(slide);
        self.pan = [0, 1].map(|axis| pan[axis].clamp(-slack[axis], slack[axis]));
    }

    /// Where a slide goes on screen, on whole pixels so it stays sharp.
    fn place(&self, slide: [f32; 2]) -> [f32; 4] {
        let ratio = self.ratio(slide);
        let snap = |value: f32| (value * self.display).round() / self.display;
        let [width, height] = slide.map(|side| snap(side * ratio));
        let center = match self.zoom {
            Zoom::Fit => {
                let room = place::show_room(self.size);
                room.y + room.h / 2.
            }
            Zoom::Actual => self.size[1] / 2.,
        };
        [
            snap((self.size[0] - width) / 2. + self.pan[0]),
            snap(center - height / 2. + self.pan[1]),
            width,
            height,
        ]
    }
}

fn size(s: &Ink, id: &str) -> Option<[f32; 2]> {
    let slide = s.ext.slides.deck.as_ref()?.get(id)?;
    Some(slide.size)
}

pub fn start(s: &mut Ink, from: Option<String>, tx: &mut Tx) {
    if s.ext.slides.show.is_some() || !s.finish_drafts() {
        return;
    }
    s.cancel_preview();
    super::refresh(s);
    let state = &s.ext.slides;
    let slides = state.deck.as_ref().map_or(vec![], |deck| deck.visible());
    if slides.is_empty() {
        s.say("No slides to present", "Draw a frame, or show a hidden one");
        return;
    }
    let was_full = state.full_screen.get();
    let at = from.and_then(|from| slides.iter().position(|id| *id == from));
    s.ext.slides.show = Some(Show {
        slides,
        at: at.unwrap_or(0),
        display: tx.scale(),
        stirred: true,
        was_full,
        ..Show::default()
    });
    s.open = None;
    tx.blur();
    if !was_full {
        tx.set_full_screen(true);
    }
}

pub fn stop(s: &mut Ink, tx: &mut Tx) {
    if s.ext.slides.show.take().is_some_and(|show| !show.was_full) {
        tx.set_full_screen(false);
    }
}

pub fn poll(s: &mut Ink, refreshed: bool, now: f64, tx: &mut Tx) -> bool {
    if s.ext.slides.show.is_none() {
        return false;
    }
    // Closing the window can ask a question, which the show would cover.
    if s.confirm.is_some() {
        stop(s, tx);
        return true;
    }
    let mut changed = false;
    if refreshed {
        let state = &mut s.ext.slides;
        let slides = state.deck.as_ref().map_or(vec![], |deck| deck.visible());
        if slides.is_empty() {
            stop(s, tx);
            s.say("The show ended", "Every slide was removed or hidden");
            return true;
        }
        if let Some(show) = &mut state.show {
            let at = slides.iter().position(|id| id == show.id());
            show.at = at.unwrap_or(show.at.min(slides.len() - 1));
            show.slides = slides;
            show.failed.clear();
            changed = true;
        }
    }
    let Some(show) = &mut s.ext.slides.show else {
        return changed;
    };
    show.display = tx.scale();
    if std::mem::take(&mut show.stirred) {
        show.until = now + LINGER;
        changed |= !show.controls;
        show.controls = true;
    }
    // A half-typed number stays visible.
    let focused = tx.focused().is_some_and(|key| key.starts_with("show-"));
    if show.controls && show.typed.is_empty() && !focused {
        if now >= show.until {
            show.controls = false;
            changed = true;
        } else {
            tx.wake_at(show.until);
        }
    }
    draw(s);
    changed
}

/// Draws the slide on screen first, then its neighbours.
fn draw(s: &mut Ink) {
    let state = &mut s.ext.slides;
    let (Some(show), Some(deck)) = (&mut state.show, &state.deck) else {
        return;
    };
    if show.busy || show.size.iter().any(|side| *side <= 0.) {
        return;
    }
    let near: Vec<&String> = [Some(show.at), Some(show.at + 1), show.at.checked_sub(1)]
        .into_iter()
        .flatten()
        .filter_map(|at| show.slides.get(at))
        .collect();
    let next = near.iter().find_map(|id| {
        let source = Source {
            id: id.to_string(),
            revision: deck.document.revision,
            scale: show.ratio(deck.get(id)?.size) * show.display,
        };
        let done = show.drawn.iter().any(|(drawn, _)| *drawn == source)
            || show.failed.iter().any(|(failed, _)| *failed == source);
        (!done).then_some(source)
    });
    let kept: Vec<String> = near.into_iter().cloned().collect();
    show.drawn.retain(|(source, _)| kept.contains(&source.id));
    let Some(source) = next else { return };
    show.busy = true;
    let tab = state.tab;
    let (document, scene) = (deck.document.clone(), deck.scene.clone());
    s.link.run(
        move || {
            let picture = Slide::new(&scene, &source.id)
                .and_then(|slide| slide.picture(&document, source.scale));
            (source, picture)
        },
        move |s, (source, picture), _| {
            let state = &mut s.ext.slides;
            let Some(show) = state.show.as_mut().filter(|_| state.tab == tab) else {
                return;
            };
            show.busy = false;
            match picture {
                Ok(Picture {
                    width,
                    height,
                    rgba,
                }) => {
                    show.drawn.retain(|(drawn, _)| drawn.id != source.id);
                    let pixels = Pixels::from_shared(width, height, rgba);
                    show.drawn.push((source, pixels));
                }
                Err(error) => show.failed.push((source, error)),
            }
        },
    );
}

/// Every key goes to the show, except the ones Windows needs to close or switch away.
pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.key == Key::Tab {
        with(s, |show, _| show.stirred = true);
        return false;
    }
    if e.mods.alt || matches!(e.key, Key::Modifier { .. }) {
        return false;
    }
    if matches!(e.key, Key::Escape | Key::Function(5)) {
        stop(s, tx);
        return true;
    }
    if tx.focused().is_some_and(|key| key.starts_with("show-"))
        && (e.key == Key::Enter || matches!(&e.key, Key::Text(text) if text == " "))
    {
        return false;
    }
    let Some(show) = &s.ext.slides.show else {
        return false;
    };
    let slide = size(s, show.id()).unwrap_or_default();
    let tall = show.slack(slide)[1] > 0.;
    let Some(show) = &mut s.ext.slides.show else {
        return false;
    };
    let typed = std::mem::take(&mut show.typed);
    match &e.key {
        Key::Command('0') => set_zoom(show, Zoom::Actual),
        Key::Command('1') => set_zoom(show, Zoom::Fit),
        Key::Enter if !typed.is_empty() => {
            let number: usize = typed.parse().unwrap_or(1);
            show.go(number.saturating_sub(1));
        }
        Key::Up | Key::Down if tall => {
            let by = if e.key == Key::Up { PAN } else { -PAN };
            show.pan_to([show.pan[0], show.pan[1] + by], slide);
        }
        Key::Right | Key::Down | Key::PageDown | Key::Enter => show.step(1),
        Key::Left | Key::Up | Key::PageUp | Key::Backspace => show.step(-1),
        Key::Home => show.go(0),
        Key::End => show.go(usize::MAX),
        Key::Text(text) if !e.mods.cmd => match text.to_lowercase().as_str() {
            " " if e.mods.shift => show.step(-1),
            " " | "n" => show.step(1),
            "p" => show.step(-1),
            "z" => toggle_zoom(show),
            digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
                show.typed = typed;
                if show.typed.len() < 4 {
                    show.typed.push_str(digit);
                }
                show.stirred = true;
            }
            _ => {}
        },
        _ => {}
    }
    true
}

fn set_zoom(show: &mut Show, zoom: Zoom) {
    show.zoom = zoom;
    show.pan = [0.; 2];
}

fn toggle_zoom(show: &mut Show) {
    set_zoom(
        show,
        match show.zoom {
            Zoom::Fit => Zoom::Actual,
            Zoom::Actual => Zoom::Fit,
        },
    );
}

fn with(s: &mut Ink, change: impl FnOnce(&mut Show, [f32; 2])) {
    let Some(show) = &s.ext.slides.show else {
        return;
    };
    let slide = size(s, show.id()).unwrap_or_default();
    if let Some(show) = &mut s.ext.slides.show {
        change(show, slide);
    }
}

/// A click steps forward. A drag moves a slide that is larger than the screen.
fn drag(s: &mut Ink, d: &mut Drag, _: &mut Tx) {
    with(s, |show, slide| match d.phase {
        Phase::Down => show.held = show.pan,
        Phase::Up if d.cancelled() => show.pan = show.held,
        Phase::Up if d.dx.hypot(d.dy) < SLIP => {
            show.pan = show.held;
            show.step(1);
        }
        _ => show.pan_to([show.held[0] + d.dx, show.held[1] + d.dy], slide),
    });
}

pub fn view(s: &Ink) -> Option<El> {
    let k = &*kit();
    let show = s.ext.slides.show.as_ref()?;
    let id = show.id();
    let slide = s.ext.slides.deck.as_ref()?.get(id)?;
    let count = show.slides.len();
    let pans = show.slack(slide.size).iter().any(|slack| *slack > 0.);
    let cursor = match (show.controls, pans) {
        (false, _) => Cursor::Hidden,
        (true, true) => Cursor::Grab,
        (true, false) => Cursor::Default,
    };
    let mut stage = el()
        .key("show")
        .w_full()
        .h_full()
        .fill(ink().canvas)
        .clip_soft(0.)
        .instant_changes()
        .cursor(cursor)
        .role("application")
        .label(tf(
            "Slide {0} of {1}: {2}",
            &[&(show.at + 1).to_string(), &count.to_string(), &slide.name],
        ))
        .on_layout(|s: &mut Ink, [_, _, width, height]| {
            with(s, |show, slide| {
                show.size = [width, height];
                show.pan_to(show.pan, slide);
            });
        })
        .on_drag(drag)
        .on_secondary_press(|s: &mut Ink, _, _| with(s, |show, _| show.step(-1)))
        .on_pointer_move_local(|s: &mut Ink, e, _| {
            with(s, |show, _| {
                // Entering full screen reports the pointer once without it having moved.
                let away = (e.x - show.pointer[0]).hypot(e.y - show.pointer[1]);
                let known = show.pointer != [0.; 2];
                show.pointer = [e.x, e.y];
                show.stirred |= known && away > 1.;
            });
        })
        .on_wheel(|s: &mut Ink, e, _| {
            with(s, |show, slide| {
                show.pan_to([show.pan[0] - e.dx, show.pan[1] - e.dy], slide);
            });
            true
        });

    if show.size[0] > 0. {
        let [x, y, width, height] = show.place(slide.size);
        let mut paper = el()
            .key("slide")
            .absolute(x, y)
            .size(width, height)
            .pixel_snap(false)
            .fill(k.c.white);
        let drawn = show.drawn.iter().find(|(source, _)| source.id == id);
        // The thumbnail stands in until the slide is drawn.
        if let Some(pixels) = drawn.map(|(_, pixels)| pixels).or(thumbs::of(s, id)) {
            paper = paper.pixels(pixels);
        }
        stage = stage.child(paper);
    }
    if let Some((_, error)) = show.failed.iter().find(|(source, _)| source.id == id) {
        stage = stage.child(
            col().key("failed").w_full().h_full().center().child(
                text(tf("This slide couldn’t be drawn. {0}", &[error]))
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
        );
    }
    if show.controls || !show.typed.is_empty() {
        stage = stage.child(controls(show, count));
    }
    Some(
        stage.child(
            el().key("show-drag")
                .pin(Some(0.), Some(0.), Some(s.place().caption.w), None)
                .h(20.)
                .hit()
                .window_drag_thresholded(),
        ),
    )
}

fn button(
    key: &'static str,
    glyph: &'static Icon,
    label: &str,
    keys: &str,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    tool_button(key, glyph, label, &[keys.to_owned()], false, press)
        .size(34., 32.)
        .help_above()
}

fn controls(show: &Show, count: usize) -> El {
    let k = &*kit();
    let counter = if show.typed.is_empty() {
        tf(
            "{0} of {1}",
            &[&(show.at + 1).to_string(), &count.to_string()],
        )
    } else {
        tf("Go to {0}", &[&show.typed])
    };
    let (glyph, label) = match show.zoom {
        Zoom::Fit => (&ACTUAL, "Actual size"),
        Zoom::Actual => (&FIT, "Fit to screen"),
    };
    let width = (counter.chars().count() as f32 * 8.).max(60.);
    let bounds = place::show_controls(show.size, 192. + width);
    let end = keyboard_button(
        k.interactive(
            row()
                .key("show-end")
                .size(79., 26.)
                .center()
                .fill(k.c.bg_button_neutral)
                .role("button")
                .label(t("End show"))
                .help(t("End show"))
                .help_keys(["Esc"])
                .help_above()
                .on_press(stop)
                .child(
                    text(t("End show"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                ),
        ),
    );
    let controls = bar("show-controls")
        .size(bounds.w, bounds.h)
        .gap(0.)
        .px(0.)
        .role("toolbar")
        .label(t("Slide show"))
        .child(button(
            "show-previous",
            &PREVIOUS,
            "Previous slide",
            "←",
            |s, _| with(s, |show, _| show.step(-1)),
        ))
        .child(
            row()
                .w(width)
                .center()
                .child(text(counter).font(k.ty.mono).color(k.c.text_base)),
        )
        .child(button("show-next", &NEXT, "Next slide", "→", |s, _| {
            with(s, |show, _| show.step(1))
        }))
        .child(el().w(1.).h(16.).ml(2.).mr(3.).fill(k.c.border_base))
        .child(button("show-zoom", glyph, label, "Z", |s, _| {
            with(s, |show, _| toggle_zoom(show))
        }))
        .child(end.ml(2.));
    row()
        .key("show-bottom")
        .absolute(bounds.x, bounds.y)
        .size(bounds.w, bounds.h)
        .child(controls)
}
