//! Several designs in one window. Each tab keeps its own owner, agent server, view and edits, and
//! closing a tab or the window checks for edits that would be lost.

pub mod dev;

use std::collections::HashMap;

use ink_model::Camera;
use ink_owner::{Owner, Place, Status, explain};
use rune::{Cx, El, Icon, Key, KeyEvent, TextEdit, Tx, el, row, text_input};
use rune_kit::{
    Button, ButtonVariant, Menu, MenuItem,
    shell::{
        TabDragState, TabItem, TabItemStatus, TabOrientation, TabOverflow, TabReorder, TabStrip,
        TabWords,
    },
};

use crate::{
    canvas, chrome,
    files::{self, Loaded},
    icons, keys,
    link::guard,
    settings::{self, Action, Group, MAC, prefs, ready, t, tf},
    state::{Confirm, HUMAN, Ink, Open, Session, Tool},
    tabs_home,
    theme::{ink, kit, menu_kit},
    updates,
    widgets::tool_button,
};

/// The stand-in design behind Home when no tab is open.
pub const NONE: u64 = 0;
/// Tabs that keep their drawn artwork, so switching back to one shows it at once.
const WARM: usize = 4;
const CLOSED: usize = 20;
const NAME: &str = "design-name";

pub static FILE: Icon = Icon {
    name: "ink-file",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M6 3H14L19 8V21H6ZM14 3V8H19"/>"#,
};

pub const ACTIONS: &[Action] = &[
    Action {
        id: "new",
        title: "New design",
        group: Group::File,
        keys: if MAC { "Ctrl+Shift+N" } else { "Ctrl+N" },
        words: "create draft untitled document",
        ready: ready::always,
        run: new,
    },
    Action {
        id: "home",
        title: "Home",
        group: Group::Tabs,
        keys: if MAC {
            "Ctrl+N Ctrl+Shift+O"
        } else {
            "Ctrl+Shift+O"
        },
        words: "recent drafts recovered designs",
        ready: ready::always,
        run: home,
    },
    Action {
        id: "design-rename",
        title: "Rename design",
        group: Group::File,
        keys: "F2",
        words: "file name title",
        ready: ready::document,
        run: rename_design,
    },
    Action {
        id: "tab-close",
        title: "Close tab",
        group: Group::Tabs,
        keys: "Ctrl+W",
        words: "",
        ready: ready::document,
        run: close_active,
    },
    Action {
        id: "tab-reopen",
        title: "Reopen closed tab",
        group: Group::Tabs,
        keys: "Ctrl+Shift+T",
        words: "restore last undo close",
        ready: |s| match s.tabs.closed.last() {
            Some(_) => Ok(()),
            None => Err("No tab was closed yet"),
        },
        run: reopen,
    },
    Action {
        id: "tab-next",
        title: "Next tab",
        group: Group::Tabs,
        keys: if MAC {
            "Ctrl+Shift+] Control+Tab"
        } else {
            "Ctrl+Tab"
        },
        words: "switch",
        ready: any,
        run: next,
    },
    Action {
        id: "tab-previous",
        title: "Previous tab",
        group: Group::Tabs,
        keys: if MAC {
            "Ctrl+Shift+[ Control+Shift+Tab"
        } else {
            "Ctrl+Shift+Tab"
        },
        words: "switch back",
        ready: any,
        run: previous,
    },
];

pub const MAC_ACTIONS: &[Action] = if MAC {
    &[
        Action {
            id: "tab-left",
            title: "Move tab left",
            group: Group::Tabs,
            keys: "Control+Shift+PageUp",
            words: "reorder",
            ready: ready::document,
            run: |s, _| move_active(s, -1),
        },
        Action {
            id: "tab-right",
            title: "Move tab right",
            group: Group::Tabs,
            keys: "Control+Shift+PageDown",
            words: "reorder",
            ready: ready::document,
            run: |s, _| move_active(s, 1),
        },
        Action {
            id: "tab-last",
            title: "Show last tab",
            group: Group::Tabs,
            keys: "Ctrl+9",
            words: "switch",
            ready: any,
            run: |s, _| {
                if let Some(tab) = s.tabs.list.last() {
                    activate(s, tab.id);
                }
            },
        },
    ]
} else {
    &[]
};

fn any(s: &Ink) -> Result<(), &'static str> {
    if s.tabs.list.is_empty() {
        return Err("Open a design first");
    }
    Ok(())
}

struct Tab {
    id: u64,
    /// `None` while this tab is the one in `Ink`.
    waiting: Option<Box<Session>>,
    /// When it was last shown, in switches.
    used: u64,
    closing: bool,
    title: String,
    revision: u64,
    status: Status,
    /// Saving, or showing an error nobody has seen yet.
    marks: [bool; 2],
}

/// A design being read, shown as a busy tab until it is ready.
struct Opening {
    id: u64,
    name: String,
    /// The file, draft or recovery copy it comes from.
    source: Option<String>,
}

struct Closed {
    place: Place,
    index: usize,
    page: String,
    camera: Camera,
}

/// A design's name being typed in its tab.
pub struct Naming {
    tab: u64,
    edit: TextEdit,
}

