//! Keeps the design that a Figma file goes to, so that sending again updates it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};

use ink_model::{Document, Page};
use ink_owner::{Library, Place};
use ink_pen::figma::{
    full::{self, Given, Same},
    live::{self, Auto, Settled},
    merge::{self, Clash},
    outgoing::{self, FromInk, NEW, Offer, Scope},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{FIGMA, Refusal, refuse, review};
use crate::{
    files, interchange,
    link::Link,
    settings::{t, tf},
    state::Ink,
    tabs, typography,
};

/// How long the window has to open a design.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long the plugin waits for an edit here before it asks again.
const WATCH: Duration = Duration::from_secs(15);
/// An agent makes many edits in a row, and they go to Figma together.
const PAUSE: Duration = Duration::from_millis(300);
/// Nobody in Figma should wait longer than this for the first of them.
const LONGEST: Duration = Duration::from_secs(2);

/// Two syncs at once, or a sync and an answer, would each write over what the other remembers.
static MEMORY: Mutex<()> = Mutex::new(());

/// Counts the answers to questions. Choosing Ink's version changes nothing in the design, but
/// Figma can have it from then on.
static ANSWERS: AtomicU64 = AtomicU64::new(0);

/// The design that a Figma file goes to.
#[derive(Serialize, Deserialize)]
struct Linked {
    /// Its document ID.
    design: String,
    place: Option<Place>,
    /// Each page as Figma sent it last, without images. Comparing with it shows what changed on
    /// either side.
    pages: BTreeMap<String, Document>,
    /// What both sides changed and nobody chose yet, by page.
    clashes: BTreeMap<String, Vec<Clash>>,
    /// The pages that began in Ink.
    #[serde(default)]
    from_ink: BTreeMap<String, Born>,
}

/// What Ink remembers of a page that it gave to Figma.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Born {
    /// The frames that someone chose to send, or none for the whole page.
    only: Option<BTreeSet<String>>,
    /// The new layers of the last answer, until Figma says what it made of them.
    given: BTreeMap<String, Given>,
    same: Same,
}

fn broken<T>(error: impl std::fmt::Display) -> Result<T, Refusal> {
    Err((500, error.to_string()))
}

/// The plugin that a sync comes from.
pub struct Sender<'a> {
    pub link: &'a Arc<Link>,
    pub token: String,
}

