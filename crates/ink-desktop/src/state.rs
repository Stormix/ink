pub mod layers;
pub mod pages;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use ink_engine::{Engine, Entry};
use ink_model::{
    Batch, Camera, Change, Command, Document, Failure, Kind, Node, Patch, Point, Presence, Rect,
    instance_owns,
};
use ink_owner::{Library, Owner, Snapshot};
use ink_scene::{Item, Scene};
use rune::{TextEdit, Tx, WakeKey};
use serde_json::Value;

use crate::{
    canvas::{Gesture, Hover},
    chat::place,
    geometry::{Transform, View, union},
    link::Link,
    path::{Editing, Pen},
    render::Renderer,
    theme,
};

pub const HUMAN: &str = "human";
const PRESENCE_POLL: Duration = Duration::from_millis(250);
const PRESENCE: WakeKey = WakeKey::new(0x7072_6573_656e_6365);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Hand,
    Frame,
    Rectangle,
    Ellipse,
    Polygon,
    Pen,
    Pencil,
    Text,
    Note,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftTab {
    Chat,
    Layers,
    Components,
    Slides,
}

/// The one menu, list or popover that is open.
#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    Main,
    Zoom,
    MoreTools,
    Activity,
    /// Actions for a page, a tab or a design on Home, at a point in the window.
    Page([f32; 2], String),
    Tab([f32; 2], u64),
    Design([f32; 2], ink_owner::Place),
    Context([f32; 2]),
    LayerActions([f32; 2]),
    Select(&'static str),
}

pub struct Notice {
    pub title: String,
    pub detail: String,
    pub error: bool,
    /// An edit that lost to someone else's, which the user can apply over it.
    pub retry: Option<Retry>,
    pub import: Option<crate::interchange::ImportNotice>,
    /// A recorded test that stopped working, as the frame it starts from and its name.
    pub watch: Option<(String, String)>,
    pub offer: Option<Offer>,
    pub hovered: bool,
    until: Option<f64>,
}

/// What a message can take back.
#[derive(Clone, Copy)]
pub enum Offer {
    /// Undoes the edit with this revision.
    Undo(u64),
    /// Shows the direction pins again.
    Directions,
    /// Opens the notes for the version that was just installed.
    News,
    /// Shows the report of the last crash in its folder.
    CrashReport,
    /// Approves this particular Figma pairing request.
    Figma(uuid::Uuid),
    /// Asks about what Ink and Figma both changed.
    FigmaReview,
    /// Lists what Figma didn't get from Ink.
    FigmaStays,
}

pub struct Retry {
    pub id: uuid::Uuid,
    pub page: String,
    pub revision: u64,
    pub label: String,
    pub commands: Vec<Command>,
    pub conflicts: Vec<ink_model::Conflict>,
    pub show_both: bool,
}

/// A pending action that needs confirmation.
pub enum Confirm {
    ExportPen(Arc<Document>, Vec<String>),
    /// Closing this tab would lose edits.
    CloseTab(u64),
    /// Closing the window would lose edits in these tabs.
    Quit(Vec<u64>),
    DeleteDraft {
        id: String,
        name: String,
    },
    DeleteCheckpoint {
        id: String,
        name: String,
    },
    DiscardRecovery {
        id: String,
        name: String,
    },
    /// Saving over a file that changed on disk after this design was read.
    Overwrite(ink_owner::ExternalChange),
    /// Following image links to the web or outside the design’s folder.
    LoadImages(crate::appearance::Pending),
    /// Letting a Blender window add models to a design.
    Blender(crate::blender::Pairing),
    /// Choosing between Ink’s and Figma’s version of the same things.
    Figma(crate::figma_sync::review::Review),
}

// Edits that take time remember where they started, so a change someone else makes meanwhile
// conflicts instead of being overwritten.

/// Text being typed into a layer on the canvas.
#[derive(Default)]
pub struct Writing {
    pub id: String,
    pub edit: TextEdit,
    pub base: u64,
    /// The layer when typing began.
    pub node: Node,
}

impl Writing {
    /// Says what was typed, if anything, for when it can't be kept.
    fn unsaved(&self) -> Option<String> {
        let typed: String = self.edit.text.chars().take(200).collect();
        (self.edit.text != self.node.text).then(|| crate::settings::tf("You typed: {0}", &[&typed]))
    }
}

/// A name being typed in the layer tree.
#[derive(Default)]
pub struct Renaming {
    pub id: String,
    pub edit: TextEdit,
    pub base: u64,
    pub name: String,
}

/// An inspector field being typed in.
pub struct Draft {
    pub base: u64,
    pub text: String,
    pub ids: Vec<String>,
}

/// A number or colour being dragged in the inspector.
#[derive(Clone)]
pub struct Grab {
    pub base: u64,
    pub ids: Vec<String>,
    pub spacing: bool,
}

/// The document as it is on screen, including an edit that is still being dragged.
pub struct Shown {
    pub document: Arc<Document>,
    pub expanded: Arc<Document>,
    pub scene: Arc<Scene>,
    /// The page at rest, while automatic keys show it at a moment.
    pub pose: Option<crate::motion::autokey::Pose>,
}

impl Shown {
    pub fn new(document: Arc<Document>, scene: Arc<Scene>) -> Self {
        let expanded = scene.expanded().unwrap_or(&document).clone();
        Self {
            document,
            expanded,
            scene,
            pose: None,
        }
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.scene.get(id)
    }