#[derive(Default)]
pub struct Tabs {
    list: Vec<Tab>,
    opening: Vec<Opening>,
    /// What could not be opened and why, told once nothing else is about to take the screen.
    failed: Vec<(String, String)>,
    /// The latest request that has been shown. Designs asked for earlier open behind it.
    newest: u64,
    last: u64,
    switches: u64,
    /// The stand-in, while a real tab is in `Ink`.
    blank: Option<Box<Session>>,
    closed: Vec<Closed>,
    naming: Option<Naming>,
    drag: TabDragState,
    quitting: bool,
    dev_session: bool,
    pub dev_title: Option<String>,
    restoring: Option<dev::Restoring>,
    quit_when_idle: bool,
    /// `with` is working on a tab that is not on screen.
    background: bool,
}

impl Tabs {
    fn at(&self, id: u64) -> Option<usize> {
        self.list.iter().position(|tab| tab.id == id)
    }

    fn ids(&self) -> Vec<u64> {
        self.list.iter().map(|tab| tab.id).collect()
    }
}

fn owner<'a>(s: &'a Ink, tab: &'a Tab) -> &'a Owner {
    tab.waiting.as_ref().map_or(&s.owner, |tab| &tab.owner)
}

fn is_served(s: &Ink, tab: &Tab) -> bool {
    tab.waiting
        .as_ref()
        .map_or(s.server.is_some(), |tab| tab.server.is_some())
}

/// Edits that closing would lose. Drafts are kept in the library as they are.
fn unsaved(owner: &Owner) -> bool {
    let status = owner.status();
    status.dirty && owner.revision() > 0 && !matches!(status.place, Some(Place::Draft(_)))
}

pub fn set_agent_naming(s: &Ink, naming: ink_agent::Naming) {
    for server in s.server.iter().chain(
        s.tabs
            .list
            .iter()
            .filter_map(|tab| tab.waiting.as_ref()?.server.as_ref()),
    ) {
        server.set_naming(naming.clone());
    }
}

pub fn t3_busy(s: &Ink) -> bool {
    s.chat.t3_busy()
        || s.tabs
            .list
            .iter()
            .any(|tab| tab.waiting.as_ref().is_some_and(|tab| tab.chat.t3_busy()))
}

pub fn is_empty(s: &Ink) -> bool {
    s.tabs.list.is_empty()
}

pub fn can_close_immediately(s: &Ink) -> bool {
    is_empty(s) && !s.tabs.dev_session
}

pub fn is_open(s: &Ink, id: u64) -> bool {
    s.tabs.at(id).is_some()
}

pub fn title(s: &Ink, id: u64) -> &str {
    let tab = s.tabs.at(id).map(|at| &s.tabs.list[at]);
    tab.map_or("", |tab| tab.title.as_str())
}

/// Open designs that are kept somewhere, by tab.
pub fn places(s: &Ink) -> Vec<(u64, Place)> {
    s.tabs
        .list
        .iter()
        .filter_map(|tab| Some((tab.id, owner(s, tab).status().place?)))
        .collect()
}

/// A tab's chat. A tab that is closing still has one, because the user can change their mind.
pub fn chat(s: &Ink, id: u64) -> Option<&crate::chat::Chat> {
    let tab = &s.tabs.list[s.tabs.at(id)?];
    Some(tab.waiting.as_ref().map_or(&s.chat, |tab| &tab.chat))
}

pub fn chat_mut(s: &mut Ink, id: u64) -> Option<&mut crate::chat::Chat> {
    let at = s.tabs.at(id)?;
    Some(match &mut s.tabs.list[at].waiting {
        Some(tab) => &mut tab.chat,
        None => &mut s.chat,
    })
}

/// Runs `f` as if a tab were on screen, then puts everything back. `f` must not change tabs.
///
/// Work that finishes later uses this, because the user may have gone to another tab by then.
/// Nothing happens when the tab was closed.
pub fn with<R>(s: &mut Ink, id: u64, f: impl FnOnce(&mut Ink) -> R) -> Option<R> {
    if s.tab_id == id {
        return Some(f(s));
    }
    let at = s.tabs.at(id)?;
    let mut other = s.tabs.list[at].waiting.take()?;
    s.exchange(&mut other);
    let outer = std::mem::replace(&mut s.tabs.background, true);
    let out = f(s);
    s.tabs.background = outer;
    s.exchange(&mut other);
    other
        .notice
        .take_if(|notice| !notice.error && notice.import.is_none());
    s.tabs.list[at].waiting = Some(other);
    Some(out)
}

/// Whether `s` stands for a tab the user can’t see, while `with` works on it.
pub fn is_background(s: &Ink) -> bool {
    s.tabs.background
}

/// Tells the window's tools that another tab or page is on screen.
pub fn switched(s: &mut Ink) {
    if !s.tabs.background {
        crate::extensions::switched(s);
    }
}

// Opening and switching

/// Opens a design in a new tab and shows it.
pub fn add(s: &mut Ink, Loaded { owner, notes }: Loaded) -> u64 {
    s.tabs.last += 1;
    let id = s.tabs.last;
    show(s, Box::new(Session::new(id, owner, s.link.clone())), notes);
    id
}

/// Puts a busy tab in the strip and returns the id its design will have. `None` when the same
/// source is being opened already.
pub fn begin(s: &mut Ink, name: String, source: Option<String>) -> Option<u64> {
    let twin = |opening: &Opening| source.is_some() && opening.source == source;
    if s.tabs.opening.iter().any(twin) {
        return None;
    }
    s.tabs.last += 1;
    let id = s.tabs.last;
    s.tabs.opening.push(Opening { id, name, source });
    Some(id)
}