/// Takes one sync into the design that the file went to before, or into a new one. The answer has
/// the edits from Ink for the plugin to make. It sends the page again once it has, and that time
/// says which ones Figma took.
pub fn receive(from: &Sender, body: &[u8]) -> Result<Value, Refusal> {
    let mut sent = live::import(body).map_err(|error| (422, error))?;
    let _memory = memory();
    let answers = ANSWERS.load(Ordering::Acquire);
    let known = find(&sent.file).or_else(broken)?;
    let linked = match &known {
        Some(path) => read(path).or_else(broken)?,
        None => None,
    };
    let is_live = sent.live.is_some();
    let tab = match &linked {
        Some(linked) if is_live => opened(from, &linked.design)?,
        Some(linked) => open(from, linked)?,
        None => None,
    };
    if is_live && tab.is_none() {
        return closed();
    }
    let file = sent.file.clone();
    let page = sent.document.pages[0].id.clone();
    let (layers, notes) = (sent.document.nodes.len(), sent.notes.clone());
    let is_update = tab.is_some();
    let is_settled = sent.settled.is_some();
    if is_settled && !is_update {
        return refuse(409, t("The design was closed. Sync again."));
    }
    let (mut linked, after, done) = match linked.zip(tab) {
        Some((mut linked, tab)) => {
            let before = linked.pages.remove(&page);
            let mut born = linked.from_ink.remove(&page).unwrap_or_default();
            full::restore(&mut sent.document, &sent.kept, before.as_ref(), &born.given);
            let after = merge::latest(before.as_ref(), &sent);
            let before = match (&sent.settled, before) {
                (Some(settled), Some(before)) => {
                    Some(outgoing::agree(&before, &after, &settled.done))
                }
                (_, before) => before,
            };
            if let Some(settled) = &sent.settled {
                let new = settled.done.iter().filter(|done| done.part == NEW);
                let new = new.map(|done| done.id.as_str());
                let same = full::pairs(&after, &born.given, new);
                born.same.extend(same);
                born.same.retain(|id, _| after.nodes.contains_key(id));
            }
            let update = Update {
                born: sent.is_from_ink.then(|| born.clone()),
                kept: sent.kept,
                before,
                after: after.clone(),
                open: linked.clashes.remove(&page).unwrap_or_default(),
                others: linked.clashes.clone(),
                notes: sent.notes,
                layers: sent.origins,
                is_whole: sent.order.is_none(),
                settled: sent.settled,
                live: sent.live,
            };
            let done = ask(from, move |s, reply| {
                reply(tabs::with(s, tab, |s| update.apply(s)));
            })?;
            let Some(done) = done.flatten() else {
                return refuse(409, t("The design was closed. Sync again."));
            };
            let mut done = done.map_err(|error| (409, error))?;
            if sent.is_from_ink {
                born.given = std::mem::take(&mut done.offer.given);
                linked.from_ink.insert(page.clone(), born);
            }
            (linked, after, done)
        }
        None => {
            let after = sent.document.clone();
            let (design, done) = create(from, sent)?;
            let linked = Linked {
                design,
                place: None,
                pages: BTreeMap::new(),
                clashes: BTreeMap::new(),
                from_ink: BTreeMap::new(),
            };
            (linked, after, done)
        }
    };
    linked.place = done.place;
    let after = Document {
        assets: BTreeMap::new(),
        ..after
    };
    linked.pages.insert(page.clone(), after);
    let questions = done.clashes.len();
    let design = linked.design.clone();
    linked.clashes.insert(page, done.clashes);
    write(&linked, &file, known.as_deref()).or_else(|error| {
        broken(tf(
            "Ink couldn’t remember what Figma sent, so it can’t compare the next one: {0}",
            &[&error.to_string()],
        ))
    })?;
    Ok(json!({
        "layers": layers, "notes": notes, "updated": is_update, "questions": questions,
        "changes": done.changes, "edits": done.offer.edits, "stays": done.offer.stays,
        "images": done.offer.images,
        "design": design, "before": done.before, "revision": done.revision,
        "answers": answers,
    }))
}

/// Gives a Figma file the page on screen, or the frames selected on it. Nothing goes there yet: from
/// now on the two belong together, and the next sync of that page brings everything.
pub fn give(from: &Sender, body: &[u8]) -> Result<Value, Refusal> {
    #[derive(Deserialize)]
    struct Request {
        #[serde(rename = "fileId")]
        file: String,
        /// Ink's IDs of the pages that are in the file.
        pages: Vec<String>,
    }
    let Ok(Request { file, pages }) = serde_json::from_slice(body) else {
        return refuse(400, "The request is incomplete");
    };
    if !live::is_file(&file) {
        return refuse(400, "The Figma plugin didn’t say which file this is");
    }
    let _memory = memory();
    let known = find(&file).or_else(broken)?;
    let linked = match &known {
        Some(path) => read(path).or_else(broken)?,
        None => None,
    };
    let shown = ask(from, |s, reply| reply(Shown::new(s)))?.flatten();
    let Some(shown) = shown else {
        return refuse(409, t("Open a design in Ink first"));
    };
    if shown.is_empty {
        return refuse(409, t("This page in Ink has no layers yet"));
    }
    let linked = match linked {
        Some(linked) if linked.design != shown.design => match name(from, &linked)? {
            Some(name) => {
                return refuse(
                    409,
                    &tf(
                        "This Figma file already goes with “{0}” in Ink. Open that design, or use another Figma file.",
                        &[&name],
                    ),
                );
            }
            None => None,
        },
        linked => linked,
    };
    let mut linked = linked.unwrap_or_else(|| Linked {
        design: shown.design.clone(),
        place: shown.place.clone(),
        pages: BTreeMap::new(),
        clashes: BTreeMap::new(),
        from_ink: BTreeMap::new(),
    });
    let Page { id, name } = shown.page;
    let is_there = pages.contains(&id) && linked.pages.contains_key(&id);
    if !is_there {
        // Someone may have deleted it in Figma, and wants it back.
        linked.from_ink.remove(&id);
        linked.clashes.remove(&id);
        let blank = Document {
            pages: vec![Page {
                id: id.clone(),
                name: name.clone(),
            }],
            ..Document::default()
        };
        linked.pages.insert(id.clone(), blank);
    }
    let born = linked.from_ink.entry(id.clone()).or_default();
    born.only = match (shown.chosen, born.only.take()) {
        (None, _) => None,
        // The others are in Figma already and stay there.
        (Some(_), None) if is_there => None,
        (Some(chosen), before) => Some(
            chosen
                .into_iter()
                .chain(before.into_iter().flatten())
                .collect(),
        ),
    };
    write(&linked, &file, known.as_deref()).or_else(broken)?;
    Ok(json!({ "page": id, "name": name, "isNew": !is_there }))
}

