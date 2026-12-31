use super::{Change, Run, Thread, Turn, change::Decision, panel, previews};
use crate::{
    icons::{self, icon},
    settings::{self, t, tf},
    state::Ink,
    theme::{ink, kit},
    wet,
    widgets::{Button, keyboard_button},
};
use rune::{Color, El, ElementShader, LiveRegion, ShaderSpec, Transition, Tx, col, el, row, text};
use rune_kit::ButtonVariant;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Thinking,
    Reading,
    Drawing,
    Asking,
    Done,
    Stopped,
    Failed,
}

impl Step {
    fn label(self) -> &'static str {
        t(match self {
            Self::Thinking => "Thinking",
            Self::Reading => "Reading the design",
            Self::Drawing => "Drawing",
            Self::Asking => "Waiting for you",
            Self::Done => "Completed",
            Self::Stopped => "Stopped",
            Self::Failed => "Failed",
        })
    }

    fn motion(self) -> ([f32; 4], [f32; 4]) {
        match self {
            Self::Thinking => ([17., 0.09, 1., 1.5], [0.3, 1., 0., 0.]),
            Self::Reading => ([16., 0.05, 0.7, 1.4], [0., 1.1, 5., 0.]),
            Self::Drawing => ([12., 0.13, 1., 3.1], [1., 1.3, 0., 0.]),
            Self::Asking => ([19., 0.018, 0.55, 0.5], [0., 1.7, 0., 1.]),
            Self::Done => ([12., 0.04, 0.3, 0.], [0., 1., 0., 0.]),
            Self::Stopped | Self::Failed => ([14., 0.02, 0.1, 0.3], [0., 0., 0., 0.]),
        }
    }

    fn ongoing(self) -> bool {
        matches!(
            self,
            Self::Thinking | Self::Reading | Self::Drawing | Self::Asking
        )
    }
}

pub(super) fn waiting(thread: &Thread) -> Option<&Change> {
    thread
        .turns
        .last()?
        .changes
        .iter()
        .find(|c| matches!(c.decision, Decision::Pending))
}

fn step(thread: &Thread, turn: &Turn) -> Option<Step> {
    if thread.restored {
        return None;
    }
    if waiting(thread).is_some() {
        return Some(Step::Asking);
    }
    Some(match thread.run {
        Run::New => return None,
        Run::Ready(_) if thread.error.is_some() => Step::Failed,
        Run::Ready(_) => Step::Done,
        Run::Stopped => Step::Stopped,
        Run::Failed => Step::Failed,
        Run::Sending(_)
            if !thread.live.is_empty()
                || !turn.live_edits.is_empty()
                || !turn.recovery.revisions.is_empty() =>
        {
            Step::Drawing
        }
        Run::Sending(_) => match turn.activity.last_tool() {
            Some("execute" | "apply" | "undo" | "redo" | "paste") => Step::Drawing,
            Some(
                "inspect" | "capture" | "lint" | "get_node" | "get_state" | "get_document"
                | "get_changes",
            ) => Step::Reading,
            _ if turn.recovery.inspected => Step::Reading,
            _ => Step::Thinking,
        },
    })
}

pub(super) fn status(thread: &Thread) -> Option<&'static str> {
    let step = step(thread, thread.turns.last()?)?;
    step.ongoing().then(|| step.label())
}