/// Takes a busy tab away. False when the user closed it first.
pub fn end(s: &mut Ink, id: u64) -> bool {
    let count = s.tabs.opening.len();
    s.tabs.opening.retain(|opening| opening.id != id);
    s.tabs.opening.len() < count
}

pub fn failed(s: &mut Ink, title: String, detail: String) {
    s.tabs.failed.push((title, detail));
}

pub fn report(s: &mut Ink) {
    if is_opening(s) {
        return;
    }
    if let Some(restore) = s.tabs.restoring.take() {
        restore.finish(s);
    }
    let mut failed = std::mem::take(&mut s.tabs.failed);
    if failed.len() > 1 {
        let title = tf(
            "{0} designs couldn’t be opened",
            &[&failed.len().to_string()],
        );
        let lines: Vec<_> = failed
            .iter()
            .map(|(title, detail)| format!("{title}: {}", t(detail)))
            .collect();
        s.fail(title, lines.join("\n"));
    } else if let Some((title, detail)) = failed.pop() {
        s.fail(title, detail);
    }
}

pub fn is_opening(s: &Ink) -> bool {
    !s.tabs.opening.is_empty()
}

/// The design that has been opening the longest.
pub fn opening_name(s: &Ink) -> Option<&str> {
    Some(s.tabs.opening.first()?.name.as_str())
}

/// Whether the design on screen is closing, which disconnects its agents first.
pub fn is_leaving(s: &Ink) -> bool {
    let closing = |at: usize| s.tabs.list[at].closing;
    s.tabs.quitting || s.tabs.at(s.tab_id).is_some_and(closing)
}

#[cfg(windows)]
pub fn is_quitting(s: &Ink) -> bool {
    s.tabs.quitting
}

/// What the tray icon sums up about a tab.
#[cfg(windows)]
pub struct Brief<'a> {
    pub id: u64,
    pub owner: &'a Owner,
    pub colors: &'a crate::theme::PresenceColors,
    pub served: bool,
    pub trouble: bool,
}

#[cfg(windows)]
pub fn briefs(s: &Ink) -> impl Iterator<Item = Brief<'_>> {
    s.tabs.list.iter().map(|tab| Brief {
        id: tab.id,
        owner: owner(s, tab),
        colors: tab.waiting.as_ref().map_or(&s.colors, |tab| &tab.colors),
        served: is_served(s, tab),
        trouble: tab.status.external.is_some() || tab.status.error.is_some() || tab.marks[1],
    })
}

/// Gives a design its tab, in the order they were asked for.
pub fn show(s: &mut Ink, session: Box<Session>, notes: Vec<String>) {
    let id = session.tab_id;
    session.owner.set_autosave(prefs().autosave);
    let tab = Tab {
        id,
        used: 0,
        closing: false,
        title: String::new(),
        revision: 0,
        status: Status::default(),
        marks: [false; 2],
        waiting: Some(session),
    };
    let list = &mut s.tabs.list;
    let at = list.iter().position(|tab| tab.id > id);
    list.insert(at.unwrap_or(list.len()), tab);
    watch(s);
    connect(s, id);
    if id > s.tabs.newest {
        s.tabs.newest = id;
        activate(s, id);
    }
    if !notes.is_empty() {
        with(s, id, |s| crate::interchange::imported(s, notes));
    }
}

/// Lets agents reach a tab, unless another open design has the same identity: they could not tell
/// the two apart. The copy is served once the other one closes.
fn connect(s: &mut Ink, id: u64) {
    let Some(at) = s.tabs.at(id) else { return };
    let document = |tab: &Tab| owner(s, tab).snapshot().document.id.clone();
    let own = document(&s.tabs.list[at]);
    let twin = s
        .tabs
        .list
        .iter()
        .any(|tab| tab.id != id && is_served(s, tab) && document(tab) == own);
    with(s, id, |s| {
        if s.server.is_some() {
        } else if twin {
            s.fail(
                t("Agents can’t reach this copy"),
                t("The design it was copied from is open too. Close that one to let agents in."),
            );
        } else {
            s.serve();
        }
    });
}

/// Shows a tab. False when it is gone, or when something typed in the current one lost to a newer
/// edit and needs attention first.
pub fn activate(s: &mut Ink, id: u64) -> bool {
    let Some(at) = s.tabs.at(id) else {
        return false;
    };
    s.open = None;
    if s.tab_id == id {
        s.at_home = false;
        return true;
    }
    if !settle(s) {
        return false;
    }
    let Some(next) = s.tabs.list[at].waiting.take() else {
        return false;
    };
    let mut last = bring(s, next);
    last.leave();
    if last.tab_id == NONE {
        s.tabs.blank = Some(last);
    } else if let Some(at) = s.tabs.at(last.tab_id) {
        s.tabs.list[at].waiting = Some(last);
    }
    s.tabs.switches += 1;
    s.tabs.list[at].used = s.tabs.switches;
    cool(s);
    s.at_home = false;
    switched(s);
    true
}

