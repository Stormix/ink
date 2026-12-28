//! Starts a chat draft that writes or repairs the shader of the selected layer.

use ink_model::{Shader, Source};
use rune::El;

use super::{
    paints::{button, note, shader_note},
    shaders::Target,
    stack::Stack,
};
use crate::{chat, settings::tf, state::Ink};

/// Counts from the back, the layer's own fill, stroke or shadow included, as the skill explains.
fn place(target: Target) -> String {
    match target {
        Target::Paint(spot) => {
            let stack = match spot.stack {
                Stack::Fill => "fill",
                Stack::Stroke => "stroke paint",
            };
            format!("{stack} {}", spot.index + 1)
        }
        Target::Effect(index) => format!("effect {}", index + 1),
    }
}

fn reason(fault: &ink_scene::ShaderFault) -> String {
    match fault.line {
        Some(line) => tf("Line {0}: {1}", &[&line.to_string(), &fault.message]),
        None => fault.message.clone(),
    }
}

fn write(s: &mut Ink, target: Target, tx: &mut rune::Tx) {
    s.finish_drafts();
    let [id] = s.selection.as_slice() else {
        return;
    };
    let id = id.clone();
    let Some(Source::Shader { shader }) = target.source(s.committed(), &id) else {
        return;
    };
    let place = place(target);
    let ask = match ink_scene::check_shader(&shader) {
        Err(fault) => format!(
            "Fix the shader in {place} of the tagged layer. {}. ",
            reason(&fault)
        ),
        Ok(_) => format!("Write a shader for {place} of the tagged layer that looks like this: "),
    };
    chat::draft_with_skill(s, &id, "ink-shader", &ask, tx);
}

/// The button, and what is wrong when the shader cannot be previewed.
pub fn rows(s: &Ink, target: Target, shader: &Shader) -> Vec<El> {
    let fault = ink_scene::check_shader(shader).err();
    let mut rows = vec![];
    if s.selection.len() == 1 {
        let label = if fault.is_some() {
            "Fix in Chat…"
        } else {
            "Write in Chat…"
        };
        rows.push(button(
            format!("shader-chat/{target:?}"),
            label,
            move |s, tx| write(s, target, tx),
        ));
    }
    if let Some(fault) = fault {
        rows.push(shader_note(shader));
        rows.push(note(&reason(&fault)));
    }
    rows
}
