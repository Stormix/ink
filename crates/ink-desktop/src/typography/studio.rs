//! Font Studio keeps the design and its preview separate until Apply.

pub(super) mod matching;
mod preview;
mod view;

use std::sync::Arc;

use ink_model::{Batch, Document};
use ink_scene::text::Family;
use matching::{Choice, Profile, Query, Role};
use preview::{Preview, Target};
use rune::{TextEdit, Tx};
use uuid::Uuid;

use super::{parts, picker};
use crate::{
    extensions,
    settings::t,
    state::{HUMAN, Ink},
};

pub(super) use view::panel;

#[derive(Default)]
pub(super) struct State {
    session: Option<Session>,
    search: TextEdit,
}

struct Session {
    id: Uuid,
    tab: u64,
    document: Arc<Document>,
    page: String,
    selection: Vec<String>,
    words: Option<parts::Part>,
    targets: Arc<[Target]>,
    catalog: Option<Arc<[Family]>>,
    profiles: Option<Vec<Profile>>,
    role: Option<Role>,
    similar: bool,
    rows: Vec<Choice>,
    cursor: usize,
    hover: Option<usize>,
    drawing: bool,
    shown: Option<Proof>,
}

struct Proof {
    choice: Choice,
    batch: Batch,
    bound: usize,
    shared: usize,
    preview: Result<Preview, String>,
}

fn state(s: &mut Ink) -> &mut State {
    &mut s.ext.typography.studio
}

fn session(s: &Ink) -> Option<&Session> {
    s.ext.typography.studio.session.as_ref()
}

fn editable(s: &Ink) -> bool {
    !s.at_home
        && s.writing.is_none()
        && !crate::motion::autokey::is_armed(s)
        && crate::prototype::posing::current(s).is_none()
}

impl Session {
    fn both_roles(&self) -> bool {
        self.targets
            .iter()
            .any(|target| target.role != self.targets[0].role)
    }

    fn current(&self, s: &Ink) -> bool {
        self.tab == s.tab_id
            && self.page == s.page_id
            && self.selection == s.selection
            && Arc::ptr_eq(&self.document, s.full())
            && self.document.revision == s.revision()
            && self.document.revision == s.owner.revision()
            && extensions::fonts_open(s)
            && editable(s)
            && self.words == parts::current(s)
            && self.catalog.as_ref().is_none_or(|expected| {
                picker::catalog(s).is_some_and(|(_, actual)| Arc::ptr_eq(expected, &actual))
            })
    }

    fn family(&self, role: Role) -> &str {
        self.targets
            .iter()
            .find(|target| target.role == role)
            .map_or("", |target| target.family.as_str())
    }

    fn choice(&self) -> Option<&Choice> {
        self.rows.get(self.hover.unwrap_or(self.cursor))
    }

    fn proof(&self) -> Option<&Proof> {
        self.shown
            .as_ref()
            .filter(|proof| self.choice() == Some(&proof.choice))
    }

    fn ready(&self) -> bool {
        self.proof()
            .is_some_and(|proof| proof.preview.is_ok() && !proof.batch.commands.is_empty())
            && self.hover.is_none_or(|hover| hover == self.cursor)
    }
}

pub fn open(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    if !editable(s) {
        s.say(
            t("Open Font Studio on the base design"),
            t("Leave the prototype state or turn off automatic keys."),
        );
        return;
    }
    let words = parts::current(s);
    let targets = preview::targets(
        &s.committed().scene,
        &s.selection,
        words.as_ref().map(|w| w.range.clone()),
    );
    let Some(first) = targets.first() else {
        s.say(
            t("Select text or a frame"),
            t("Font Studio needs visible, unlocked text."),
        );
        return;
    };
    let role = targets
        .iter()
        .all(|target| target.role == first.role)
        .then_some(first.role);
    let session = Session {
        id: Uuid::new_v4(),
        tab: s.tab_id,
        document: s.full().clone(),
        page: s.page_id.clone(),
        selection: s.selection.clone(),
        words,
        targets: targets.into(),
        catalog: None,
        profiles: None,
        role,
        similar: false,
        rows: vec![],
        cursor: 0,
        hover: None,
        drawing: false,
        shown: None,
    };
    extensions::open_fonts(s);
    *state(s) = State {
        session: Some(session),
        search: TextEdit::new(""),
    };
    tx.scroll_to_instant("tools/Document fonts", 0., 0.);
    tx.focus("studio/search", false);
    picker::read(s);
    poll(s);
}