/// Finishes what the user was doing in the current tab.
fn settle(s: &mut Ink) -> bool {
    canvas::cancel(s);
    s.panning = false;
    if s.tool != Tool::Hand {
        canvas::set_tool(s, Tool::Select);
    }
    finish_naming(s);
    s.finish_drafts()
}

/// Puts a session on screen and returns the one that was there.
fn bring(s: &mut Ink, mut next: Box<Session>) -> Box<Session> {
    let size = s.view.size;
    crate::prototype::posing::leave(s);
    s.exchange(&mut next);
    s.resized(size);
    next
}

/// Drops the artwork of tabs that have not been shown for a while.
fn cool(s: &mut Ink) {
    let mut used: Vec<u64> = s.tabs.list.iter().map(|tab| tab.used).collect();
    used.sort_unstable_by(|a, b| b.cmp(a));
    let Some(&oldest) = used.get(WARM) else {
        return;
    };
    for tab in s.tabs.list.iter_mut().filter(|tab| tab.used <= oldest) {
        if let Some(waiting) = &mut tab.waiting {
            waiting.rest(&s.link);
        }
    }
}

pub fn new(s: &mut Ink, _: &mut Tx) {
    files::new(s);
}

pub fn home(s: &mut Ink, _: &mut Tx) {
    go_home(s);
}

pub fn go_home(s: &mut Ink) {
    if s.at_home || !settle(s) {
        return;
    }
    s.open = None;
    crate::extensions::close_drawer(s);
    s.at_home = true;
    tabs_home::visit(s);
}

pub fn next(s: &mut Ink, _: &mut Tx) {
    step(s, 1);
}

pub fn previous(s: &mut Ink, _: &mut Tx) {
    step(s, -1);
}

fn step(s: &mut Ink, by: isize) {
    let count = s.tabs.list.len() as isize;
    let Some(at) = s.tabs.at(s.tab_id) else {
        return;
    };
    let index = if !s.at_home {
        (at as isize + by).rem_euclid(count) as usize
    } else if MAC {
        if by > 0 { 0 } else { s.tabs.list.len() - 1 }
    } else {
        at
    };
    let id = s.tabs.list[index].id;
    activate(s, id);
}

pub fn select_number(s: &mut Ink, e: &KeyEvent, tx: &Tx) -> bool {
    use rune::{Chord, ChordKey, ChordMod};

    let Some(index) = ('1'..='8').position(|digit| {
        Chord::new(ChordKey::Char(digit))
            .with(ChordMod::Primary)
            .matches_tx(e, tx)
    }) else {
        return false;
    };
    if let Some(tab) = s.tabs.list.get(index) {
        activate(s, tab.id);
    }
    true
}

fn move_active(s: &mut Ink, by: isize) {
    if let Some(from) = s.tabs.at(s.tab_id) {
        let to = from.saturating_add_signed(by).min(s.tabs.list.len() - 1);
        s.tabs.list.swap(from, to);
    }
}

/// Opens the most recently closed tab again, where it was.
pub fn reopen(s: &mut Ink, _: &mut Tx) {
    let Some(closed) = s.tabs.closed.pop() else {
        s.say(t("No closed tabs to reopen"), "");
        return;
    };
    let Closed {
        place,
        index,
        page,
        camera,
    } = closed;
    files::open_place(s, place, move |s, id| {
        if let Some(from) = s.tabs.at(id) {
            let tab = s.tabs.list.remove(from);
            let index = index.min(s.tabs.list.len());
            s.tabs.list.insert(index, tab);
        }
        with(s, id, |s| {
            if s.show_page(&page) {
                s.set_camera(camera);
            }
        });
    });
}

// Closing

pub fn close_active(s: &mut Ink, _: &mut Tx) {
    let id = s.tab_id;
    if !s.at_home {
        close(s, id);
    }
}

pub fn close(s: &mut Ink, id: u64) {
    let settled = with(s, id, |s| {
        canvas::cancel(s);
        s.finish_drafts()
    });
    match settled {
        Some(true) => leave(s, id, None),
        Some(false) => {
            activate(s, id);
        }
        None => {}
    }
}

/// Closes a tab without the edits it has now.
pub fn discard(s: &mut Ink, id: u64) {
    let revision = with(s, id, |s| s.owner.revision());
    leave(s, id, revision);
}

/// Brings everything on disk up to date before an owner goes, and returns the revision that is
/// then safe to leave. `None` when edits would be lost, which includes a draft that could not be
/// written. `approved` is the revision the user agreed to lose. Call it after agents were
/// disconnected.
fn release(owner: &Owner, approved: Option<u64>) -> Option<u64> {
    let revision = owner.revision();
    if owner.dirty()
        && approved == Some(revision)
        && owner.discard_revision(revision).unwrap_or(false)
    {
        return Some(revision);
    }
    let kept = guard(|| owner.close()).is_ok();
    let lost = unsaved(owner) || (!kept && owner.dirty() && revision > 0);
    (!lost).then_some(revision)
}

/// Whether a tab is still as `release` left it. The user can go on editing while that runs.
fn untouched(s: &mut Ink, id: u64, released: u64) -> bool {
    with(s, id, |s| {
        s.finish_drafts() && s.owner.revision() == released
    }) != Some(false)
}

