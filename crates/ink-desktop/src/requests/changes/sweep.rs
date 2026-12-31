use super::Review;
use crate::{settings, state::Ink, theme, wet};
use ink_model::Rect;
use rune::{Color, El, ElementShader, Live, ShaderSpec, Tx, el};
use std::sync::OnceLock;

const DURATION: f64 = 0.76;

pub(crate) struct Sweep {
    document: String,
    page: String,
    revision: u64,
    area: Rect,
    colors: [Color; 2],
    motion: wet::Spring,
    started: f64,
    at: f64,
    front: Live<[f32; 4]>,
}

impl Sweep {
    pub(super) fn new(review: &Review, area: Rect, revision: u64, tx: &mut Tx) -> Option<Self> {
        let ink = theme::ink().wet?;
        if settings::reduced_motion() {
            return None;
        }
        let from = if review.new_frames() {
            1.
        } else {
            wet::split_goal(review.key())
        };
        let started = tx.clock();
        tx.wake_at(started);
        let mut motion = wet::Spring::new(from, [26., 9.]);
        motion.goal = -60. / 480.;
        Some(Self {
            document: review.source.id.clone(),
            page: review.page.clone(),
            revision,
            area,
            colors: ink.agent(&review.author),
            motion,
            started,
            at: started,
            front: Live::new([from, 0., 0., 0.]),
        })
    }

    fn visible(&self, s: &Ink) -> bool {
        !s.at_home
            && s.page_id == self.page
            && s.full().id == self.document
            && s.revision() == self.revision
            && super::active(s).is_none()
            && theme::ink().wet.is_some()
            && !settings::reduced_motion()
    }
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some(sweep) = &s.review_sweep else {
        return false;
    };
    let t = ((now - sweep.started) / DURATION).clamp(0., 1.) as f32;
    if t >= 1. || !sweep.visible(s) {
        s.review_sweep = None;
        return true;
    }
    let Some(sweep) = &mut s.review_sweep else {
        return false;
    };
    sweep.motion.step((now - sweep.at).max(0.) as f32, 0.001);
    sweep.at = now;
    sweep
        .front
        .snap([sweep.motion.at, t, sweep.motion.speed.abs(), 0.]);
    tx.wake_at(now);
    false
}

pub(crate) fn sweep(s: &Ink) -> Option<El> {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let sweep = s.review_sweep.as_ref().filter(|sweep| sweep.visible(s))?;
    let [x, y, w, h] = s.view.rect(sweep.area);
    let [from, to] = sweep.colors;
    Some(
        el().key("changes/accepted")
            .absolute(x, y)
            .size(w, h)
            .inert()
            .shader(
                ElementShader::new(
                    SPEC.get_or_init(|| ShaderSpec::new(include_str!("sweep.wgsl"))),
                )
                .live_vec4(&sweep.front)
                .uniform_color(from)
                .uniform_color(to),
            ),
    )
}