    /// The node with instance content and overrides resolved.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.expanded.nodes.get(id)
    }

    pub fn parent(&self, id: &str) -> Option<&str> {
        self.item(id)?.parent.as_deref()
    }

    /// `id` and everything around it, innermost first.
    pub fn ancestry<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a str> {
        std::iter::successors(Some(id), |id| self.parent(id))
    }

    pub fn theme_at(&self, id: &str) -> ink_model::design::Theme {
        if self.item(id).is_none() {
            return self.expanded.theme_at(id);
        }
        let mut theme = self.expanded.design.base_theme();
        for id in self.ancestry(id).collect::<Vec<_>>().into_iter().rev() {
            if let Some(node) = self.node(id) {
                theme.extend(node.design.theme.clone());
            }
        }
        theme
    }

    pub fn siblings(&self, id: &str) -> &[String] {
        match self.parent(id) {
            Some(parent) => &self.expanded.nodes[parent].children,
            None => &self.expanded.roots,
        }
    }

    /// The box in its parent, after layout.
    pub fn local(&self, id: &str) -> Option<Rect> {
        self.item(id).map(|item| item.local).or_else(|| {
            self.node(id).map(|n| Rect {
                x: n.x,
                y: n.y,
                width: n.width,
                height: n.height,
            })
        })
    }

    /// Maps a node's own coordinates to the document's.
    pub fn world(&self, id: &str) -> Transform {
        self.ancestry(id).fold(Transform::IDENTITY, |inner, id| {
            let place = self.local(id).zip(self.node(id));
            inner.then(place.map_or(Transform::IDENTITY, |(local, node)| {
                Transform::place_node(local, node)
            }))
        })
    }

    pub fn parent_world(&self, id: &str) -> Transform {
        self.parent(id)
            .map_or(Transform::IDENTITY, |parent| self.world(parent))
    }

    pub fn is_instance(&self, id: &str) -> bool {
        self.document
            .nodes
            .get(id)
            .is_some_and(|n| n.kind == Kind::Instance)
    }

    pub fn is_locked(&self, id: &str) -> bool {
        self.ancestry(id)
            .any(|id| self.node(id).is_some_and(|n| n.locked))
    }
}

/// Inside an instance, where layers can be restyled but not restructured.
pub fn is_virtual(id: &str) -> bool {
    id.contains('/')
}

pub fn new_id(kind: &str) -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    format!("{kind}-{}", &id[..10])
}