fn leave(s: &mut Ink, id: u64, approved: Option<u64>) {
    let Some(at) = s.tabs.at(id) else { return };
    if s.tabs.quitting || std::mem::replace(&mut s.tabs.list[at].closing, true) {
        return;
    }
    let Some((owner, server)) = with(s, id, |s| (s.owner.clone(), s.server.take())) else {
        return;
    };
    s.link.run(
        move || {
            // Agents can commit until their server has stopped, so look at the edits after it.
            drop(server);
            release(&owner, approved)
        },
        move |s, released, _| {
            if released.is_some_and(|revision| untouched(s, id, revision)) {
                return remove(s, id);
            }
            if let Some(at) = s.tabs.at(id) {
                s.tabs.list[at].closing = false;
            }
            connect(s, id);
            if released.is_some() {
                return close(s, id);
            }
            activate(s, id);
            s.confirm = Some(Confirm::CloseTab(id));
        },
    );
}

fn remove(s: &mut Ink, id: u64) {
    let closed = with(s, id, |s| {
        let place = s.owner.status().place;
        let blank = s.owner.revision() == 0 && matches!(place, Some(Place::Draft(_)));
        let place = place.filter(|_| !blank)?;
        Some((place, s.page_id.clone(), s.view.camera))
    });
    let Some(index) = s.tabs.at(id) else { return };
    if let Some(Some((place, page, camera))) = closed {
        s.tabs.closed.push(Closed {
            place,
            index,
            page,
            camera,
        });
        if s.tabs.closed.len() > CLOSED {
            s.tabs.closed.remove(0);
        }
    }
    if s.tabs
        .naming
        .as_ref()
        .is_some_and(|naming| naming.tab == id)
    {
        s.tabs.naming = None;
    }
    if matches!(s.confirm, Some(Confirm::CloseTab(tab)) if tab == id) {
        s.confirm = None;
    }
    s.tabs.list.remove(index);
    if s.tab_id == id {
        let next = index.min(s.tabs.list.len().saturating_sub(1));
        let waiting = s.tabs.list.get_mut(next).and_then(|tab| tab.waiting.take());
        match waiting {
            Some(next) => drop(bring(s, next)),
            None => {
                if let Some(blank) = s.tabs.blank.take() {
                    drop(bring(s, blank));
                }
                s.at_home = true;
            }
        }
        s.open = None;
        switched(s);
    }
    for id in s.tabs.ids() {
        let missing = s
            .tabs
            .at(id)
            .map(|at| &s.tabs.list[at])
            .is_some_and(|tab| !tab.closing && !is_served(s, tab));
        if missing {
            connect(s, id);
        }
    }
    if s.at_home {
        tabs_home::refresh(s);
    }
}

/// Closes the window once every tab is safe to leave.
pub fn quit(s: &mut Ink) {
    if s.tabs.dev_session && dev::busy(s) {
        s.tabs.quit_when_idle = true;
        return;
    }
    leave_all(s, HashMap::new());
}

/// Closes the window without the edits these tabs have now.
pub fn quit_without(s: &mut Ink, tabs: &[u64]) {
    let approved = tabs
        .iter()
        .filter_map(|&id| Some((id, with(s, id, |s| s.owner.revision())?)))
        .collect();
    leave_all(s, approved);
}

fn leave_all(s: &mut Ink, approved: HashMap<u64, u64>) {
    if s.tabs.quitting || s.tabs.list.iter().any(|tab| tab.closing) {
        return;
    }
    finish_naming(s);
    for id in s.tabs.ids() {
        let settled = with(s, id, |s| {
            canvas::cancel(s);
            s.finish_drafts()
        });
        if settled == Some(false) {
            activate(s, id);
            return;
        }
    }
    s.tabs.quitting = true;
    let mut open = vec![];
    for id in s.tabs.ids() {
        open.extend(with(s, id, |s| (id, s.owner.clone(), s.server.take())));
    }
    let restart = s.tabs.dev_session.then(|| dev::capture(s));
    let agreed = approved.clone();
    s.link.run(
        move || {
            let mut owners = vec![];
            for (id, owner, server) in open {
                drop(server);
                owners.push((id, owner));
            }
            if let Some(restart) = restart {
                return guard(|| restart.save(owners));
            }
            Ok(owners
                .into_iter()
                .map(|(id, owner)| (id, release(&owner, agreed.get(&id).copied())))
                .collect::<Vec<_>>())
        },
        move |s, released, tx| {
            let released = match released {
                Ok(released) => released,
                Err(error) => {
                    resume(s);
                    return s.fail("Couldn’t save the dev session", format!("{error:#}"));
                }
            };
            let unsaved: Vec<u64> = released
                .iter()
                .filter(|(_, revision)| revision.is_none())
                .map(|(id, _)| *id)
                .collect();
            let mut ready = unsaved.is_empty() && s.tabs.list.len() == released.len();
            for (id, revision) in released {
                ready &= revision.is_some_and(|revision| untouched(s, id, revision));
            }
            if ready && !(s.tabs.dev_session && dev::busy(s)) {
                return tx.close_window();
            }
            resume(s);
            if s.tabs.dev_session {
                quit(s);
            } else if unsaved.is_empty() {
                leave_all(s, approved);
            } else {
                s.confirm = Some(Confirm::Quit(unsaved));
            }
        },
    );
}