/// What someone in Ink is looking at.
struct Shown {
    design: String,
    place: Option<Place>,
    page: Page,
    is_empty: bool,
    /// The layers directly on the page that have something selected in them.
    chosen: Option<Vec<String>>,
}

impl Shown {
    fn new(s: &Ink) -> Option<Self> {
        if s.at_home {
            return None;
        }
        let document = s.full();
        let page = document
            .pages
            .iter()
            .find(|page| page.id == s.page_id)?
            .clone();
        let is_here = |id: &&String| {
            let node = document.nodes.get(*id);
            node.is_some_and(|node| node.page_id == page.id)
        };
        let roots: Vec<&String> = document.roots.iter().filter(is_here).collect();
        let holds = |id: &&&String| {
            let inside = merge::subtree(document, id);
            // What is in an instance has the instance's ID first.
            let own = |id: &String| id.split('/').next().is_some_and(|id| inside.contains(&id));
            s.selection.iter().any(own)
        };
        let chosen: Vec<String> = roots
            .iter()
            .filter(holds)
            .map(|id| (**id).clone())
            .collect();
        Some(Self {
            design: document.id.clone(),
            place: s.owner.status().place,
            is_empty: roots.is_empty(),
            chosen: (!chosen.is_empty()).then_some(chosen),
            page,
        })
    }
}

/// What a design is called, or nothing when it is gone.
fn name(from: &Sender, linked: &Linked) -> Result<Option<String>, Refusal> {
    let (design, place) = (linked.design.clone(), linked.place.clone());
    let found = ask(from, move |s, reply| {
        let open = tabs::with_design(s, &design).map(|tab| tabs::title(s, tab).to_owned());
        reply((open, s.library.clone().ok()));
    })?;
    let Some((open, library)) = found else {
        return Ok(None);
    };
    if open.is_some() {
        return Ok(open);
    }
    let Some((place, library)) = place.zip(library) else {
        return Ok(None);
    };
    let entries = library.entries().or_else(broken)?;
    let entry = entries.into_iter().find(|entry| entry.place == place);
    Ok(entry.map(|entry| entry.name))
}

/// What the window made of a sync.
struct Done {
    place: Option<Place>,
    clashes: Vec<Clash>,
    /// How many layers changed here.
    changes: usize,
    offer: Offer,
    /// The revisions of the design that this sync started from and ended with.
    before: u64,
    revision: u64,
}

struct Update {
    /// Only for a page that began in Ink.
    born: Option<Born>,
    kept: BTreeMap<String, String>,
    before: Option<Document>,
    after: Document,
    /// Questions about this page that nobody answered.
    open: Vec<Clash>,
    /// Questions about other pages.
    others: BTreeMap<String, Vec<Clash>>,
    notes: Vec<String>,
    /// Figma's IDs of the layers it sent, by Ink's.
    layers: BTreeMap<String, String>,
    is_whole: bool,
    /// What became of the edits from Ink.
    settled: Option<Settled>,
    live: Option<Auto>,
}

