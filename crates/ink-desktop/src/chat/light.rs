use super::{
    Thread,
    ask::{self, Typing},
};
use crate::{settings, state::Ink, theme};
use rune::{Color, El, Spring, Tx, el};

pub(super) fn typed(s: &mut Ink, _: &mut Tx) {
    s.chat.typing = Typing::Changed(s.chat.active().id);
}

pub fn dry(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let updated = super::signal::poll(s, now, tx);
    let typing = &mut s.chat.typing;
    let was_wet = !matches!(typing, Typing::Idle);
    if let Some(until) = typing.poll(now) {
        tx.wake_at(until);
        updated
    } else {
        updated || was_wet
    }
}

pub(super) fn view(s: &Ink, thread: &Thread, width: f32) -> El {
    if let Some(wet) = theme::ink().wet {
        let pair = thread
            .actor(s)
            .pair
            .unwrap_or_else(|| wet.agent(&thread.provider.name));
        let waits = !thread.sending() && super::signal::waiting(thread).is_some();
        crate::wet::waits(waits);
        if let Some(surface) = crate::wet::sea_in(
            pair,
            thread.sending() || waits,
            thread.draft.focused || thread.dictation.is_some() || s.chat.dropping,
            thread.draft.text.chars().count(),
        ) {
            return surface;
        }
    }
    let dark = theme::is_dark();
    let blue = Color::srgb(0x0a2bff);
    let sky = Color::srgb(0x4f97ff);
    let center = if dark { Color::srgb(0x8fbcff) } else { blue };
    let session = thread.actor(s).pair;
    let [start, end] = session.unwrap_or([blue, center]);
    let typing = s.chat.dropping
        || thread.dictation.is_some()
        || (thread.has_draft() && s.chat.typing.active(thread.id));
    let working = thread.sending() && !typing && session.is_some();
    let reduced = settings::reduced_motion();
    let (leave, enter) = ask::travel(reduced, working, width);
    let user = Spring::from_stiffness_damping(200., 26., 1.);
    let agent = Spring::from_stiffness_damping(120., 22., 1.);
    let band = |key: &'static str,
                [a, b, c]: [Color; 3],
                glow: Color,
                spring: Spring,
                x,
                opacity,
                agent_light: bool| {
        let alphas = if dark {
            [128., 74., 32., 9., 0.]
        } else {
            [102., 58., 24., 7., 0.]
        };
        let blue_stops: [_; 5] =
            std::array::from_fn(|i| (i as f32 * 0.25, glow.alpha(alphas[i] / 255.)));
        let session_stops = [
            (0., start.alpha(82. / 255.)),
            (0.35, end.alpha(35. / 255.)),
            (1., start.alpha(0.)),
        ];
        let stops = if agent_light {
            &session_stops[..]
        } else {
            &blue_stops[..]
        };
        let line = [
            (0., a.alpha(0.)),
            (0.25, a),
            (if agent_light { 0.6 } else { 0.5 }, b),
            (if agent_light { 0.85 } else { 0.75 }, c),
            (1., c.alpha(0.)),
        ];
        el().key(key)
            .absolute(0., 0.)
            .size(width, 64.)
            .animated_changes()
            .offset(x, 0.)
            .offset_motion(spring)
            .opacity(opacity)
            .opacity_motion(spring)
            .child(
                el().absolute(0., 0.)
                    .size(width, 64.)
                    .opacity(if agent_light || typing { 1. } else { 0.45 })
                    .opacity_motion(spring)
                    .radial_gradient([0.5, 0.], [width / 2., 64.], stops),
            )
            .child(
                el().absolute(0., 0.)
                    .size(width, 1.)
                    .linear_gradient(std::f32::consts::FRAC_PI_2, line),
            )
    };
    el().key("chat/light")
        .absolute(0., 0.)
        .size(width, 64.)
        .clip_soft(0.)
        .child(band(
            "ink",
            [blue, center, blue],
            if dark { blue } else { sky },
            user,
            leave,
            if working { 0. } else { 1. },
            false,
        ))
        .child(band(
            "agent",
            [start, start, end],
            start,
            agent,
            enter,
            if working { 1. } else { 0. },
            true,
        ))
}
