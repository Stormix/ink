//! One explicit run, off the UI thread, committed as one undo step.

use std::path::Path;

use ink_model::{Batch, Point};
use ink_script::{Header, MAX_SOURCE, Request};

use super::{Place, form};
use crate::{
    settings::t,
    state::{HUMAN, Ink},
};

struct Ran {
    source: String,
    header: Header,
    logs: Vec<String>,
    selection: Option<Vec<String>>,
    edits: usize,
}

struct Failed {
    message: String,
    logs: Vec<String>,
}

impl Failed {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            logs: vec![],
        }
    }
}

impl From<ink_script::ScriptError> for Failed {
    fn from(error: ink_script::ScriptError) -> Self {
        Self {
            message: error.to_string(),
            logs: error.logs,
        }
    }
}

pub fn read(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if size.len() > MAX_SOURCE as u64 {
        return Err("A script can be up to 256 KiB".into());
    }
    std::fs::read_to_string(path).map_err(|error| error.to_string())
}

pub fn start(s: &mut Ink, place: Place) {
    if s.ext.scripts.running || !s.finish_drafts() {
        return;
    }
    let middle = s.view.to_world(s.view.size.map(|side| side / 2.));
    let occupied = s.committed().scene.extent();
    let state = &mut s.ext.scripts;
    let Some(form) = state.form_mut(place) else {
        return;
    };
    if !form.commit_all() {
        return;
    }
    form.error = None;
    form.logs.clear();
    let (name, source, path) = (form.name.clone(), form.source.clone(), form.path.clone());
    let (values, header) = (form.values.clone(), form.header.clone());
    let target = form.target.as_ref().map(|(id, _)| id.clone());
    state.running = true;

    let (owner, page, tab) = (s.owner.clone(), s.page_id.clone(), s.tab_id);
    let selection = s.selection.clone();
    let drawn_on = page.clone();
    s.link.run(
        move || -> Result<Ran, Failed> {
            let (source, header) = match path {
                Some(path) => {
                    let source = read(&path).map_err(Failed::new)?;
                    let header = Header::parse(&source)?;
                    (source, header)
                }
                None => (source, header),
            };
            let document = owner.snapshot().document;
            let mut request = Request::new(&document, &page, &source);
            request.name.clone_from(&name);
            request.inputs = form::accepted(&header, &values);
            request.selection = selection;
            request.target = target;
            let mut at = Point {
                x: (middle.x - header.size[0] / 2.).round(),
                y: (middle.y - header.size[1] / 2.).round(),
            };
            if let Some(area) = occupied
                && request.target.is_none()
                && at.x < area.x + area.width
                && at.x + header.size[0] > area.x
                && at.y < area.y + area.height
                && at.y + header.size[1] > area.y
            {
                at.x = (area.x + area.width + 40.).ceil();
                at.y = area.y.round();
            }
            request.at = Some(at);
            let output = ink_script::run(request)?;
            let edits = output.commands.len();
            if edits > 0 {
                let batch = Batch {
                    author: HUMAN.into(),
                    request_id: uuid::Uuid::new_v4().to_string(),
                    base_revision: document.revision,
                    label: name,
                    commands: output.commands,
                };
                owner.apply_on(&page, batch).map_err(|failure| Failed {
                    message: failure.message,
                    logs: output.logs.clone(),
                })?;
            }
            Ok(Ran {
                source,
                header,
                logs: output.logs,
                selection: output.selection,
                edits,
            })
        },
        move |s, result, _| {
            // The edit is in its own document either way. This tab may show another one by now.
            if s.ext.scripts.tab != tab || s.tab_id != tab {
                return;
            }
            s.ext.scripts.running = false;
            let Some(form) = s.ext.scripts.form_mut(place) else {
                return;
            };
            match result {
                Ok(ran) => {
                    if form.path.is_some() && form.source != ran.source {
                        form.renew(ran.source, ran.header);
                    }
                    form.logs = ran.logs;
                    if ran.edits == 0 && form.logs.is_empty() {
                        form.logs.push(t("The script made no changes.").into());
                    }
                    if let Some(ids) = ran.selection.filter(|_| s.page_id == drawn_on) {
                        s.ext.scripts.reveal = place == Place::Panel && !ids.is_empty();
                        s.select(ids);
                    }
                }
                Err(failed) => {
                    form.error = Some(failed.message);
                    form.logs = failed.logs;
                }
            }
        },
    );
}
