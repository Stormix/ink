//! A single wave crosses the work area on navigation. It never owns input or the outgoing document.

use std::sync::OnceLock;

use rune::{El, ElementShader, Live, ShaderSpec, Tx, el};

use crate::{state::Ink, theme::ink, wet::Spring};

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Editor(u64),
    Settings,
}

#[derive(Default)]
pub(super) struct Wash {
    screen: Option<Screen>,
    wave: Option<Wave>,
}

struct Wave {
    lead: Spring,
    trail: Spring,
    live: Live<[f32; 4]>,
    previous: f64,
    started: f64,
    right: bool,
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let screen = match super::showing(s) {
        Some(super::Panel::Settings(_)) => Screen::Settings,
        _ if s.at_home => Screen::Home,
        _ => Screen::Editor(s.tab_id),
    };
    let disabled = ink().wet.is_none() || super::reduced_motion() || crate::onboarding::is_open(s);
    let wash = &mut s.ext.settings.wash;
    if disabled {
        wash.screen = None;
        return wash.wave.take().is_some();
    }
    let changed = wash
        .screen
        .replace(screen)
        .is_some_and(|last| last != screen);
    if changed {
        let spring = |pull| Spring {
            goal: 1.,
            ..Spring::new(0., pull)
        };
        wash.wave = Some(Wave {
            lead: spring([330., 34.]),
            trail: spring([150., 23.]),
            live: Live::new([0.; 4]),
            previous: now,
            started: now,
            right: !matches!(screen, Screen::Editor(_)),
        });
    }
    let Some(wave) = &mut wash.wave else {
        return false;
    };
    let dt = (now - wave.previous).clamp(0., 0.034) as f32;
    wave.previous = now;
    let moving = wave.lead.step(dt, 0.001) | wave.trail.step(dt, 0.001);
    if !moving || wave.trail.at >= 1. {
        wash.wave = None;
        return true;
    }
    wave.live.snap([
        wave.lead.at,
        wave.trail.at,
        (now - wave.started) as f32,
        f32::from(wave.right),
    ]);
    tx.wake_at(now);
    changed
}

pub(super) fn view(s: &Ink) -> Option<El> {
    let wave = s.ext.settings.wash.wave.as_ref()?;
    let colors = ink().wet?;
    let (left, right) = match s.ext.settings.wash.screen? {
        Screen::Editor(_) => {
            let place = s.place();
            (place.left_width, s.view.size[0] - place.right)
        }
        _ => (0., 0.),
    };
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("../wet/workspace.wgsl")));
    Some(
        el().key("workspace-wash")
            .inert()
            .pin(Some(left), Some(0.), Some(right), Some(0.))
            .shader(
                ElementShader::new(spec)
                    .live_vec4(&wave.live)
                    .uniform_color(colors.deep)
                    .uniform_color(colors.blue)
                    .uniform_color(colors.edge),
            ),
    )
}