pub(super) struct Notice {
    turn: u64,
    step: Step,
    until: Option<f64>,
    since: f64,
    delayed: u8,
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    if ink().wet.is_none() || s.at_home {
        return s.chat.signal.take().is_some();
    }
    let Some((thread, turn, next)) = s.chat.threads.first().and_then(|thread| {
        let turn = thread.turns.last()?;
        Some((thread, turn, step(thread, turn)?))
    }) else {
        return s.chat.signal.take().is_some();
    };
    let current = s.chat.signal.as_ref().filter(|n| n.turn == turn.id);
    if let Some(notice) = current.filter(|n| n.step == next) {
        if next == Step::Thinking {
            let elapsed = now - notice.since;
            let delayed = if elapsed >= 60. {
                2
            } else if elapsed >= 20. {
                1
            } else {
                0
            };
            if delayed < 2 {
                tx.wake_at(notice.since + if delayed == 0 { 20. } else { 60. });
            }
            if notice.delayed != delayed {
                s.chat.signal.as_mut().unwrap().delayed = delayed;
                return true;
            }
        }
        if let Some(until) = notice.until {
            if now >= until {
                s.chat.signal = None;
                return true;
            }
            tx.wake_at(until);
        }
        return false;
    }
    // A completed conversation opened from Home is history, not a new reply.
    if !next.ongoing() && current.is_none() {
        return s.chat.signal.take().is_some();
    }
    let until = match next {
        Step::Done => Some(now + if turn.plan.is_some() { 8.5 } else { 6.5 }),
        Step::Stopped | Step::Failed => Some(now + 2.6),
        _ => None,
    };
    if let Some(deadline) = until {
        tx.wake_at(deadline);
    }
    if matches!(
        next,
        Step::Thinking | Step::Asking | Step::Done | Step::Stopped | Step::Failed
    ) {
        tx.announce(
            tf("{0}, {1}", &[&thread.name, next.label()]),
            LiveRegion::Polite,
        );
    }
    s.chat.signal = Some(Notice {
        turn: turn.id,
        step: next,
        until,
        since: now,
        delayed: 0,
    });
    true
}

fn identity(pair: [Color; 2]) -> Step {
    match ink().wet {
        Some(wet) if pair == wet.claude => Step::Thinking,
        Some(wet) if pair == wet.codex => Step::Drawing,
        _ => Step::Done,
    }
}

pub fn agent_drop(pair: [Color; 2], size: f32) -> El {
    mark(pair, size, identity(pair))
}

pub fn agent_drop_at(pair: [Color; 2], size: f32, sea: &rune::Live<[f32; 4]>) -> El {
    paint(pair, size, identity(pair), Some(sea))
}

pub(super) fn turn_drop(thread: &Thread, turn: &Turn, pair: [Color; 2]) -> El {
    let active = thread.turns.last().is_some_and(|last| last.id == turn.id);
    let phase = active
        .then(|| step(thread, turn))
        .flatten()
        .unwrap_or(Step::Done);
    mark(pair, 22., phase)
}

fn mark(pair: [Color; 2], size: f32, step: Step) -> El {
    paint(pair, size, step, None)
}

fn paint([from, to]: [Color; 2], size: f32, step: Step, sea: Option<&rune::Live<[f32; 4]>>) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("drop.wgsl")));
    let (motion, mut detail) = step.motion();
    let mut shader = ElementShader::new(spec.clone());
    if settings::reduced_motion() || !step.ongoing() {
        detail[3] = 0.;
        shader = shader.uniform_vec4([0.; 4]);
    } else if let Some(sea) = sea {
        shader = shader.live_vec4(sea);
    } else {
        shader = shader.live_vec4(&wet::sea_clock());
    }
    el().size(size, size).shrink_by(0.).inert().shader(
        shader
            .uniform_color(from)
            .uniform_color(to)
            .uniform_vec4(motion)
            .uniform_vec4(detail)
            .uniform_vec4([if sea.is_some() { 1. } else { 0. }, 0., 0., 0.]),
    )
}

pub fn access_tank(
    key: String,
    [a, b]: [Color; 2],
    level: usize,
    allowed: usize,
    [w, h]: [f32; 2],
) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("access.wgsl")));
    let step = w + 6.;
    let start = (level - 1) as f32 * step;
    let goal = match allowed {
        0 => -12.,
        3 => step * 3.,
        n => step * n as f32 - 3.,
    };
    let [front, speed, phase, _] = wet::permission_front(key, goal);
    let wave = if settings::reduced_motion() {
        0.
    } else {
        (speed.abs() * 0.035).min(15.)
    };
    let shader = ElementShader::new(spec.clone())
        .uniform_vec4([front - start, wave, phase, level as f32])
        .uniform_color(a)
        .uniform_color(b)
        .uniform_color(kit().c.bg_base)
        .uniform_color(kit().c.text_base);
    el().size(w, h).shrink_by(0.).inert().shader(shader)
}

