//! Repeats recorded tests and says where they stop working.

use super::{run::Hand, *};
use ink_model::{Doing, Ending, Recorded, Recording};
use std::time::Instant;

/// Why a test ended wrong although every step worked.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Miss {
    /// It ended on another screen.
    Screen { wanted: String, got: String },
    /// A value is not what it was.
    Value {
        value: String,
        wanted: Scalar,
        got: Option<Scalar>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Verdict {
    /// The frame it starts from.
    pub start: String,
    pub name: String,
    pub passed: bool,
    /// The place of the step that failed, from 0. Without one, a problem kept it from starting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub miss: Option<Miss>,
}

/// Repeats one test.
pub fn replay(
    document: &Document,
    scene: &Scene,
    start: &str,
    name: &str,
    recording: &Recording,
) -> Verdict {
    let verdict = replay_until(document, scene, start, name, recording, None);
    verdict.expect("only an end stops a test")
}

/// `replay`, or nothing when `end` comes before the last step.
pub fn replay_until(
    document: &Document,
    scene: &Scene,
    start: &str,
    name: &str,
    recording: &Recording,
    end: Option<Instant>,
) -> Option<Verdict> {
    let mut verdict = Verdict {
        start: start.into(),
        name: name.into(),
        passed: false,
        step: None,
        problem: None,
        miss: None,
    };
    let mut hand = match open(document, scene, start) {
        Ok(hand) => hand,
        Err(problem) => {
            verdict.problem = Some(problem);
            return Some(verdict);
        }
    };
    for (index, step) in recording.steps.iter().enumerate() {
        if end.is_some_and(|end| Instant::now() >= end) {
            return None;
        }
        if let Some(problem) = repeat(&mut hand, step) {
            verdict.step = Some(index);
            verdict.problem = Some(problem);
            return Some(verdict);
        }
    }
    verdict.miss = missed(&hand, &recording.ends);
    verdict.passed = verdict.miss.is_none();
    Some(verdict)
}

/// Repeats every test in a document.
pub fn replay_all(document: &Document, scene: &Scene) -> Vec<Verdict> {
    let tests = recorded(document).into_iter();
    let verdicts = tests.map(|(start, name, test)| replay(document, scene, start, &name, &test));
    verdicts.collect()
}

/// Every test in a document with the frame it starts from and its name, in page order and then by
/// name.
pub fn recorded(document: &Document) -> Vec<(&str, String, Recording)> {
    let roots = document.roots.iter().filter_map(|id| {
        let node = document.nodes.get(id)?;
        node.own_tests().map(|_| (id, node))
    });
    let mut tested: Vec<_> = roots.collect();
    let page = |id: &str| document.pages.iter().position(|page| page.id == id);
    tested.sort_by_key(|(_, node)| page(&node.page_id));
    let tests = tested.into_iter().flat_map(|(id, node)| {
        let recordings = node.own_recordings().into_iter();
        recordings.map(|(name, recording)| (id.as_str(), name, recording))
    });
    tests.collect()
}

fn open<'a>(document: &'a Document, scene: &'a Scene, start: &str) -> Result<Hand<'a>, Problem> {
    if !shows(scene, start) {
        let hidden = scene.get(start).is_some_and(|item| !item.visible);
        let to = start.into();
        return Err(if hidden {
            Problem::HiddenScreen { to }
        } else {
            Problem::MissingScreen { to }
        });
    }
    Hand::new(document, scene, start).map_err(|reason| Problem::CannotShow { reason })
}

fn input(step: &Recorded) -> Option<Input> {
    let to = || step.to.clone();
    Some(match step.doing {
        Doing::Click => Input::Click(to()?),
        Doing::Hover => Input::Hover(to()?),
        Doing::Leave => Input::Leave,
        Doing::Press => Input::Press(to()?),
        Doing::Release => Input::Release,
        Doing::Drag => Input::Drag {
            layer: to()?,
            by: step.by?,
        },
        Doing::Outside => Input::Outside,
        Doing::Fill => Input::Fill {
            layer: to()?,
            text: step.text.clone()?,
        },
        Doing::Key => Input::Key(step.key.clone()?),
        Doing::Wait => Input::Wait(step.ms?),
        Doing::Back => Input::Back,
    })
}

/// Does one recorded step, and gives what went wrong.
fn repeat(hand: &mut Hand, step: &Recorded) -> Option<Problem> {
    let Some(input) = input(step) else {
        return Some(Problem::NewerInk);
    };
    let problem = hand.does(&input).problem?;
    match (&problem, &step.to) {
        // Recordings leave scrolling out. A layer can also wait under a bar that stays in place.
        (Problem::NeedsScroll { .. } | Problem::Covered { .. }, Some(to)) => {
            if hand.does(&Input::Scroll(to.clone())).problem.is_some() {
                return Some(problem);
            }
            hand.does(&input).problem
        }
        // As in the player, where Escape closes what is on top unless the design uses it.
        (Problem::NoInteraction, _) if step.key.as_deref() == Some("Escape") => {
            let closed = hand.act(|session, _| {
                let step = session.dismiss();
                step.unwrap_or_else(|| Step::failed(Problem::NoInteraction))
            });
            closed.problem
        }
        _ => Some(problem),
    }
}

/// What is not as it was after the last step.
fn missed(hand: &Hand, ends: &Ending) -> Option<Miss> {
    let screen = hand.session.screen();
    if screen != ends.to {
        return Some(Miss::Screen {
            wanted: ends.to.clone(),
            got: screen.into(),
        });
    }
    ends.values.iter().find_map(|(name, wanted)| {
        let got = hand.view.value(hand.document, screen, name);
        let got = got.map(|(_, value)| value);
        (got.as_ref() != Some(wanted)).then(|| Miss::Value {
            value: name.clone(),
            wanted: wanted.clone(),
            got,
        })
    })
}

/// How a test went, in one line for people.
pub fn words(verdict: &Verdict, document: &Document) -> String {
    let Verdict { start, name, .. } = verdict;
    if let Some(problem) = &verdict.problem {
        let node = document.nodes.get(start);
        let test = node.and_then(|node| node.own_recordings().remove(name));
        let step = verdict.step.zip(test);
        let step = step.and_then(|(at, test)| test.steps.into_iter().nth(at));
        let reason = reason(problem, step.as_ref(), document);
        return match verdict.step {
            Some(at) => format!("{name} failed at step {}: {reason}", at + 1),
            None => format!("{name} can’t start: {reason}"),
        };
    }
    match &verdict.miss {
        Some(Miss::Screen { wanted, got }) => format!(
            "{name} ended on {} instead of {}",
            called(document, got),
            called(document, wanted)
        ),
        Some(Miss::Value {
            value,
            wanted,
            got: Some(got),
        }) => format!(
            "{name} ended with {value} as {} instead of {}",
            quoted(got),
            quoted(wanted)
        ),
        Some(Miss::Value {
            value, got: None, ..
        }) => format!("{name} ended without the value {value}"),
        None if verdict.passed => format!("{name} passed"),
        None => format!("{name} failed"),
    }
}

fn reason(problem: &Problem, step: Option<&Recorded>, document: &Document) -> String {
    let to = step.and_then(|step| step.to.as_deref());
    let layer = to.map_or_else(|| "the layer".into(), |to| called(document, to));
    let named = |id: &str| called(document, id);
    match problem {
        Problem::Elsewhere if to.is_some_and(|to| document.nested(to).is_err()) => {
            "a layer it uses was deleted".into()
        }
        Problem::Elsewhere => format!("{layer} is not on this screen"),
        Problem::Hidden => format!("{layer} is hidden"),
        Problem::OutOfView => format!("{layer} is out of view"),
        Problem::NeedsScroll { frame } => {
            format!("{layer} is out of view in {}", named(frame))
        }
        Problem::NothingToScroll => "nothing scrolls here".into(),
        Problem::NothingOpen if step.is_some_and(|step| step.doing == Doing::Outside) => {
            "nothing is open that a click outside closes".into()
        }
        Problem::NothingOpen => "nothing is open to close".into(),
        Problem::AlreadyShown { to } => format!("{} is already on the screen", named(to)),
        Problem::NoValue { value } => format!("there is no value {value} here"),
        Problem::NoInput => format!("{layer} takes no typing"),
        Problem::Covered { by, name } if name.is_empty() => {
            format!("{layer} is covered by {}", named(by))
        }
        Problem::Covered { name, .. } => format!("{layer} is covered by {name}"),
        Problem::NoInteraction => match step {
            Some(Recorded { key: Some(key), .. }) => format!("the key {key} does nothing here"),
            Some(Recorded {
                doing: Doing::Release,
                ..
            }) => "nothing is held down".into(),
            _ => format!("{layer} does nothing"),
        },
        Problem::NothingBefore => "there is no earlier screen".into(),
        Problem::MissingScreen { to } if document.nodes.contains_key(to) => {
            format!("{} can’t be shown as a screen", named(to))
        }
        Problem::MissingScreen { .. } => "the screen it leads to was deleted".into(),
        Problem::HiddenScreen { to } => format!("the screen {} is hidden", named(to)),
        Problem::NoVariant { to } => format!("{layer} can’t change to {}", named(to)),
        Problem::Restless => "the screen keeps changing by itself".into(),
        Problem::CannotShow { .. } => "the screen can’t be laid out".into(),
        Problem::NewerInk => "it needs a newer Ink".into(),
    }
}

/// What people call a layer.
fn called(document: &Document, id: &str) -> String {
    let name = document.nested(id).map(|node| node.name);
    match name {
        Ok(name) if !name.trim().is_empty() => name,
        Ok(_) => "a layer without a name".into(),
        Err(_) => "a deleted layer".into(),
    }
}

fn quoted(value: &Scalar) -> String {
    match value {
        Scalar::Text(text) if text.is_empty() => "empty".into(),
        Scalar::Text(text) => format!("“{text}”"),
        value => value.shown(),
    }
}