impl Update {
    /// Commits what changed in Figma as one edit, so it can be undone. It belongs to the person at
    /// this window when someone pressed the button, and to Figma when it came by itself.
    fn apply(self, s: &mut Ink) -> Result<Done, String> {
        if self.live.is_none() && !s.finish_drafts() {
            return Err(t("Finish the edit in Ink first").into());
        }
        let Self {
            born,
            kept,
            before,
            after,
            open,
            mut others,
            notes,
            layers,
            is_whole,
            settled,
            live,
        } = self;
        // A design that is not in front doesn't follow what agents do to it.
        if s.full().revision != s.owner.revision() {
            s.reload();
        }
        let here = s.full().clone();
        let plan = match before.as_ref().zip(born.as_ref()) {
            Some((before, born)) => {
                let here = full::alike(&here, before, &born.same);
                merge::plan(Some(before), &after, &here)?
            }
            None => merge::plan(before.as_ref(), &after, &here)?,
        };
        let changes = plan.count();
        let (commands, mut clashes) = (plan.commands, plan.clashes);
        let is_changed = !commands.is_empty();
        // These are about the design itself, also while a state or a keyframe is being edited.
        if is_changed && live.is_some() {
            s.commit_beside(FIGMA, here.revision, "Live edit", commands)?;
        } else if is_changed && !s.commit(here.revision, "Update from Figma", commands) {
            return Err(t("The design changed meanwhile. Sync again.").into());
        }
        if let Some(before) = &before {
            let is_new = |clash: &Clash| !clashes.iter().any(|new| new.is_about_same(clash));
            let still = |clash: &Clash| merge::is_open(clash, before, &after, s.full());
            let old: Vec<_> = open.into_iter().filter(|c| is_new(c) && still(c)).collect();
            clashes.extend(old);
        }

        let scope = Scope {
            layers: &layers,
            is_whole,
            from_ink: born.as_ref().map(|born| FromInk {
                same: &born.same,
                kept: &kept,
                only: born.only.as_ref(),
            }),
        };
        let mut offer = outgoing::offer(&after, s.full(), &scope, &clashes)?;
        let mut sent = 0;
        if let Some(settled) = settled {
            // Whatever is left was refused, or somebody changed it just now. The next sync has it.
            offer.edits.clear();
            offer.stays.extend(settled.failed);
            sent = settled.done.len();
        }

        let name = tabs::title(s, s.tab_id).to_owned();
        if live.is_none() {
            interchange::report(s, tf("Updated {0}", &[&name]), &notes);
        }
        if is_changed {
            typography::fetch_missing(s, s.tab_id, None, vec![]);
        }
        others.insert(after.pages[0].id.clone(), clashes.clone());
        let is_asking = review::has_new(s, &clashes);
        review::remember(s, &others);
        // A few frames say nothing about what the others keep here.
        if live != Some(Auto::Changed) {
            review::keep(s, &offer.stays);
        }
        // The plugin comes back with what became of the edits, which is the better time to say it.
        // A sync that came by itself only speaks up when there is something to choose.
        let has_news = if live.is_some() {
            is_asking
        } else {
            offer.edits.is_empty()
        };
        if has_news {
            review::say(s, &name, is_changed, sent);
        }
        Ok(Done {
            place: s.owner.status().place,
            clashes,
            changes,
            offer,
            before: here.revision,
            revision: s.full().revision,
        })
    }
}

fn create(from: &Sender, sent: live::Sent) -> Result<(String, Done), Refusal> {
    let made = ask(from, move |s, reply| {
        let name = sent.document.name.clone();
        interchange::show(s, &name, Ok((sent.document, sent.notes)), move |s, tab| {
            let made = tabs::with(s, tab, |s| {
                review::remember(s, &BTreeMap::new());
                review::keep(s, &[]);
                let place = s.owner.status().place;
                (s.full().id.clone(), place, s.full().revision)
            });
            if let Some(made) = made {
                reply(made);
            }
        });
    })?;
    let Some((design, place, revision)) = made else {
        return refuse(500, t("A new design couldn’t be created"));
    };
    let done = Done {
        place,
        clashes: vec![],
        changes: 0,
        offer: Offer::default(),
        before: revision,
        revision,
    };
    Ok((design, done))
}