fn action(s: &Ink, thread: &Thread, turn: &Turn, step: Step) -> Option<El> {
    let k = &*kit();
    if let Some(change) = waiting(thread) {
        let id = change.proposal.id.clone();
        return Some(
            Button::new(t("Review"))
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut Ink, tx: &mut Tx| previews::review(s, &id, tx))
                .build(k)
                .key("chat/status-review"),
        );
    }
    if thread.sending() {
        return Some(panel::stop_button(thread, false).key("chat/status-stop"));
    }
    if step == Step::Done {
        let [rev] = turn.live_edits.as_slice() else {
            return None;
        };
        let rev = *rev;
        if s.history.iter().any(|e| e.revision == rev && !e.undone) {
            return Some(
                Button::new(t("Undo"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut Ink| s.undo(Some(rev)))
                    .build(k)
                    .key("chat/status-undo"),
            );
        }
    }
    None
}

pub(super) fn view(s: &Ink, thread: &Thread) -> Option<El> {
    let wet = ink().wet?;
    let turn = thread.turns.last()?;
    let phase = step(thread, turn)?;
    if !phase.ongoing()
        && !s
            .chat
            .signal
            .as_ref()
            .is_some_and(|n| n.turn == turn.id && n.step == phase)
    {
        return None;
    }
    let k = &*kit();
    let actor = turn.actor(s);
    let pair = actor
        .pair
        .unwrap_or_else(|| wet.agent(&thread.provider.name));
    let image = match phase {
        Step::Done => row()
            .size(32., 32.)
            .center()
            .child(icon(&icons::CHECK, 18.).color(pair[1])),
        Step::Stopped | Step::Failed => mark([k.c.text_muted; 2], 32., phase),
        _ => mark(pair, 32., phase),
    };
    let summary = turn
        .follow_ups
        .last()
        .map_or(&turn.prompt, |message| &message.prompt)
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_else(|| t("Attached files"));
    let label = if thread.stopping() {
        t("Stopping…").to_owned()
    } else if phase == Step::Thinking {
        match s
            .chat
            .signal
            .as_ref()
            .filter(|n| n.turn == turn.id)
            .map(|n| n.delayed)
        {
            Some(2) => t("No answer yet"),
            Some(1) => t("Still thinking"),
            _ => phase.label(),
        }
        .to_owned()
    } else if phase == Step::Done {
        let reply = turn.reply.trim().lines().next_back().unwrap_or_default();
        if reply.is_empty() {
            phase.label().to_owned()
        } else {
            panel::short_label(reply, 28)
        }
    } else {
        phase.label().to_owned()
    };
    let mut prompt = row()
        .w_full()
        .h(34.)
        .items_center()
        .child(el().grow(1.))
        .child(
            text(summary)
                .font(k.ty.body)
                .max_w(210.)
                .truncate()
                .help_when_truncated(summary)
                .px(13.)
                .py(8.)
                .fill(k.c.layer_02),
        );
    if !settings::reduced_motion() {
        let rise = rune::Curve::tween(0.2, rune::Easing::cubic(0.2, 1., 0.3, 1.));
        prompt = prompt
            .transition(Transition::offset(0., 14.).combined(Transition::opacity()))
            .transition_motion(rise, rise);
    }
    let status = keyboard_button(k.interactive(row().grow(1.).min_w(0.).items_center().gap(4.)))
        .role("button")
        .label(tf("{0}, {1}", &[actor.name, &label]))
        .help(t("Show the conversation"))
        .key("chat/status")
        .on_press(super::open)
        .child(image)
        .child(text(label).font(k.ty.ui).min_w(0.).shrink().truncate());
    Some(
        col()
            .key("chat/working")
            .w_full()
            .h(118.)
            .shrink_by(0.)
            .pl(12.)
            .pr(10.)
            .child(prompt.pr(4.))
            .child(
                row()
                    .w_full()
                    .h(72.)
                    .items_center()
                    .gap(6.)
                    .child(status)
                    .children(action(s, thread, turn, phase)),
            ),
    )
}