fn close(s: &mut Ink, tx: &mut Tx) {
    *state(s) = State::default();
    extensions::close_drawer(s);
    tx.blur();
}

pub(super) fn poll(s: &mut Ink) -> bool {
    let Some(active) = session(s) else {
        return false;
    };
    if !active.current(s) {
        *state(s) = State::default();
        if extensions::fonts_open(s) {
            s.say(
                t("Font preview closed"),
                t("The selection or design changed. Open Font Studio to compare again."),
            );
        }
        return true;
    }
    if active.catalog.is_some() {
        return false;
    }
    let Some((fonts, catalog)) = picker::catalog(s) else {
        return false;
    };
    let id = active.id;
    state(s).session.as_mut().unwrap().catalog = Some(catalog.clone());
    s.link.run(
        move || matching::profiles(&fonts, &catalog),
        move |s, profiles, tx| {
            if !session(s).is_some_and(|active| active.id == id && active.current(s)) {
                return;
            }
            state(s).session.as_mut().unwrap().profiles = Some(profiles);
            rerank(s, tx);
        },
    );
    true
}

fn rerank(s: &mut Ink, tx: &mut Tx) {
    let State { session, search } = state(s);
    let Some(active) = session else {
        return;
    };
    let Some(profiles) = active.profiles.as_ref() else {
        return;
    };
    active.rows = Query {
        role: active.role,
        heading: active.family(Role::Heading),
        body: active.family(Role::Body),
        search: search.text.trim(),
        similar: active.similar,
    }
    .rank(profiles);
    active.cursor = 0;
    active.hover = None;
    tx.scroll_to_instant("studio/list", 0., 0.);
    draw(s);
}

// One render at a time. If the pointer moved, skip straight to its newest choice.
fn draw(s: &mut Ink) {
    let Some(active) = session(s) else {
        return;
    };
    if active.drawing || active.proof().is_some() || !active.current(s) {
        return;
    }
    let Some(choice) = active.choice().cloned() else {
        return;
    };
    let Some(profiles) = active.profiles.as_ref() else {
        return;
    };
    let before = s.committed().scene.clone();
    let targets = active.targets.clone();
    let changes = preview::changes(
        &before,
        &targets,
        |role| Some(profiles[choice.for_role(role)?].name.clone()),
        |id, fields| s.set(id, fields),
    );
    let id = active.id;
    let page = active.page.clone();
    let document = active.document.clone();
    let selection = active.selection.clone();
    let batch = Batch {
        author: HUMAN.into(),
        request_id: Uuid::new_v4().to_string(),
        base_revision: document.revision,
        label: "Apply fonts".into(),
        commands: changes.commands,
    };
    state(s).session.as_mut().unwrap().drawing = true;
    s.link.run(
        move || {
            let preview = preview::render(
                document,
                &page,
                &before,
                &selection,
                &targets,
                batch.clone(),
            );
            Proof {
                choice,
                batch,
                shared: changes.shared,
                bound: changes.bound,
                preview,
            }
        },
        move |s, result, _| {
            if !session(s).is_some_and(|active| active.id == id && active.current(s)) {
                return;
            }
            let active = state(s).session.as_mut().unwrap();
            active.drawing = false;
            if active.choice() == Some(&result.choice) {
                active.shown = Some(result);
            }
            draw(s);
        },
    );
}

fn apply(s: &mut Ink, tx: &mut Tx, request: &str) {
    let Some(active) = session(s) else {
        return;
    };
    let Some(proof) = active.proof() else {
        return;
    };
    if !active.ready() || !active.current(s) || proof.batch.request_id != request {
        return;
    }
    let batch = proof.batch.clone();
    close(s, tx);
    s.commit_exact(batch.base_revision, &batch.label, batch.commands);
}
