use crate::widgets::Button;
use ink_owner::{Starter, explain};
use rune::{El, Image, ImageCache, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize};

use crate::{
    files::{self, Found, Loaded},
    icons,
    icons::icon,
    settings::{self, Panel, t, tf},
    state::Ink,
    tabs,
    theme::{ink, kit, space},
    widgets::mini,
};

pub(super) struct Cover {
    starter: Starter,
    standard: Image,
    large: Image,
}

pub(super) type Gallery = [Cover; Starter::ALL.len()];

pub(super) fn covers(images: &ImageCache) -> Gallery {
    Starter::ALL.map(|starter| {
        let (standard, large): (&[u8], &[u8]) = match starter {
            Starter::Player => (
                include_bytes!("../../assets/starters/player-1x.png"),
                include_bytes!("../../assets/starters/player.png"),
            ),
            Starter::Booking => (
                include_bytes!("../../assets/starters/booking-1x.png"),
                include_bytes!("../../assets/starters/booking.png"),
            ),
            Starter::Night => (
                include_bytes!("../../assets/starters/night-1x.png"),
                include_bytes!("../../assets/starters/night.png"),
            ),
            Starter::Cabin => (
                include_bytes!("../../assets/starters/cabin-1x.png"),
                include_bytes!("../../assets/starters/cabin.png"),
            ),
        };
        Cover {
            starter,
            standard: images.load(standard),
            large: images.load(large),
        }
    })
}

fn open(s: &mut Ink, starter: Starter, name: &'static str) {
    let library = s.library.clone();
    files::bring_in(
        s,
        name.into(),
        None,
        t("A new design couldn’t be created").into(),
        move || {
            let document = starter.copy().map_err(|error| explain(&error))?;
            let owner = files::create(&library, document)?;
            Ok(Found::New(Loaded {
                owner,
                notes: vec![],
            }))
        },
        move |s, tab| {
            tabs::with(s, tab, |s| {
                if starter == Starter::Player && s.full().nodes.contains_key("cover") {
                    s.select(vec!["cover".into()]);
                } else if let Some(frame) = starter.target(s.full()).map(str::to_owned) {
                    s.reveal_layer(&frame);
                }
            });
        },
    );
}

fn entry(starter: Starter, preview: &Image, width: f32) -> El {
    let k = &*kit();
    let (key, name) = match starter {
        Starter::Player => ("home-sample", t("Player")),
        Starter::Booking => ("home-booking", t("Somna Booking")),
        Starter::Night => ("home-night", t("Somna Night")),
        Starter::Cabin => ("home-cabin", t("Somna Cabin")),
    };
    k.interactive(
        col()
            .key(key)
            .w(width)
            .radius(k.radius.xl)
            .role("button")
            .label(name)
            .help(tf("Open a new draft of {0}", &[starter.version()]))
            .focusable(true)
            .press_on_return()
            .focus_ring(2., 2., k.c.border_focus),
    )
    .on_press(move |s: &mut Ink| open(s, starter, name))
    .child(
        el().size(width, width / 2.)
            .clip_corners([k.radius.xl, k.radius.xl, 0., 0.])
            .pixels(preview.pixels())
            .a11y_hidden(),
    )
    .child(
        row()
            .w_full()
            .h(34.)
            .pr(8.)
            .items_center()
            .child(
                text(name)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.icon_muted)),
    )
}

pub(super) fn view(covers: &Gallery, width: f32, scale: f32, dismiss: bool) -> El {
    let k = &*kit();
    let columns = 2;
    let cell = (width - (columns - 1) as f32 * space::EDGE) / columns as f32;
    let header = row()
        .w_full()
        .gap(space::LABEL)
        .items_center()
        .child(
            text(t("Start from a copy"))
                .font(ink().panel_title)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
        .child(
            Button::new(t("Connect an agent"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut Ink, tx: &mut Tx| settings::open(s, Panel::Connect, tx))
                .build(k)
                .key("home-connect")
                .px(space::FIELD)
                .w(144.),
        )
        .children(dismiss.then(|| {
            mini("home-dismiss".into(), &icons::CLOSE, "Dismiss", |s, _| {
                s.home.dismissed = true
            })
            .size(28., 28.)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., -2., k.c.border_focus)
        }));
    col()
        .key("home-intro")
        .fill(ink().canvas)
        .w_full()
        .gap(20.)
        .child(header)
        .child(
            col()
                .w_full()
                .gap(space::EDGE)
                .children(covers.chunks(columns).map(|line| {
                    row()
                        .w_full()
                        .gap(space::EDGE)
                        .children(line.iter().map(|cover| {
                            let image = if cell * scale <= 264. {
                                &cover.standard
                            } else {
                                &cover.large
                            };
                            entry(cover.starter, image, cell)
                        }))
                })),
        )
}