fn resume(s: &mut Ink) {
    s.tabs.quitting = false;
    for id in s.tabs.ids() {
        connect(s, id);
    }
}

/// Saves these tabs, then closes the window. One without a file asks for a place first.
pub fn save_and_quit(s: &mut Ink, tabs: Vec<u64>, tx: &mut Tx) {
    let homeless = tabs
        .iter()
        .copied()
        .find(|&id| with(s, id, |s| s.owner.path().is_none()) == Some(true));
    // Saving can fail or be cancelled, and then Ink stays open.
    let update = updates::hold_back(s);
    if let Some(id) = homeless {
        if activate(s, id) {
            files::save_as(s, tx, |s, _| {
                updates::resume(s, update);
                quit(s);
            });
        }
        return;
    }
    let mut owners = vec![];
    for id in tabs {
        owners.extend(with(s, id, |s| (id, s.owner.clone())));
    }
    s.link.run(
        move || {
            owners
                .into_iter()
                .find_map(|(id, owner)| guard(|| owner.save()).err().map(|error| (id, error)))
        },
        move |s, failed, _| match failed {
            Some((id, error)) => {
                activate(s, id);
                with(s, id, |s| files::save_failed(s, &error));
            }
            None => {
                updates::resume(s, update);
                quit(s);
            }
        },
    );
}

// Naming

/// Turns the title of the tab on screen into a field.
pub fn rename_design(s: &mut Ink, tx: &mut Tx) {
    if s.at_home || s.tab_id == NONE {
        return;
    }
    s.finish_drafts();
    s.open = None;
    s.tabs.naming = Some(Naming {
        tab: s.tab_id,
        edit: TextEdit::new(title(s, s.tab_id)),
    });
    tx.focus_when_shown(NAME, false);
}

fn finish_naming(s: &mut Ink) {
    let Some(Naming { tab, edit }) = s.tabs.naming.take() else {
        return;
    };
    let name = edit.text.trim().to_owned();
    if name.is_empty() || name == title(s, tab) {
        return;
    }
    let owner = with(s, tab, |s| {
        // The reason an earlier name was refused no longer applies.
        s.notice.take_if(|notice| notice.retry.is_none());
        s.owner.clone()
    });
    let Some(owner) = owner else { return };
    s.link.run(
        move || owner.rename(&name, HUMAN, &uuid::Uuid::new_v4().to_string()),
        move |s, renamed, _| {
            if let Err(error) = renamed {
                with(s, tab, |s| {
                    s.fail(t("The design couldn’t be renamed"), explain(&error))
                });
            }
        },
    );
}

fn name_field(edit: &TextEdit) -> El {
    let k = &*kit();
    text_input(edit, ink().tab_label)
        .key(NAME)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .color(k.c.text_base)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(t("Design name"))
        .on_edit(|s: &mut Ink| {
            let naming = s.tabs.naming.get_or_insert_with(|| Naming {
                tab: NONE,
                edit: TextEdit::new(""),
            });
            &mut naming.edit
        })
        .on_submit(|s: &mut Ink, tx| {
            finish_naming(s);
            tx.blur();
        })
        .on_focus_change(|s: &mut Ink, focused, _| {
            if !focused {
                finish_naming(s);
            }
        })
        .on_input_key(|s: &mut Ink, e, tx| {
            let cancel = e.key == Key::Escape;
            if cancel {
                s.tabs.naming = None;
                tx.blur();
            }
            cancel
        })
}

// Upkeep

/// Turns saving by itself on or off for every open design.
pub fn set_autosave(s: &mut Ink, on: bool) {
    for tab in &s.tabs.list {
        owner(s, tab).set_autosave(on);
    }
}

/// Notices saves, renames and changes on disk in every tab. True when a tab looks different.
pub fn watch(s: &mut Ink) -> bool {
    let mut list = std::mem::take(&mut s.tabs.list);
    let prefs = crate::settings::prefs();
    crate::chat::prepare(s);
    let seen = crate::chat::conversation_shown(s);
    let mut changed = s.chat.poll(
        &prefs.providers,
        &s.ext.settings.t3,
        &s.link,
        &s.pipe,
        s.server.as_ref(),
        &s.access,
        seen,
    );
    for tab in &mut list {
        if let Some(waiting) = &mut tab.waiting {
            waiting.chat.poll(
                &prefs.providers,
                &s.ext.settings.t3,
                &s.link,
                &s.pipe,
                waiting.server.as_ref(),
                &s.access,
                false,
            );
            if waiting.owner.revision() != tab.revision {
                waiting
                    .browser
                    .check_page(&waiting.owner.snapshot().document);
            }
        }
        let marks = match &tab.waiting {
            Some(waiting) => [waiting.saving, waiting.notice.is_some()],
            None => [s.saving, false],
        };
        let owner = tab.waiting.as_ref().map_or(&s.owner, |tab| &tab.owner);
        let (mut status, revision) = (owner.status(), owner.revision());
        status.error = status.error.map(|error| t(&error).to_owned());
        if tab.title.is_empty() || tab.revision != revision || tab.status.place != status.place {
            let title = match &status.place {
                Some(Place::File(path)) => path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                _ => owner.snapshot().document.name.clone(),
            };
            changed |= tab.title != title;
            tab.title = title;
            tab.revision = revision;
        }
        changed |= tab.status != status || tab.marks != marks;
        tab.status = status;
        tab.marks = marks;
    }
    s.tabs.list = list;
    changed
}

