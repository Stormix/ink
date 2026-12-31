//! Exporting a shader as code, from its own settings or the command palette. Its design is
//! `design/Effect code.ink`.

use std::cell::RefCell;

use crate::widgets::Button;
use ink_model::Shader;
use ink_scene::{
    EffectList, EffectSource, EffectTarget, check_shader, effect_code, effect_places,
    effect_problems,
};
use rune::{El, FileDialogOptions, Tx};
use rune_kit::{ButtonVariant, ControlSize};

use super::{Job, Report, clean, finish, note, with_ending, write_new};
use crate::{
    settings::{ready, t},
    state::Ink,
    theme::kit,
    widgets::CONTROL,
};

/// The inspector shows a few shaders at most, and draws them often.
const REMEMBERED: usize = 16;
const FAILED: &str = "The effect couldn’t be exported";

#[derive(Default)]
pub struct State {
    known: RefCell<Vec<(Shader, Option<Vec<String>>)>>,
}

/// What keeps a shader from being exported, worked out again only when the shader changes.
/// `None` for one that can’t run at all.
fn problems(s: &Ink, shader: &Shader) -> Option<Vec<String>> {
    let mut known = s.ext.exports.effect.known.borrow_mut();
    if let Some((_, problems)) = known.iter().find(|(known, _)| known == shader) {
        return problems.clone();
    }
    let runs = check_shader(shader).is_ok();
    let problems = runs.then(|| effect_problems(shader));
    if known.len() == REMEMBERED {
        known.remove(0);
    }
    known.push((shader.clone(), problems.clone()));
    problems
}

pub fn can_export(s: &Ink) -> ready::Ready {
    ready::selection(s)?;
    let shown = s
        .single()
        .and_then(|id| s.committed().item(id))
        .is_some_and(|item| effect_places(&item.node).iter().any(|place| place.visible));
    if !shown {
        return Err("Select one layer with a shader");
    }
    Ok(())
}

/// Asks for a new file and writes one shader of the selected layer to it. Without a place this
/// is the one in front.
pub fn export(s: &mut Ink, wanted: Option<(EffectList, usize)>, tx: &mut Tx) {
    if let Err(reason) = can_export(s)
        && wanted.is_none()
    {
        return s.say(t(reason), "");
    }
    let Some(job) = Job::new(s) else { return };
    let source = job.ids.first().and_then(|id| {
        let item = job.scene.get(id)?;
        let places = effect_places(&item.node);
        let place = match wanted {
            Some(wanted) => places
                .iter()
                .find(|place| (place.list, place.number) == wanted),
            None => places.iter().rev().find(|place| place.visible),
        };
        Some(EffectSource::of(item, place?))
    });
    let Some(source) = source else {
        return s.say(t("Select one layer with a shader"), "");
    };
    let problems = problems(s, &source.shader).unwrap_or_else(|| effect_problems(&source.shader));
    if !problems.is_empty() {
        return s.fail(t(FAILED), problems.join(" "));
    }
    let dialog = FileDialogOptions {
        title: t("Export effect code").into(),
        file_name: Some(format!("{}.zip", clean(&source.name))),
        filters: vec![(t("Zip archive").into(), vec!["zip".into()])],
        ..FileDialogOptions::default()
    };
    tx.save_file(dialog, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ending(path, &["zip"]),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        s.link.run(
            move || {
                let code = effect_code(&source, &EffectTarget::ALL)
                    .map_err(|problems| problems.join(" "))?;
                write_new(&path, &code.zip())?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                Ok((name.into_owned(), job.report(code.warnings)))
            },
            |s, result: Result<(String, Report), String>, _| match result {
                Ok((name, report)) => finish(s, t("Exported").into(), &name, report),
                Err(error) => s.fail(t(FAILED), error),
            },
        );
    });
}

/// The button in the settings of a shader, with where the code runs or what is in the way.
pub fn rows(s: &Ink, place: (EffectList, usize), shader: &Shader) -> Vec<El> {
    if s.selection.len() != 1 {
        return Vec::new();
    }
    // The settings already say why a shader that can’t run is broken.
    let Some(problems) = problems(s, shader) else {
        return Vec::new();
    };
    let blocked = !problems.is_empty();
    let button = Button::new(t("Export code…"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .disabled(blocked)
        .on_press(move |s: &mut Ink, tx: &mut Tx| export(s, Some(place), tx))
        .build(&kit())
        .key(format!("export-effect/{}/{}", place.0.id(), place.1))
        .h(CONTROL)
        .w_full();
    let mut rows = vec![button];
    if blocked {
        rows.push(note(t("This effect can’t be exported as code yet.")));
        rows.extend(problems.iter().map(|problem| note(problem)));
    } else {
        rows.push(note(t("For web, React Native, SwiftUI and Android.")));
    }
    rows
}