pub fn patch<const N: usize>(fields: [(&str, Value); N]) -> Patch {
    fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

/// Declares the window's state and the part of it that belongs to one tab.
///
/// The open tab's fields sit directly in `Ink`, so editing code reads `s.selection` and never needs
/// to know about tabs. The other tabs wait in a `Session`, and `exchange` trades places with one.
macro_rules! state {
    (
        tab { $($(#[$tab_note:meta])* $tab_vis:vis $tab:ident: $tab_type:ty,)* }
        window { $($(#[$note:meta])* $vis:vis $field:ident: $type:ty,)* }
    ) => {
        pub struct Ink {
            $($(#[$tab_note])* $tab_vis $tab: $tab_type,)*
            $($(#[$note])* $vis $field: $type,)*
        }

        /// A tab that is open but not on screen.
        pub struct Session {
            $($tab_vis $tab: $tab_type,)*
        }

        impl Ink {
            /// Swaps the tab on screen with a waiting one.
            pub fn exchange(&mut self, other: &mut Session) {
                self.browser.hide();
                self.web.hide();
                $(std::mem::swap(&mut self.$tab, &mut other.$tab);)*
            }

            fn assemble(session: Session, window: Window) -> Self {
                Self {
                    $($tab: session.$tab,)*
                    $($field: window.$field,)*
                }
            }
        }

        struct Window {
            $($field: $type,)*
        }
    };
}

state! {
    tab {
        /// Identifies the tab for as long as the window is open. Two files can share a document id.
        pub tab_id: u64,
        pub chat: crate::chat::Chat,
        pub request_review: Option<crate::requests::ReviewPanel>,
        pub pins: crate::requests::Pins,
        pub browser: crate::browser::State,
        /// Websites beside the design.
        pub web: crate::browser::panel::State,
        pub owner: Owner,
        pub server: Option<ink_agent::Server>,
        pub changes: Vec<Change>,
        pub history: Arc<[Entry]>,
        pub presence: Vec<Presence>,
        pub colors: theme::PresenceColors,
        /// Names by session, kept after a participant disconnects.
        pub names: HashMap<String, String>,
        /// Every page of the document. `committed` holds the one on screen.
        full: Arc<Document>,
        full_scene: Arc<Scene>,
        committed: Shown,
        /// Drawn over `committed` during a gesture.
        preview: Option<Shown>,
        pending: Option<Vec<Command>>,
        /// The commands behind `preview`, committed when the gesture ends.
        latest: Vec<Command>,
        seen_presence: u64,
        pub saving: bool,
        pub token_review: Option<crate::files::TokenReview>,

        pub page_id: String,
        /// Where each page was left.
        cameras: HashMap<String, Camera>,
        pub view: View,
        pub selection: Vec<String>,
        pub spacing: crate::inspector::spacing::Spacing,
        pub gesture: Gesture,
        pub hover: Hover,
        pub guides: Vec<(Point, Point)>,
        pub canvas_ink: crate::canvas::feedback::Feedback,
        pub pen: Option<Pen>,
        pub editing: Option<Editing>,
        pub writing: Option<Writing>,
        pub following: Option<String>,
        fitted: bool,
        pub expanded_layers: HashSet<String>,
        pub drop: Option<crate::layers::Drop>,
        pub renaming: Option<Renaming>,
        pub fields: HashMap<&'static str, TextEdit>,
        pub drafts: HashMap<&'static str, Draft>,
        pub grab: Option<Grab>,
        pub tidy: Option<Result<ink_scene::tidy::Arrangement, ink_scene::tidy::Unavailable>>,
        pub notice: Option<Notice>,
        nudge: Option<(Point, f64)>,

        pub renderer: Renderer,
        generation: u64,
        presented: Option<Presence>,
    }
    window {
        pub link: Arc<Link>,
        pub pipe: String,
        /// What agents may do outside their document. Shared by every tab.
        pub access: ink_agent::Access,
        /// Drafts, recent designs and recovery copies, or why they are unavailable.
        pub library: Result<Library, String>,
        pub tabs: crate::tabs::Tabs,
        /// Home is showing instead of the open tab.
        pub at_home: bool,
        pub home: crate::tabs_home::Home,
        pub pages: crate::tabs_pages::Pages,
        pub ext: crate::extensions::Extensions,

        pub tool: Tool,
        pub panning: bool,
        pub layers_open: bool,
        pub window_controls: std::cell::Cell<[f32; 2]>,
        pub window_labels: std::cell::Cell<[f32; 2]>,
        pub inspector_open: bool,
        pub left_tab: LeftTab,
        /// The last one that wasn't Chat.
        pub last_tab: LeftTab,
        pub open: Option<Open>,
        pub confirm: Option<Confirm>,
    }
}

impl Session {
    pub fn new(tab_id: u64, owner: Owner, link: Arc<Link>) -> Self {
        let snapshot = owner.snapshot();
        let full = snapshot.document.clone();
        let page_id = first_page(&full);
        let committed = page_of(&snapshot, &page_id);
        let mut colors = theme::PresenceColors::default();
        colors.update(&owner, &snapshot.presence);
        let mut authors = owner.history_names();
        authors.extend(names(&snapshot.presence));
        let changes = owner.subscribe();
        std::thread::spawn({
            let link = link.clone();
            move || {
                while changes.recv().is_ok() {
                    link.wake();
                }
            }
        });
        Self {
            tab_id,
            chat: crate::chat::Chat::load(&owner, &full),
            request_review: None,
            pins: Default::default(),
            browser: Default::default(),
            web: Default::default(),
            history: snapshot.history,
            colors,
            names: authors,
            owner,
            server: None,
            changes: snapshot.changes,
            presence: snapshot.presence,
            full,
            full_scene: snapshot.scene,
            committed,
            preview: None,
            pending: None,
            latest: vec![],
            seen_presence: 0,
            saving: false,
            token_review: None,
            page_id,
            cameras: HashMap::new(),
            view: View::new([0.; 2]),
            selection: vec![],
            spacing: Default::default(),
            gesture: Gesture::Idle,
            hover: Hover::default(),
            guides: vec![],
            canvas_ink: Default::default(),
            pen: None,
            editing: None,
            writing: None,
            following: None,
            fitted: false,
            expanded_layers: HashSet::new(),
            drop: None,
            renaming: None,
            fields: crate::inspector::fields()
                .map(|key| (key, TextEdit::new("")))
                .collect(),
            drafts: HashMap::new(),
            grab: None,
            tidy: None,
            notice: None,
            nudge: None,
            renderer: Renderer::new(link),
            generation: 0,
            presented: None,
        }
    }

    /// Gives back the memory a tab's artwork takes. It is drawn again when the tab is shown.
    pub fn rest(&mut self, link: &Arc<Link>) {
        if self.renderer.active() {
            self.renderer = Renderer::new(link.clone());
        }
    }

    /// Leaves the tab without a pointer on it, for everyone who can see this participant.
    pub fn leave(&mut self) {
        if let Some(presence) = self.presented.as_mut().filter(|p| p.cursor.is_some()) {
            presence.cursor = None;
            self.owner.present(presence.clone());
        }
    }
}

fn first_page(document: &Document) -> String {
    document
        .pages
        .first()
        .map_or(ink_model::DEFAULT_PAGE.into(), |page| page.id.clone())
}

/// One page of a snapshot. Callers pass a page the snapshot has.
fn page_of(snapshot: &Snapshot, page_id: &str) -> Shown {
    match snapshot.page(page_id) {
        Ok(page) => Shown::new(page.document, page.scene),
        Err(_) => Shown::new(snapshot.document.clone(), snapshot.scene.clone()),
    }
}

impl Ink {
    /// A window on Home, with an empty design standing in until a tab opens.
    pub fn new(library: Result<Library, String>, pipe: String) -> anyhow::Result<Self> {
        let link = Arc::new(Link::default());
        let blank = Owner::new(Document::default())?;
        Ok(Self::assemble(
            Session::new(crate::tabs::NONE, blank, link.clone()),
            Window {
                home: crate::tabs_home::Home::new(link.clone()),
                link,
                pipe,
                access: ink_agent::Access::default(),
                library,
                tabs: crate::tabs::Tabs::default(),
                at_home: true,
                pages: crate::tabs_pages::Pages::default(),
                ext: crate::extensions::Extensions::default(),
                tool: Tool::Select,
                panning: false,
                layers_open: true,
                window_controls: Default::default(),
                window_labels: std::cell::Cell::new([171., 86.]),
                inspector_open: true,
                left_tab: LeftTab::Layers,
                last_tab: LeftTab::Layers,
                open: None,
                confirm: None,
            },
        ))
    }

    pub fn unsaved(&self) -> bool {
        self.owner.dirty() && self.owner.revision() > 0
    }

    /// Lets agents reach this tab's document.
    pub fn serve(&mut self) {
        match ink_agent::serve_with(self.owner.clone(), &self.pipe, self.access.clone()) {
            Ok(server) => {
                server.set_naming(crate::settings::prefs().naming());
                self.server = Some(server);
            }
            Err(error) => self.fail("Agents can’t connect", format!("{error:#}")),
        }
    }

    /// Every page. Saving, exporting a whole design and lookups across pages start here.
    pub fn full(&self) -> &Arc<Document> {
        &self.full
    }

    /// The published scene includes other pages, without previews, states or motion.
    pub fn resting_node(&self, id: &str) -> Option<&Node> {
        self.full_scene
            .get(id)
            .map(|item| &*item.node)
            .or_else(|| self.expanded_document().nodes.get(id))
    }

    /// Build the complete node map only when an operation needs the whole design.
    pub fn expanded_document(&self) -> &Arc<Document> {
        self.full_scene.expanded().unwrap_or(&self.full)
    }

    // Pages

    /// Shows another page. False when it does not exist, or when a draft on this page lost to a
    /// newer edit and needs attention first.
    pub fn show_page(&mut self, id: &str) -> bool {
        if self.page_id == id {
            return true;
        }
        if !self.full.has_page(id) || !self.finish_drafts() {
            return false;
        }
        self.turn_to(id);
        true
    }

    fn turn_to(&mut self, id: &str) {
        crate::canvas::cancel(self);
        self.cameras.insert(self.page_id.clone(), self.view.camera);
        self.page_id = id.to_owned();
        self.renderer = Renderer::new(self.link.clone());
        self.selection.clear();
        self.spacing = Default::default();
        self.drafts.clear();
        self.pen = None;
        self.editing = None;
        self.writing = None;
        self.renaming = None;
        self.drop = None;
        self.hover = Hover::default();
        self.following = None;
        self.adopt(self.owner.snapshot());
        match self.cameras.get(id) {
            Some(camera) => self.view.camera = *camera,
            None => {
                self.fitted = false;
                self.resized(self.view.size);
            }
        }
        crate::tabs::switched(self);
    }

    /// Goes to a layer's page, selects the layer and brings it into view.
    pub fn reveal_layer(&mut self, id: &str) -> bool {
        // A layer inside an instance is on the instance's page.
        let root = id.split('/').next().unwrap_or(id);
        let Some(page) = self.full.page_of(root).map(str::to_owned) else {
            return false;
        };
        if !self.show_page(&page) || self.committed.node(id).is_none() {
            return false;
        }
        let ids = vec![id.to_owned()];
        self.select(ids.clone());
        self.zoom_to(Some(&ids), 1.);
        true
    }

    /// Lays the page out again from the newest document.
    pub fn reload(&mut self) {
        self.adopt(self.owner.snapshot());
    }

    /// The page in the state that is being edited. Edits end with a state that is gone, because
    /// they would change the layers themselves.
    fn pose(&mut self, page: Shown) -> Shown {
        use crate::prototype::posing;
        if let Some(posed) = posing::posed(self, &page) {
            return posed;
        }
        if posing::forget(self) {
            let writing = self.writing.take();
            let busy = writing.is_some() || self.is_previewing() || !self.drafts.is_empty();
            crate::canvas::cancel(self);
            crate::appearance::reset(self);
            self.nudge = None;
            self.drafts.clear();
            if busy {
                let typed = writing.and_then(|writing| writing.unsaved());
                self.say(
                    crate::settings::t("The state you were editing is gone"),
                    typed.unwrap_or_default(),
                );
            }
        }
        page
    }

    fn adopt(&mut self, snapshot: Snapshot) {
        let lost = !snapshot.document.has_page(&self.page_id);
        if lost {
            self.lose_page(&snapshot.document);
        }
        let next = page_of(&snapshot, &self.page_id);
        let next = self.pose(next);
        let next = crate::motion::autokey::pose(self, next);
        let previous = std::mem::replace(&mut self.committed, next);
        let full = std::mem::replace(&mut self.full, snapshot.document);
        let scene = std::mem::replace(&mut self.full_scene, snapshot.scene);
        self.renderer.discard((previous, full, scene));
        self.history = snapshot.history;
        self.pins.update(&self.full);
        self.changes = snapshot.changes;
        self.meet(snapshot.presence);
        if lost {
            crate::tabs::switched(self);
        }
        self.generation += 1;
        let shown = &self.committed;
        let count = self.selection.len();
        self.selection.retain(|id| shown.node(id).is_some());
        if self.selection.len() != count || lost {
            self.spacing = Default::default();
        }
        if self
            .editing
            .as_ref()
            .is_some_and(|e| shown.node(&e.id).is_none())
        {
            self.editing = None;
        }
        let gone = self
            .writing
            .take_if(|writing| shown.node(&writing.id).is_none());
        if let Some(writing) = gone {
            self.cancel_preview();
            if let Some(typed) = writing.unsaved() {
                self.fail("The layer you were typing in was deleted", typed);
            }
        }
        if !self.fitted {
            self.resized(self.view.size);
        }
        crate::inspector::tidy::discard_stale(self);
        // An edit in progress is shown over the newest document, not the one it began on.
        if !self.latest.is_empty() {
            self.pending = Some(self.latest.clone());
        }
        crate::inspector::refresh(self);
    }

    /// Moves to the page beside one that was deleted.
    fn lose_page(&mut self, document: &Document) {
        let gone = std::mem::take(&mut self.page_id);
        let at = self.full.pages.iter().position(|page| page.id == gone);
        let name = at.map_or("The page".into(), |at| {
            format!("“{}”", self.full.pages[at].name)
        });
        let next = at.unwrap_or(0).min(document.pages.len().saturating_sub(1));
        self.page_id = document
            .pages
            .get(next)
            .map_or_else(|| first_page(document), |page| page.id.clone());
        self.cameras.remove(&gone);
        self.renderer = Renderer::new(self.link.clone());
        self.gesture = Gesture::Idle;
        self.guides.clear();
        self.cancel_preview();
        self.nudge = None;
        self.pen = None;
        self.fitted = false;
        self.say(format!("{name} was deleted"), "");
    }

    fn meet(&mut self, presence: Vec<Presence>) {
        self.colors.update(&self.owner, &presence);
        self.names.extend(names(&presence));
        self.presence = presence;
    }

    pub fn shown(&self) -> &Shown {
        self.preview.as_ref().unwrap_or(&self.committed)
    }

    /// The document without the edit in progress.
    pub fn committed(&self) -> &Shown {
        &self.committed
    }

    pub fn revision(&self) -> u64 {
        self.committed.document.revision
    }

    pub fn file_name(&self) -> String {
        match self.owner.path() {
            Some(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            None => self.full.name.clone(),
        }
    }

    /// The selected layer, when there is exactly one.
    pub fn single(&self) -> Option<&str> {
        match self.selection.as_slice() {
            [id] => Some(id),
            _ => None,
        }
    }

    pub fn select(&mut self, ids: Vec<String>) {
        if self.selection == ids {
            return;
        }
        self.finish_drafts();
        self.browser.leave();
        // A field that keeps focus starts over on the new selection.
        self.drafts.clear();
        self.grab = None;
        self.selection = ids;
        self.spacing = Default::default();
        if self
            .editing
            .as_ref()
            .is_some_and(|e| !self.selection.contains(&e.id))
        {
            self.editing = None;
        }
        if matches!(self.open, Some(Open::Select(_))) {
            self.open = None;
        }
        crate::inspector::refresh(self);
    }

    /// Whether any part of an area of the design shows beside what covers the canvas.
    pub fn sees(&self, area: Rect) -> bool {
        let [x, y, w, h] = self.view.rect(area);
        let [l, t, r, b] = self.insets();
        x + w > l && y + h > t && x < self.view.size[0] - r && y < self.view.size[1] - b
    }

    pub fn bounds(&self, ids: &[String]) -> Option<Rect> {
        union(
            ids.iter()
                .filter_map(|id| self.shown().item(id))
                .map(|item| item.bounds),
        )
    }

    // Editing

    /// Commits commands as one undo step. Reports a conflict instead of overwriting it.
    pub fn apply(&mut self, label: &str, commands: Vec<Command>) -> bool {
        self.settle_nudge();
        let base = self.revision();
        self.apply_from(base, label, commands)
    }

    /// Commits an edit that began at `base`, so changes made since then can conflict with it.
    pub fn apply_from(&mut self, base: u64, label: &str, commands: Vec<Command>) -> bool {
        self.drop_preview();
        if commands.is_empty() {
            self.generation += 1;
            return false;
        }
        let Some(commands) = self.divert(commands) else {
            return false;
        };
        if commands.is_empty() {
            self.reload();
            return true;
        }
        self.commit(base, label, commands)
    }

    /// The gap depends on every layer in the selection, including those that don't move.
    pub fn apply_spacing(&mut self, base: u64, label: &str, commands: Vec<Command>) -> bool {
        self.cancel_preview();
        if commands.is_empty() {
            return true;
        }
        let Some(commands) = self.divert(commands) else {
            return false;
        };
        !commands.is_empty() && self.commit_exact(base, label, commands)
    }

    fn drop_preview(&mut self) {
        self.preview = None;
        self.pending = None;
        self.latest.clear();
        self.grab = None;
    }

    /// `apply_from` for commands that already say whether they are about the state on screen.
    pub fn commit(&mut self, base: u64, label: &str, commands: Vec<Command>) -> bool {
        self.commit_batch(base, label, commands, false)
    }

    /// Commits edits that come from outside this window. Like an agent's, they leave whatever the
    /// person here is typing or dragging alone.
    pub fn commit_beside(
        &mut self,
        author: &str,
        base: u64,
        label: &str,
        commands: Vec<Command>,
    ) -> Result<(), String> {
        let batch = Batch {
            author: author.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            base_revision: base,
            label: label.into(),
            commands,
        };
        let result = self.owner.apply_on(&self.page_id, batch);
        self.adopt(self.owner.snapshot());
        result.map(drop).map_err(|failure| failure.message)
    }

    /// A preview can depend on properties outside the edited layers. Never rebase it.
    pub fn commit_exact(&mut self, base: u64, label: &str, commands: Vec<Command>) -> bool {
        self.settle_nudge();
        self.commit_batch(base, label, commands, true)
    }

    pub fn tidy_selection(&mut self, base: u64, commands: Vec<Command>) -> bool {
        self.cancel_preview();
        if commands.is_empty() {
            return true;
        }
        let Some(commands) = self.divert(commands) else {
            return false;
        };
        !commands.is_empty() && self.commit_exact(base, "Tidy up", commands)
    }

    fn commit_batch(
        &mut self,
        base: u64,
        label: &str,
        commands: Vec<Command>,
        exact: bool,
    ) -> bool {
        self.drop_preview();
        let batch = Batch {
            author: HUMAN.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            base_revision: base,
            label: label.into(),
            commands,
        };
        let bound = crate::design::tokens::before(self, &batch.commands);
        let kept = if exact {
            let result = self.owner.apply_current(&self.page_id, batch, None);
            self.finish(result, None)
        } else {
            let result = self.owner.apply_on(&self.page_id, batch.clone());
            self.finish(result, Some((batch.label, batch.commands)))
        };
        if kept {
            crate::design::tokens::after(self, bound);
        }
        kept
    }

    /// Edits for the state on screen, compared with the newest version of it. Nothing when that
    /// state is gone.
    fn divert(&mut self, commands: Vec<Command>) -> Option<Vec<Command>> {
        use crate::prototype::posing;
        crate::motion::autokey::hold(self);
        if posing::current(self).is_some() && self.owner.revision() != self.revision() {
            self.reload();
            if posing::current(self).is_none() {
                self.say(crate::settings::t("The state you were editing is gone"), "");
                return None;
            }
        }
        let commands = posing::divert(self, commands);
        Some(crate::motion::autokey::divert(self, commands))
    }

    pub fn apply_current(&mut self, page: &str, batch: Batch, idle: Option<&str>) -> bool {
        let result = self.owner.apply_current(page, batch, idle);
        self.finish(result, None)
    }

    fn finish(
        &mut self,
        result: Result<Change, Failure>,
        retry: Option<(String, Vec<Command>)>,
    ) -> bool {
        let page = self.page_id.clone();
        self.adopt(self.owner.snapshot());
        let Err(failure) = result else { return true };
        use crate::settings::{t, tf};
        let detail = failure
            .conflicts
            .first()
            .map(|conflict| {
                let name = self
                    .committed
                    .node(&conflict.id)
                    .map_or(conflict.id.as_str(), |n| n.name.as_str());
                let current = conflict.current.to_string();
                let current = if current.len() > 48 {
                    t("a newer value").into()
                } else {
                    current
                };
                let field = conflict.field.replace('_', " ");
                let mut detail = tf("{0}: {1} is now {2}", &[name, &field, &current]);
                if let Some(revision) = conflict.revision {
                    if let Some(change) = self.changes.iter().find(|c| c.revision == revision) {
                        detail
                            .push_str(&format!(", {}", crate::chrome::name(self, &change.author)));
                    }
                    detail.push_str(&tf(", revision {0}", &[&revision.to_string()]));
                }
                detail
            })
            .unwrap_or_default();
        let retry = retry
            .filter(|_| !failure.conflicts.is_empty() && page == self.page_id)
            .map(|(label, commands)| Retry {
                id: uuid::Uuid::new_v4(),
                page,
                revision: failure.revision,
                label,
                commands,
                conflicts: failure.conflicts,
                show_both: false,
            });
        self.notice = Some(Notice {
            title: failure.message,
            detail,
            error: true,
            retry,
            import: None,
            watch: None,
            offer: None,
            hovered: false,
            until: None,
        });
        false
    }

    /// Commits whatever is being typed or nudged. False when any of it lost to a newer edit.
    pub fn finish_drafts(&mut self) -> bool {
        self.settle_nudge();
        let field = crate::inspector::commit_drafts(self);
        // These fields belong to the window, so they hold nothing of a tab in the background.
        let paint = crate::tabs::is_background(self) || crate::appearance::commit_drafts(self);
        let page = crate::tabs::is_background(self) || crate::tabs_pages::finish_naming(self);
        let text = crate::canvas::finish_writing(self);
        let name = crate::layers::finish_rename(self);
        crate::prototype::finish_typing(self);
        field && paint && page && text && name
    }

    pub fn replay_task(&mut self, id: &str, base: u64, action: ink_engine::TaskAction) {
        if !self.finish_drafts() {
            return;
        }
        let result = self.owner.replay_task(
            HUMAN,
            &uuid::Uuid::new_v4().to_string(),
            id,
            base,
            action,
            true,
        );
        self.finish(result, None);
    }

    pub fn undo(&mut self, target: Option<u64>) {
        self.finish_drafts();
        let result = self
            .owner
            .undo(HUMAN, &uuid::Uuid::new_v4().to_string(), target, true);
        self.replayed(result, target);
    }

    pub fn redo(&mut self, target: Option<u64>) {
        self.finish_drafts();
        let result = self
            .owner
            .redo(HUMAN, &uuid::Uuid::new_v4().to_string(), target, true);
        self.replayed(result, target);
    }

    /// Shows the page an undone or repeated edit was on.
    fn replayed(&mut self, result: Result<Change, Failure>, target: Option<u64>) {
        if let (Some(target), Err(failure)) = (target, &result)
            && crate::extensions::history::explain(self, target, failure)
        {
            self.adopt(self.owner.snapshot());
            return;
        }
        let page = result.as_ref().ok().map(|change| change.page_id.clone());
        if self.finish(result, None)
            && let Some(page) = page
        {
            self.show_page(&page);
        }
    }

    /// Shows commands on the canvas without committing them.
    pub fn preview(&mut self, commands: Vec<Command>) {
        crate::motion::autokey::hold(self);
        self.latest.clone_from(&commands);
        self.pending = Some(commands);
    }

    pub fn is_previewing(&self) -> bool {
        !self.latest.is_empty()
    }

    /// A preview with its own Apply button must never become a canvas gesture's commands.
    pub fn preview_still(&mut self, commands: Vec<Command>) -> Option<Arc<Document>> {
        if self.is_previewing() || self.preview.is_some() {
            return None;
        }
        let shown = self.preview_commands(commands)?;
        let document = shown.document.clone();
        self.preview = Some(shown);
        self.generation += 1;
        crate::inspector::refresh(self);
        Some(document)
    }

    /// Ends the preview and returns the commands that made it.
    pub fn take_preview(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.latest)
    }

    pub fn cancel_preview(&mut self) {
        self.latest.clear();
        self.pending = None;
        self.grab = None;
        if self.preview.take().is_some() {
            self.generation += 1;
            crate::inspector::refresh(self);
        }
    }

    fn build_preview(&mut self) -> bool {
        let Some(commands) = self.pending.take() else {
            return false;
        };
        self.preview = self.preview_commands(commands);
        if let Some(shown) = &mut self.preview {
            Arc::make_mut(&mut shown.scene).keep_pictures(&self.committed.scene);
        }
        if let Some(shown) = &mut self.preview
            && !shown.scene.shows_models_like(&self.committed.scene)
        {
            // Drawing a 3D model well takes longer than a frame.
            Arc::make_mut(&mut shown.scene).hurry();
        }
        self.generation += 1;
        crate::inspector::refresh(self);
        true
    }

    fn preview_commands(&self, commands: Vec<Command>) -> Option<Shown> {
        if commands.is_empty() {
            return None;
        }
        let shown = &self.committed;
        if shown.pose.is_none()
            && matches!(self.gesture, Gesture::Move { .. })
            && let Some(scene) = shown.scene.preview_move(&shown.document, &commands)
        {
            return Some(Shown::new(shown.document.clone(), Arc::new(scene)));
        }
        let commands = crate::prototype::posing::divert(self, commands);
        let commands = crate::motion::autokey::divert(self, commands);
        if commands.is_empty() {
            return None;
        }
        let batch = Batch {
            author: HUMAN.into(),
            request_id: "preview".into(),
            base_revision: self.revision(),
            label: String::new(),
            commands,
        };
        let mut engine = Engine::new((*self.full).clone()).ok()?;
        engine.apply_on(&self.page_id, batch).ok()?;
        let document = Arc::new(engine.document().page_view(&self.page_id).ok()?);
        let page = crate::prototype::posing::layout(self, document);
        Some(crate::motion::autokey::preview(self, page))
    }

    /// Commands that set properties on a layer, wherever they are stored.
    pub fn set(&self, id: &str, fields: Patch) -> Vec<Command> {
        if let Some((instance, target)) = id.split_once('/') {
            return vec![Command::Override {
                id: instance.into(),
                target: target.into(),
                patch: fields,
            }];
        }
        let master = self
            .committed
            .document
            .nodes
            .get(id)
            .filter(|n| n.kind == Kind::Instance)
            .and_then(|n| n.master.clone());
        let Some(master) = master else {
            return vec![Command::Update {
                id: id.into(),
                patch: fields,
            }];
        };
        let (own, inherited): (Patch, Patch) =
            fields.into_iter().partition(|(key, _)| instance_owns(key));
        let mut commands = vec![];
        if !own.is_empty() {
            commands.push(Command::Update {
                id: id.into(),
                patch: own,
            });
        }
        if !inherited.is_empty() {
            commands.push(Command::Override {
                id: id.into(),
                target: master,
                patch: inherited,
            });
        }
        commands
    }

    /// Moves the selection by whole steps. Repeats within a moment become one undo step.
    pub fn nudge(&mut self, by: Point, now: f64) {
        let total = self.nudge.map_or(by, |(sum, _)| Point {
            x: sum.x + by.x,
            y: sum.y + by.y,
        });
        self.nudge = Some((total, now + 0.4));
        self.preview(crate::edit::translate(self, &self.selection, total));
    }

    pub fn settle_nudge(&mut self) {
        crate::appearance::settle_zoom(self);
        if let Some((by, _)) = self.nudge.take() {
            let commands = crate::edit::translate(self, &self.selection, by);
            self.apply("Move", commands);
        }
    }

    // Messages

    pub fn say(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.notice = Some(Notice {
            title: title.into(),
            detail: detail.into(),
            error: false,
            retry: None,
            import: None,
            watch: None,
            offer: None,
            hovered: false,
            until: None,
        });
    }

    /// Adds a button to the message that was just said.
    pub fn offer(&mut self, offer: Offer) {
        if let Some(notice) = &mut self.notice {
            notice.offer = Some(offer);
        }
    }

    pub fn fail(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.notice = Some(Notice {
            title: title.into(),
            detail: detail.into(),
            error: true,
            retry: None,
            import: None,
            watch: None,
            offer: None,
            hovered: false,
            until: None,
        });
    }

    // View

    fn right_panel(&self) -> Option<place::Right> {
        if self.at_home {
            None
        } else if crate::browser::panel::is_open(self) {
            Some(crate::browser::panel::room())
        } else if self.inspector_open || crate::extensions::drawer_open(self) {
            Some(crate::extensions::right_room(self))
        } else {
            None
        }
    }

    pub fn layers_visible(&self) -> bool {
        self.layers_open
            && !self.at_home
            && place::Window::fits_layers(
                self.view.size[0],
                self.right_panel(),
                crate::browser::panel::is_expanded(self),
            )
    }

    fn window(&self, expanded: bool) -> place::Window {
        place::Window {
            wet: crate::theme::ink().wet.is_some(),
            size: self.view.size,
            left: (self.layers_open && !self.at_home).then(crate::settings::layers_width),
            right: self.right_panel(),
            expanded,
            timeline: crate::motion::timeline::is_shown(self),
            pins: crate::settings::toolbar::pinned_count(),
            tabs: self.window_labels.get()[0],
            page: self.window_labels.get()[1],
            controls: self.window_controls.get(),
            message: crate::chat::message_box_height(self),
            conversation: crate::chat::card_request(self),
        }
    }

    /// Where the panels are.
    pub fn place(&self) -> place::Place {
        self.window(crate::browser::panel::is_expanded(self))
            .place()
    }

    /// How wide the left panel is while it is open.
    pub fn layers_width(&self) -> f32 {
        let mut window = self.window(crate::browser::panel::is_expanded(self));
        window.left = Some(crate::settings::layers_width());
        window.place().left_width
    }

    /// What the floating panels cover: left, top, right, bottom. An expanded browser covers the
    /// canvas for a while, so what is fitted meanwhile goes where the canvas comes back.
    pub fn insets(&self) -> [f32; 4] {
        self.window(false).place().insets
    }

    /// About how much a tab of the left panel gets, between its header and the message box.
    pub fn left_body(&self) -> f32 {
        let column = self.place().column();
        (column - 48. - crate::widgets::PANEL_HEADER - crate::chat::message_box_height(self))
            .max(80.)
    }

    /// The most a right panel's content can take, under its header.
    pub fn right_panel_room(&self) -> f32 {
        let taken = crate::widgets::PANEL_HEADER + crate::chrome::right_header_space(self);
        (self.view.size[1] - taken).max(80.)
    }

    pub fn right_panel_height(&self) -> f32 {
        self.right_panel_room().max(crate::widgets::MIN_RIGHT_BODY)
    }

    pub fn zoom_to(&mut self, ids: Option<&[String]>, limit: f32) {
        let mut insets = self.insets();
        let area = match ids {
            Some(ids) => self.bounds(ids),
            None => {
                let artwork = self.bounds(&self.shown().document.roots);
                let drafts = union(crate::chat::previews::bounds(self));
                if drafts.is_some() {
                    insets[1] += 28.;
                    insets[3] += 48.;
                }
                union(artwork.into_iter().chain(drafts))
            }
        };
        if let Some(area) = area {
            self.view.camera = self.view.fit(area, insets, limit);
        }
        self.following = None;
    }

    /// Keep a previously visible design in view without undoing a manual zoom or follow.
    pub fn refit_if_needed(&mut self, before: [f32; 4]) {
        let after = self.insets();
        if self.following.is_some() || !self.fitted || before == after {
            return;
        }
        let [width, height] = self.view.size;
        let artwork = self.bounds(&self.shown().document.roots);
        for area in [artwork, self.bounds(&self.selection)]
            .into_iter()
            .flatten()
        {
            let [x, y, w, h] = self.view.rect(area);
            let fits = |[l, t, r, b]: [f32; 4]| {
                x >= l - 1. && y >= t - 1. && x + w <= width - r + 1. && y + h <= height - b + 1.
            };
            if fits(before) && !fits(after) {
                self.view.camera = self.view.fit(area, after, self.view.camera.zoom);
                break;
            }
        }
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let [left, top, right, bottom] = self.insets();
        let [w, h] = self.view.size;
        let middle = [(left + w - right) / 2., (top + h - bottom) / 2.];
        self.set_camera(self.view.zoom_at(middle, self.view.camera.zoom * factor));
    }

    /// Moves the camera by hand, which stops following someone else's.
    pub fn set_camera(&mut self, camera: Camera) {
        self.view.camera = camera;
        self.following = None;
    }

    pub fn restore_camera(&mut self, camera: Camera) {
        self.fitted = true;
        self.set_camera(camera);
    }

    pub fn resized(&mut self, size: [f32; 2]) {
        self.view.size = size;
        if !self.fitted && size[0] > 0. {
            self.fitted = true;
            self.zoom_to(None, 1.);
        }
    }

    pub fn is_drawn(&self) -> bool {
        !crate::tabs::is_opening(self)
            && !crate::interchange::busy(self)
            && !crate::appearance::loading_images(self)
            && crate::prototype::is_drawn(self)
            && (self.at_home || self.is_artwork_drawn())
    }

    fn is_artwork_drawn(&self) -> bool {
        // The next picture is always on its way while something moves.
        if crate::motion::is_running(self) {
            return self.renderer.active();
        }
        self.renderer.ready(self.view, crate::motion::current(self))
    }

    /// Counts the changes to what the canvas shows.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Brings the artwork up to date. True when the canvas has to be put together again.
    fn draw(&mut self, now: f64, tx: &mut Tx) -> Result<bool, String> {
        let (scene, number) = crate::motion::picture(self, now, tx);
        self.renderer
            .update(&mut self.view, &scene, number, now, tx)
    }

    fn present(&mut self) {
        let presence = Presence {
            page_id: self.page_id.clone(),
            cursor: self.ext.canvas_tools.cursor(),
            session: HUMAN.into(),
            name: "You".into(),
            selection: self.selection.clone(),
            camera: self.view.camera,
            human: true,
            ..Presence::default()
        };
        if self.presented.as_ref() != Some(&presence) {
            self.owner.present(presence.clone());
            self.presented = Some(presence);
        }
    }
}

fn names(presence: &[Presence]) -> HashMap<String, String> {
    presence
        .iter()
        .map(|p| (p.session.clone(), p.name.clone()))
        .collect()
}

/// Runs before every frame and four times a second while idle, since presence has no event.
pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for job in s.link.take() {
        job(s, tx);
        changed = true;
    }

    if s.owner.revision() != s.revision() {
        s.adopt(s.owner.snapshot());
        changed = true;
    } else if let Some((version, present)) = s.owner.presence_since(s.seen_presence) {
        s.seen_presence = version;
        // The user's own cursor moves without anything to draw again.
        let other = |p: &&Presence| p.session != HUMAN;
        if s.presence
            .iter()
            .filter(other)
            .ne(present.iter().filter(other))
        {
            s.meet(present);
            // Rune lands what no input here caused at once, and agents' pointers should glide.
            tx.animated();
            changed = true;
        } else {
            s.presence = present;
        }
    }
    if crate::extensions::history_open(s)
        && crate::tabs::status(s).is_some_and(|last| last.place != s.owner.status().place)
    {
        crate::tabs_home::checkpoints::refresh(s);
    }
    changed |= crate::tabs::watch(s);
    crate::tabs::dev::poll(s);
    changed |= crate::extensions::poll(s, now, tx);
    changed |= crate::requests::changes::poll(s);
    tx.wake_after_key(PRESENCE, PRESENCE_POLL);

    if let Some((_, due)) = s.nudge {
        if now >= due {
            s.settle_nudge();
            changed = true;
        } else {
            tx.wake_at(due);
        }
    }
    changed |= s.build_preview();

    if let Some(session) = s.following.clone() {
        changed |= follow(s, &session);
    }

    // Several imports can finish out of order. Ask only when their tab is in front.
    let can_ask = !s.at_home && s.confirm.is_none() && !crate::tabs::is_opening(s);
    if can_ask
        && let Some(import) = s.notice.as_mut().and_then(|notice| notice.import.as_mut())
        && std::mem::take(&mut import.ask)
    {
        crate::appearance::review_images(s);
        changed = true;
    }

    changed |= crate::figma_sync::review::ask_again(s);
    // Something that needs an answer stays until it has one.
    if let Some(notice) = &mut s.notice
        && notice.retry.is_none()
        && !matches!(notice.offer, Some(Offer::FigmaReview))
        && (notice.import.is_none() || (can_ask && s.confirm.is_none()))
    {
        let lasts = notice.error
            || notice.import.is_some()
            || notice.watch.is_some()
            || notice.offer.is_some();
        let seconds = match notice.offer {
            Some(Offer::Figma(_)) => crate::figma_sync::ASKS_FOR.as_secs_f64(),
            _ if lasts => 12.,
            _ if crate::theme::ink().wet.is_some() => 4.2,
            _ => 4.,
        };
        if !matches!(notice.offer, Some(Offer::Figma(_)))
            && crate::theme::ink().wet.is_some()
            && (notice.hovered || tx.focus_within("notice"))
        {
            notice.until = None;
        } else if now >= *notice.until.get_or_insert(now + seconds) {
            s.notice = None;
            changed = true;
        } else if let Some(until) = notice.until {
            tx.wake_at(until);
        }
    }

    if s.at_home {
        return changed | s.home.poll(now, tx);
    }
    s.present();
    match s.draw(now, tx) {
        // Only the canvas shows it, so the rest of the window can stay as it is.
        Ok(true) if !changed => changed = !crate::chrome::refresh_canvas(s),
        Ok(_) => {}
        Err(error) => {
            s.fail("The canvas couldn’t be drawn", error);
            changed = true;
        }
    }
    crate::overlay::activity::paint(s, now, tx);
    changed
}

/// Keeps the view on what another participant is looking at. True when the view moved.
fn follow(s: &mut Ink, session: &str) -> bool {
    let Some(leader) = s.presence.iter().find(|p| p.session == session).cloned() else {
        s.following = None;
        return true;
    };
    let mut moved = false;
    if leader.page_id != s.page_id && s.full.has_page(&leader.page_id) {
        if !s.show_page(&leader.page_id) {
            s.following = None;
            return true;
        }
        s.following = Some(session.to_owned());
        moved = true;
    }
    // An agent that never set a camera is followed by what it works on.
    let camera = if leader.camera != Camera::default() {
        Some(leader.camera)
    } else {
        s.bounds(&leader.selection)
            .map(|area| s.view.fit(area, s.insets(), 1.))
    };
    if let Some(camera) = camera.filter(|camera| *camera != s.view.camera) {
        s.view.camera = camera;
        moved = true;
    }
    moved
}