/// What is known about the design on screen, as of the last frame.
pub fn status(s: &Ink) -> Option<&Status> {
    s.tabs.at(s.tab_id).map(|at| &s.tabs.list[at].status)
}

// Keys

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::onboarding::is_open(s) {
        return crate::onboarding::key(s, e, tx);
    }
    if crate::extensions::key(s, e, tx) {
        return true;
    }
    if s.at_home {
        // The canvas keys would reach the design behind Home.
        return s.confirm.is_none() && settings::press(s, e, tx);
    }
    keys::down(s, e, tx)
}

// The strip

const TAB: f32 = 218.;
const MIN_TAB: f32 = 28.;
/// The least a tab takes while a name is typed in it.
const NAMING_TAB: f32 = 150.;
const NEW_TAB: f32 = 36.;
const TAB_GAP: f32 = 6.;

pub fn strip(s: &Ink, cx: &mut Cx<Ink>, menu: El, status: El) -> El {
    let k = &*kit();
    let insets = cx.chrome_insets();
    let compact = s.view.size[0] < 1080. && !s.at_home;
    let active = s.tab_id.to_string();
    let words = TabWords {
        close: t("Close tab"),
        busy: t("Working"),
        attention: t("Changed on disk"),
        unread: t("Not saved"),
        failed: t("Needs attention"),
        saved: t("Saved"),
    };
    let width = cx.layout_size("tabs").map(|[width, _]| width);
    let count = (s.tabs.list.len() + s.tabs.opening.len()).max(1) as f32;
    let renaming = s.tabs.naming.is_some();
    let least = if renaming { NAMING_TAB } else { MIN_TAB };
    let share = width.map_or(TAB, |width| {
        ((width - NEW_TAB - TAB_GAP * count) / count).max(least)
    });
    let items = s.tabs.list.iter().map(|tab| {
        let id = tab.id;
        let draft = matches!(tab.status.place, Some(Place::Draft(_)));
        let [saving, trouble] = tab.marks;
        let status = if tab.status.external.is_some() {
            Some(TabItemStatus::Attention)
        } else if trouble || tab.status.error.is_some() {
            Some(TabItemStatus::Failed)
        } else if saving || tab.closing || s.tabs.quitting {
            Some(TabItemStatus::Busy)
        } else {
            (tab.status.dirty && tab.revision > 0 && !draft).then_some(TabItemStatus::Unread)
        };
        let help = match &tab.status.place {
            Some(Place::File(path)) => files::display(path),
            Some(Place::Draft(_)) => t("Draft").to_owned(),
            None => t("Not saved").to_owned(),
        };
        let selected = !s.at_home && s.tab_id == id;
        let fill = crate::theme::tab_kit().c.pressed;
        // The kit keeps this much of a tab for its icon, close button and status.
        let room = share - if status.is_some() { 78. } else { 58. };
        let naming = s.tabs.naming.as_ref().filter(|naming| naming.tab == id);
        let named = naming.is_some();
        let item = TabItem::new(id.to_string(), tab.title.as_str())
            .decorate(move |slot, density| {
                if !matches!(density, rune_kit::shell::TabDensity::Full) {
                    return slot;
                }
                let slot = if room < 24. && !named {
                    // Too narrow for a readable letter, so the title gets no room at all.
                    slot.pr(room.max(0.))
                } else if share < 110. {
                    slot
                } else {
                    slot.px(4.)
                };
                if selected {
                    slot.radius(k.radius.md).fill(fill)
                } else {
                    slot
                }
            })
            .icon(if draft { &icons::PEN } else { &FILE })
            .status(status)
            .help_detail(help)
            .marked(matches!(s.open, Some(Open::Tab(_, open)) if open == id))
            .on_secondary_press(move |s: &mut Ink, at, _| {
                s.open = Some(Open::Tab([at.x, at.y], id));
            });
        match naming {
            Some(naming) => item.editor(name_field(&naming.edit)),
            None => item,
        }
    });
    let opening = s.tabs.opening.iter().map(|opening| {
        TabItem::new(opening.id.to_string(), opening.name.as_str())
            .icon(&FILE)
            .status(Some(TabItemStatus::Busy))
            .help_detail(t("Opening"))
    });
    let items = items.chain(opening);
    let id = |id: &str| id.parse().unwrap_or(NONE);
    let strip = TabStrip::new("tabs", TabOrientation::Horizontal)
        .label(t("Open designs"))
        .row_height(36.)
        .tab_radius(k.radius.md)
        .hover_none(true)
        .overflow(TabOverflow::ShrinkThenScroll {
            min_width: least,
            max_width: TAB,
            pinned_width: 36.,
            fade_width: 24.,
        })
        .words(words)
        .tabs(items)
        .active((!s.at_home).then_some(active.as_str()))
        .viewport_width(width)
        .fill(k.c.bg_deep)
        .drag_state(&s.tabs.drag, |s: &mut Ink| &mut s.tabs.drag)
        .on_select(move |s: &mut Ink, tab, _| {
            activate(s, id(tab));
        })
        .on_close(move |s: &mut Ink, tab, _| {
            if end(s, id(tab)) {
                report(s);
            } else {
                close(s, id(tab));
            }
        })
        .on_double_click(move |s: &mut Ink, tab, tx| {
            if activate(s, id(tab)) {
                rename_design(s, tx);
            }
        })
        .on_reorder(|s: &mut Ink, TabReorder { from, to, .. }, _| {
            if from < s.tabs.list.len() {
                let tab = s.tabs.list.remove(from);
                let to = to.min(s.tabs.list.len());
                s.tabs.list.insert(to, tab);
            }
        })
        .trailing_action(
            tool_button(
                "new-tab",
                &icons::PLUS,
                t("New design"),
                &Action::find("new").unwrap().caps(),
                false,
                new,
            )
            .size(NEW_TAB, 36.),
        )
        .trailing_width(NEW_TAB)
        .build(&crate::theme::tab_kit());
    row()
        .key("titlebar")
        .pin(Some(0.), Some(0.), Some(0.), None)
        .h(chrome::TITLEBAR)
        .pl(insets.leading + 12.)
        .pr(insets.trailing)
        .gap(if compact { 6. } else { 10. })
        .items_center()
        .fill(k.c.bg_deep)
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .hit()
        .window_drag()
        .child(menu)
        .child(crate::widgets::separator().h(24.).mx(0.))
        .child(if s.at_home {
            k.interactive(
                row()
                    .key("home")
                    .role("tab")
                    .label(t("Home"))
                    .a11y_selected(true)
                    .h(36.)
                    .px(16.)
                    .gap(6.)
                    .items_center()
                    .fill(ink().field)
                    .radius(k.radius.md),
            )
            .on_press(home)
            .child(icons::icon(&icons::HOME, 16.).color(k.c.text_base))
            .child(
                rune::text(t("Home"))
                    .font(ink().tab_active)
                    .color(k.c.text_base),
            )
        } else {
            tool_button(
                "home",
                &icons::HOME,
                t("Home"),
                &Action::find("home").unwrap().caps(),
                s.at_home,
                home,
            )
            .size(36., 36.)
        })
        .children((!s.at_home && tabs_home::has_recovered(s)).then(|| {
            Button::new(t("Recovered work"))
                .variant(ButtonVariant::Ghost)
                .on_press(home)
                .build(k)
                .key("recovered-work")
                .h(32.)
        }))
        .child(
            el().grow(1.)
                .min_w(0.)
                // A zero-width strip can still place its overflow arrow over Home.
                .clip_x()
                .ml(if is_empty(s) && s.tabs.opening.is_empty() {
                    -10.
                } else {
                    0.
                })
                .child(strip)
                .children((!s.at_home && !is_empty(s)).then(|| {
                    // Mounts anew for each tab that comes to the front, however it got there, and
                    // when naming one changes how wide they are.
                    let tab = format!("t-{}", s.tab_id);
                    el().key(format!("reveal-{tab}-{renaming}"))
                        .pin(Some(0.), Some(0.), None, None)
                        .on_mount(move |_: &mut Ink, tx: &mut Tx| {
                            tx.scroll_into_view_in("tabs-scroll", tab.clone())
                        })
                })),
        )
        .children(s.tabs.dev_title.as_deref().map(|title| {
            rune::text(title)
                .key("dev-title")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .max_w((s.view.size[0] - 1120.).clamp(0., 180.))
                .truncate()
        }))
        .children(updates::badge(s))
        .child(status)
}