/// Runs something on the window's thread and waits for the answer. `None` when nothing came of it.
/// Someone can disconnect the plugin at any time, so each step asks whether it may still go on.
fn ask<T: Send + 'static>(
    from: &Sender,
    work: impl FnOnce(&mut Ink, Box<dyn FnOnce(T) + Send>) + Send + 'static,
) -> Result<Option<T>, Refusal> {
    let (tx, rx) = channel();
    let token = from.token.clone();
    from.link.post(Box::new(move |s, _| {
        // Nobody waits any more after a while, so nobody may hear an answer.
        if !super::connected(s, &token) {
            tx.send(refuse(401, "Connect to Ink first")).ok();
            return;
        }
        let reply = move |answer| {
            tx.send(Ok(Some(answer))).ok();
        };
        work(s, Box::new(reply));
    }));
    match rx.recv_timeout(PATIENCE) {
        Ok(answer) => answer,
        Err(RecvTimeoutError::Disconnected) => Ok(None),
        Err(RecvTimeoutError::Timeout) => refuse(503, t("Ink is busy. Try again in a moment.")),
    }
}

/// The tab of a design that is open, which the person here may not be looking at.
fn opened(from: &Sender, design: &str) -> Result<Option<u64>, Refusal> {
    let design = design.to_owned();
    let found = ask(from, move |s, reply| reply(tabs::with_design(s, &design)))?;
    Ok(found.flatten())
}

fn closed<T>() -> Result<T, Refusal> {
    refuse(
        410,
        t("The design was closed in Ink. Sync again to open it."),
    )
}

/// Answers once a design is newer than the revision that the plugin knows, or someone answered a
/// question, or after a while without news.
pub fn wait(from: &Sender, body: &[u8]) -> Result<Value, Refusal> {
    #[derive(Deserialize)]
    struct Request {
        design: String,
        revision: u64,
        answers: u64,
    }
    let Ok(Request {
        design,
        revision,
        answers,
    }) = serde_json::from_slice(body)
    else {
        return refuse(400, "The request is incomplete");
    };
    let found = ask(from, move |s, reply| {
        let tab = tabs::with_design(s, &design);
        let owner = tab.and_then(|tab| tabs::owner_in(s, tab));
        // Listening comes first, so that no edit falls in between.
        reply(owner.map(|owner| (owner.subscribe(), owner.revision())));
    })?;
    let Some((edits, mut now)) = found.flatten() else {
        return closed();
    };
    let start = Instant::now();
    let answered = || ANSWERS.load(Ordering::Acquire);
    while now == revision && answered() == answers && start.elapsed() < WATCH {
        match edits.recv_timeout(PAUSE) {
            Ok(change) => now = change.revision,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return closed(),
        }
    }
    if now != revision {
        let first = Instant::now();
        while first.elapsed() < LONGEST
            && let Ok(change) = edits.recv_timeout(PAUSE)
        {
            now = change.revision;
        }
    }
    Ok(json!({ "revision": now, "answers": answered() }))
}

/// Brings the design to the front, from its file when it is closed. `None` when it is gone.
fn open(from: &Sender, linked: &Linked) -> Result<Option<u64>, Refusal> {
    let design = linked.design.clone();
    let found = ask(from, move |s, reply| {
        let tab = tabs::with_design(s, &design);
        let shown = tab.map(|tab| tabs::activate(s, tab).then_some(tab));
        reply((shown, s.library.clone().ok()));
    })?;
    let Some((shown, library)) = found else {
        return Ok(None);
    };
    match shown {
        Some(Some(tab)) => return Ok(Some(tab)),
        Some(None) => return refuse(409, t("Finish the edit in Ink first")),
        None => {}
    }
    let Some((place, library)) = linked.place.clone().zip(library) else {
        return Ok(None);
    };
    let entries = library.entries().or_else(broken)?;
    match entries.iter().find(|entry| entry.place == place) {
        // Its drive may only be disconnected, so a second copy would be a surprise.
        Some(entry) if entry.missing => {
            let message = t(
                "Ink can’t find “{0}”. Put its file back, or remove it from Home to start a new design.",
            );
            return refuse(409, &message.replace("{0}", &entry.name));
        }
        Some(_) => {}
        None => return Ok(None),
    }
    let design = linked.design.clone();
    let opened = ask(from, move |s, reply| {
        files::open_place(s, place, move |s, tab| {
            // Someone may have saved another design in its place.
            let is_same = tabs::with(s, tab, |s| s.full().id == design);
            reply(is_same.unwrap_or(false).then_some(tab));
        });
    })?;
    match opened {
        Some(tab) => Ok(tab),
        None => refuse(409, t("Ink couldn’t open the design. Ink says why.")),
    }
}