pub fn tab_menu(s: &Ink, layer: &mut Vec<El>) {
    let Some(Open::Tab([x, y], id)) = s.open else {
        return;
    };
    let item = |label: &str, keys: &str, run: fn(&mut Ink, &mut Tx)| {
        MenuItem::new(t(label))
            .shortcut(crate::settings::shortcut_label(keys))
            .on_select_tx(move |s: &mut Ink, tx| {
                if activate(s, id) {
                    run(s, tx);
                }
            })
    };
    Menu::new("tab-menu")
        .label(t("Tab actions"))
        .open(true)
        .at(x, y)
        .min_width(240.)
        .on_close(|s: &mut Ink| s.open = None)
        .item(item("Rename…", "F2", rename_design))
        .item(item("Save", "Ctrl+S", |s, tx| {
            files::save(s, tx, |_, _| {})
        }))
        .item(item("Save as…", "Ctrl+Shift+S", |s, tx| {
            files::save_as(s, tx, |_, _| {})
        }))
        .separator()
        .item(
            MenuItem::new(t("Close tab"))
                .shortcut(crate::settings::shortcut_label("Ctrl+W"))
                .on_select(move |s: &mut Ink| {
                    s.open = None;
                    close(s, id);
                }),
        )
        .item(
            MenuItem::new(t("Reopen closed tab"))
                .shortcut(crate::settings::shortcut_label("Ctrl+Shift+T"))
                .aria_disabled(s.tabs.closed.is_empty())
                .on_select_tx(|s: &mut Ink, tx| {
                    s.open = None;
                    reopen(s, tx);
                }),
        )
        .build_overlay(&menu_kit(), layer);
}

/// Asks about edits that closing would lose.
pub fn unsaved_text(s: &Ink, tabs: &[u64]) -> String {
    match tabs {
        [one] => tf("Save changes to {0}?", &[title(s, *one)]),
        _ => tf("Save changes to {0} designs?", &[&tabs.len().to_string()]),
    }
}