/// Follows a design to the file that it was saved in, so the next sync finds it there.
pub fn saved(s: &Ink) {
    let (design, place) = (s.full().id.clone(), s.owner.status().place);
    s.link.run(
        move || {
            change(&design, |linked| {
                let is_new = linked.place != place;
                linked.place = place;
                is_new
            })
        },
        |s, result, _| {
            if let Err(error) = result {
                s.fail(t("Figma may not find this design again"), error.to_string());
            }
        },
    );
}

/// Forgets the questions that someone answered.
pub fn answered(s: &Ink, answers: Vec<Clash>) {
    let design = s.full().id.clone();
    s.link.run(
        move || {
            change(&design, |linked| {
                for clashes in linked.clashes.values_mut() {
                    clashes.retain(|clash| !answers.iter().any(|a| a.is_about_same(clash)));
                }
                true
            })?;
            ANSWERS.fetch_add(1, Ordering::AcqRel);
            io::Result::Ok(())
        },
        |s, result, _| {
            if let Err(error) = result {
                s.fail(
                    t("Ink may ask about these changes again"),
                    error.to_string(),
                );
            }
        },
    );
}

// What is remembered, in one file for each Figma file. The name has the design's ID too, so that
// saving a design reads nothing unless it came from Figma.

fn memory() -> MutexGuard<'static, ()> {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn folder() -> io::Result<PathBuf> {
    let root = Library::default_root().map_err(io::Error::other)?;
    Ok(root.join("figma"))
}

fn paths() -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(folder()?) {
        Ok(entries) => entries.map(|entry| Ok(entry?.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(error) => Err(error),
    }
}

/// The Figma file and the design that a file here is about.
fn subject(path: &Path) -> Option<(&str, &str)> {
    path.file_name()?
        .to_str()?
        .strip_suffix(".json")?
        .split_once('.')
}

fn find(file: &str) -> io::Result<Option<PathBuf>> {
    let is_it = |path: &PathBuf| subject(path).is_some_and(|(own, _)| own == file);
    Ok(paths()?.into_iter().find(is_it))
}

/// `edit` says whether there is something new to remember.
fn change(design: &str, edit: impl FnOnce(&mut Linked) -> bool) -> io::Result<()> {
    let _memory = memory();
    let mut paths = paths()?.into_iter();
    let is_it = |path: &PathBuf| subject(path).is_some_and(|(_, own)| own == design);
    let Some(path) = paths.find(is_it) else {
        return Ok(());
    };
    let Some(mut linked) = read(&path)? else {
        return Ok(());
    };
    if edit(&mut linked) {
        replace(&path, &linked)?;
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<Option<Linked>> {
    match fs::read(path) {
        // What another version wrote only costs a new design.
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write(linked: &Linked, file: &str, known: Option<&Path>) -> io::Result<()> {
    let folder = folder()?;
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{file}.{}.json", linked.design));
    replace(&path, linked)?;
    match known {
        Some(old) if old != path => fs::remove_file(old),
        _ => Ok(()),
    }
}

fn replace(path: &Path, linked: &Linked) -> io::Result<()> {
    let fresh = path.with_extension("new");
    fs::write(&fresh, serde_json::to_vec(linked)?)?;
    fs::rename(fresh, path)
}
