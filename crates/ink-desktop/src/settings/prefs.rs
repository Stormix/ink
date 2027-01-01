//! What the editor remembers between runs, shared by every tab and window in this process.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};

use super::themes::Book;
use ink_voice::words::Word;
use rune::prefs::Prefs as Store;
use serde::{Deserialize, Serialize};

const APP: &str = "dev.ink.editor";

pub const LAYERS_WIDTH: [f32; 2] = crate::chat::place::LEFT;
pub const INSPECTOR_WIDTH: [f32; 2] = [crate::chat::place::INSPECTOR, 480.];
pub const BROWSER_WIDTH: [f32; 2] = crate::browser::panel::WIDTH;
pub const SCROLL_SPEED: [f32; 2] = [0.25, 3.];
pub const NUDGE: [f32; 2] = [0.01, 1000.];

/// A choice with a fixed set of saved names.
macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $($(#[$d:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name { $($(#[$d])* $variant),+ }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub(super) fn name(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }

            pub(super) fn named(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|choice| choice.name() == text)
            }
        }
    };
}

choice!(Keymap {
    #[default]
    Ink = "ink",
    Figma = "figma",
    Illustrator = "illustrator",
    Photoshop = "photoshop",
    Pencil = "pencil",
});

/// Preset name, then command ID. An empty binding explicitly clears a preset shortcut.
pub(super) type Overrides = BTreeMap<String, BTreeMap<String, String>>;

choice!(NameStyle {
    Client = "client",
    #[default]
    Design = "design",
    People = "people",
    Colours = "colours",
    Animals = "animals",
    Space = "space",
    Custom = "custom",
});

impl NameStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Client => "Client name",
            Self::Design => "Design",
            Self::People => "People",
            Self::Colours => "Colors",
            Self::Animals => "Animals",
            Self::Space => "Space",
            Self::Custom => "Custom",
        }
    }

    pub fn pool(self, custom: &str) -> &str {
        match self {
            Self::Client => "",
            Self::Design => {
                "Pixel, Glyph, Bézier, Kern, Hue, Raster, Spline, Vector, Dither, Ink, Nib, Font, Canvas, Type, Anchor, Mask"
            }
            Self::People => {
                "Milo, Ada, Felix, Nova, Sam, Quinn, Ren, Kai, Jules, Theo, Cleo, Drew, Ellis, Luca, Hana, Yuki"
            }
            Self::Colours => {
                "Amber, Mint, Cobalt, Rose, Indigo, Sage, Jade, Lilac, Plum, Teal, Violet, Gold, Ochre, Blue, Fern, Denim"
            }
            Self::Animals => {
                "Otter, Finch, Lynx, Badger, Fox, Robin, Hare, Wren, Koala, Panda, Seal, Gecko, Deer, Mole, Yak, Cat"
            }
            Self::Space => {
                "Nova, Orion, Vega, Luna, Comet, Atlas, Mars, Pluto, Titan, Eclipse, Sirius, Jupiter, Rigel, Io, Helix, Dione"
            }
            Self::Custom => custom,
        }
    }
}

choice!(Theme {
    System = "system",
    Light = "light",
    #[default]
    Dark = "dark",
});

choice!(Motion {
    #[default]
    System = "system",
    Reduced = "reduced",
    Full = "full",
});

choice!(
    /// What a mouse wheel does on the canvas without Ctrl.
    Wheel {
        #[default]
        Pan = "pan",
        Zoom = "zoom",
    }
);

choice!(
    /// How the shortcut for dictation works.
    Shortcut {
        #[default]
        Auto = "auto",
        Hold = "hold",
        Toggle = "toggle",
    }
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Microphone {
    pub id: String,
    /// Names it while it isn't connected.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub theme: Theme,
    pub keymap: Keymap,
    pub(super) overrides: Arc<Overrides>,
    pub providers: Vec<ink_provider::Provider>,
    pub favorite_models: Vec<(String, String)>,
    pub name_style: NameStyle,
    pub custom_names: String,
    pub allow_agent_names: bool,
    pub show_client: bool,
    /// Skills that come with Ink and that the user turned off for chat, by name.
    pub skills_off: Vec<String>,
    pub(super) colours: Arc<Book>,
    pub motion: Motion,
    pub layers_width: f32,
    pub inspector_width: f32,
    /// Whether chat takes one line while the left panel is hidden.
    pub chat_folded: bool,
    pub browser_width: f32,
    /// Whether a link pasted into chat opens in the browser.
    pub open_links: bool,
    /// Sites opened in the browser, latest first.
    pub recent_sites: Vec<String>,
    pub chat_height: Option<f32>,
    pub layers_open: bool,
    pub inspector_open: bool,
    /// The inspector shows only position, size and fill.
    pub compact: bool,
    /// Inspector sections shown as just their title.
    pub folded: Vec<String>,
    /// Sections that start folded and were opened.
    pub unfolded: Vec<String>,
    pub toolbar: Vec<String>,
    pub wheel: Wheel,
    pub scroll_speed: f32,
    /// Scrolling up zooms out.
    pub reverse_zoom: bool,
    pub momentum: bool,
    pub nudge_small: f32,
    pub nudge_large: f32,
    pub snap_layers: bool,
    pub snap_pixels: bool,
    pub pixel_grid: bool,
    rulers: bool,
    wet_rulers: bool,
    /// Whether windows start with a surface past sRGB. That blends in linear light.
    pub wide_colour: bool,
    pub autosave: bool,
    pub check_updates: bool,
    /// Whether an import may download open fonts that this computer lacks.
    pub download_fonts: bool,
    pub voice: bool,
    /// `None` follows the system.
    pub microphone: Option<Microphone>,
    pub shortcut: Shortcut,
    pub dictionary: Vec<Word>,
    pub cleanup: bool,
    pub ai_cleanup: bool,
    /// The first-run setup was shown. Saving this is what keeps it from showing again.
    pub welcomed: bool,
    /// The version that last ran, to say once that Ink was updated.
    pub seen_version: String,
    /// The crash report Ink last told the user about.
    pub seen_crash: String,
    /// The secret of the Figma plugin that was connected last. Empty without one.
    pub figma_token: String,
    /// Whether the Figma plugin may find this window.
    pub figma_listens: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            keymap: Keymap::default(),
            overrides: Arc::default(),
            providers: Vec::new(),
            favorite_models: Vec::new(),
            name_style: NameStyle::default(),
            custom_names: String::new(),
            allow_agent_names: true,
            show_client: true,
            skills_off: Vec::new(),
            colours: Arc::default(),
            motion: Motion::default(),
            layers_width: 264.,
            inspector_width: 272.,
            chat_folded: true,
            browser_width: 480.,
            open_links: true,
            recent_sites: Vec::new(),
            chat_height: None,
            layers_open: true,
            inspector_open: true,
            compact: false,
            folded: vec![],
            unfolded: vec![],
            toolbar: super::toolbar::defaults(),
            wheel: Wheel::default(),
            scroll_speed: 1.,
            reverse_zoom: false,
            momentum: true,
            nudge_small: 1.,
            nudge_large: 10.,
            snap_layers: true,
            snap_pixels: true,
            pixel_grid: true,
            rulers: false,
            wet_rulers: true,
            wide_colour: false,
            autosave: false,
            check_updates: true,
            download_fonts: true,
            voice: true,
            microphone: None,
            shortcut: Shortcut::default(),
            dictionary: Vec::new(),
            cleanup: true,
            ai_cleanup: false,
            welcomed: false,
            seen_version: String::new(),
            seen_crash: String::new(),
            figma_token: String::new(),
            figma_listens: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Bool(bool),
    Number(f32),
    Text(String),
    Colours(Arc<Book>),
}

impl Prefs {
    pub fn naming(&self) -> ink_agent::Naming {
        ink_agent::Naming::new(
            self.name_style.pool(&self.custom_names),
            self.allow_agent_names,
        )
    }

    pub fn show_rulers(&self) -> bool {
        if crate::theme::ink().wet.is_some() {
            self.wet_rulers
        } else {
            self.rulers
        }
    }

    pub fn set_rulers(&mut self, on: bool) {
        if crate::theme::ink().wet.is_some() {
            self.wet_rulers = on;
        } else {
            self.rulers = on;
        }
    }

    fn entries(&self) -> [(&'static str, Value); 51] {
        use Value::*;
        [
            ("agent_name_style", Text(self.name_style.name().into())),
            ("agent_custom_names", Text(self.custom_names.clone())),
            ("figma_token", Text(self.figma_token.clone())),
            ("figma_listens", Bool(self.figma_listens)),
            ("agent_allow_names", Bool(self.allow_agent_names)),
            ("agent_show_client", Bool(self.show_client)),
            (
                "skills_off",
                Text(serde_json::to_string(&self.skills_off).unwrap()),
            ),
            (
                "providers",
                Text(serde_json::to_string(&self.providers).unwrap()),
            ),
            (
                "favorite_models",
                Text(serde_json::to_string(&self.favorite_models).unwrap()),
            ),
            ("theme", Text(self.theme.name().into())),
            ("keymap", Text(self.keymap.name().into())),
            (
                "shortcut_overrides",
                Text(serde_json::to_string(&*self.overrides).unwrap()),
            ),
            ("colour_themes", Colours(self.colours.clone())),
            ("motion", Text(self.motion.name().into())),
            ("layers_width", Number(self.layers_width)),
            ("inspector_width", Number(self.inspector_width)),
            ("chat_folded", Bool(self.chat_folded)),
            ("browser_width", Number(self.browser_width)),
            ("open_links", Bool(self.open_links)),
            ("recent_sites", Text(self.recent_sites.join("\n"))),
            ("chat_height", Number(self.chat_height.unwrap_or_default())),
            ("layers_open", Bool(self.layers_open)),
            ("inspector_open", Bool(self.inspector_open)),
            ("compact_inspector", Bool(self.compact)),
            ("folded_sections", Text(self.folded.join("\n"))),
            ("unfolded_sections", Text(self.unfolded.join("\n"))),
            (
                "toolbar",
                Text(serde_json::to_string(&self.toolbar).unwrap()),
            ),
            ("wheel", Text(self.wheel.name().into())),
            ("scroll_speed", Number(self.scroll_speed)),
            ("reverse_zoom", Bool(self.reverse_zoom)),
            ("momentum", Bool(self.momentum)),
            ("nudge_small", Number(self.nudge_small)),
            ("nudge_large", Number(self.nudge_large)),
            ("snap_layers", Bool(self.snap_layers)),
            ("snap_pixels", Bool(self.snap_pixels)),
            ("pixel_grid", Bool(self.pixel_grid)),
            ("rulers", Bool(self.rulers)),
            ("wet_rulers", Bool(self.wet_rulers)),
            ("wide_colour", Bool(self.wide_colour)),
            ("autosave", Bool(self.autosave)),
            ("check_updates", Bool(self.check_updates)),
            ("download_fonts", Bool(self.download_fonts)),
            ("voice_input", Bool(self.voice)),
            (
                "voice_microphone",
                Text(serde_json::to_string(&self.microphone).unwrap()),
            ),
            ("voice_shortcut", Text(self.shortcut.name().into())),
            (
                "voice_dictionary",
                Text(serde_json::to_string(&self.dictionary).unwrap()),
            ),
            ("voice_cleanup", Bool(self.cleanup)),
            ("voice_ai_cleanup", Bool(self.ai_cleanup)),
            ("welcomed", Bool(self.welcomed)),
            ("seen_version", Text(self.seen_version.clone())),
            ("seen_crash", Text(self.seen_crash.clone())),
        ]
    }

    /// Reads what is there. Anything missing or out of range keeps its default.
    fn read(store: &Store) -> Self {
        let base = Self::default();
        let flag = |key: &str, base: bool| store.get(key).unwrap_or(base);
        let number = |key: &str, base: f32, [low, high]: [f32; 2]| {
            store
                .get::<f32>(key)
                .filter(|value| value.is_finite())
                .map_or(base, |value| value.clamp(low, high))
        };
        let text = |key: &str| store.get::<String>(key).unwrap_or_default();
        Self {
            name_style: NameStyle::named(&text("agent_name_style")).unwrap_or_default(),
            custom_names: text("agent_custom_names"),
            figma_token: text("figma_token"),
            figma_listens: flag("figma_listens", base.figma_listens),
            allow_agent_names: flag("agent_allow_names", base.allow_agent_names),
            show_client: flag("agent_show_client", base.show_client),
            skills_off: serde_json::from_str(&text("skills_off")).unwrap_or_default(),
            providers: serde_json::from_str(&text("providers")).unwrap_or_default(),
            favorite_models: serde_json::from_str(&text("favorite_models")).unwrap_or_default(),
            theme: Theme::named(&text("theme")).unwrap_or(base.theme),
            keymap: Keymap::named(&text("keymap")).unwrap_or(base.keymap),
            overrides: Arc::new(
                serde_json::from_str(&text("shortcut_overrides")).unwrap_or_default(),
            ),
            colours: Arc::new(Book::read(&text("colour_themes"))),
            motion: Motion::named(&text("motion")).unwrap_or(base.motion),
            layers_width: number("layers_width", base.layers_width, LAYERS_WIDTH),
            inspector_width: number("inspector_width", base.inspector_width, INSPECTOR_WIDTH),
            chat_folded: flag("chat_folded", base.chat_folded),
            browser_width: number("browser_width", base.browser_width, BROWSER_WIDTH),
            open_links: flag("open_links", base.open_links),
            recent_sites: text("recent_sites").lines().map(str::to_owned).collect(),
            chat_height: store
                .get::<f32>("chat_height")
                .filter(|height| height.is_finite() && *height > 0.),
            layers_open: flag("layers_open", base.layers_open),
            inspector_open: flag("inspector_open", base.inspector_open),
            compact: flag("compact_inspector", base.compact),
            folded: text("folded_sections").lines().map(str::to_owned).collect(),
            unfolded: text("unfolded_sections")
                .lines()
                .map(str::to_owned)
                .collect(),
            toolbar: serde_json::from_str(&text("toolbar")).unwrap_or(base.toolbar),
            wheel: Wheel::named(&text("wheel")).unwrap_or(base.wheel),
            scroll_speed: number("scroll_speed", base.scroll_speed, SCROLL_SPEED),
            reverse_zoom: flag("reverse_zoom", base.reverse_zoom),
            momentum: flag("momentum", base.momentum),
            nudge_small: number("nudge_small", base.nudge_small, NUDGE),
            nudge_large: number("nudge_large", base.nudge_large, NUDGE),
            snap_layers: flag("snap_layers", base.snap_layers),
            snap_pixels: flag("snap_pixels", base.snap_pixels),
            pixel_grid: flag("pixel_grid", base.pixel_grid),
            rulers: flag("rulers", base.rulers),
            wet_rulers: flag("wet_rulers", flag("rulers", base.wet_rulers)),
            wide_colour: flag("wide_colour", base.wide_colour),
            autosave: flag("autosave", base.autosave),
            check_updates: flag("check_updates", base.check_updates),
            // Someone who turned off the only other automatic request gets no new one.
            download_fonts: flag("download_fonts", flag("check_updates", base.download_fonts)),
            voice: flag("voice_input", base.voice),
            microphone: serde_json::from_str(&text("voice_microphone")).unwrap_or_default(),
            shortcut: Shortcut::named(&text("voice_shortcut")).unwrap_or(base.shortcut),
            dictionary: serde_json::from_str(&text("voice_dictionary")).unwrap_or_default(),
            cleanup: flag("voice_cleanup", base.cleanup),
            ai_cleanup: flag("voice_ai_cleanup", base.ai_cleanup),
            welcomed: flag("welcomed", base.welcomed),
            seen_version: text("seen_version"),
            seen_crash: text("seen_crash"),
        }
    }
}

static CURRENT: RwLock<Option<Arc<Prefs>>> = RwLock::new(None);
/// What was last sent to disk.
static SAVED: Mutex<Option<Arc<Prefs>>> = Mutex::new(None);
static FAILURES: Mutex<BTreeMap<&'static str, String>> = Mutex::new(BTreeMap::new());
static PENDING: AtomicUsize = AtomicUsize::new(0);
static FINISHED: AtomicUsize = AtomicUsize::new(0);

enum Write {
    Set(&'static str, Value),
    Flush(Sender<()>),
}

/// Writes one key at a time off the UI thread. The store merges with other Ink processes.
fn writer() -> &'static Sender<Write> {
    static WRITER: OnceLock<Sender<Write>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            let mut store = Store::open(APP);
            for write in receive {
                let (key, value) = match write {
                    Write::Set(key, value) => (key, value),
                    Write::Flush(done) => {
                        done.send(()).ok();
                        continue;
                    }
                };
                let result = match value {
                    Value::Bool(value) => store.set(key, &value),
                    Value::Number(value) => store.set(key, &value),
                    Value::Text(value) => store.set(key, &value),
                    Value::Colours(book) => store.set(key, &book.encode()),
                };
                finished(key, result.err().map(|error| error.to_string()));
            }
        });
        send
    })
}

/// Reads saved preferences. Call once, before the window opens.
pub fn load() {
    let prefs = Arc::new(Prefs::read(&Store::open(APP)));
    *SAVED.lock().unwrap() = Some(prefs.clone());
    *CURRENT.write().unwrap() = Some(prefs);
}

pub fn prefs() -> Arc<Prefs> {
    if let Some(prefs) = &*CURRENT.read().unwrap() {
        return prefs.clone();
    }
    Arc::default()
}

/// Changes preferences for now, such as during a drag. `change` saves them.
pub fn preview(edit: impl FnOnce(&mut Prefs)) {
    let mut next = (*prefs()).clone();
    edit(&mut next);
    *CURRENT.write().unwrap() = Some(Arc::new(next));
}

/// Changes preferences and saves the ones that differ.
pub fn change(edit: impl FnOnce(&mut Prefs)) {
    preview(edit);
    let next = prefs();
    let before = SAVED.lock().unwrap().replace(next.clone());
    let before = before.unwrap_or_default().entries();
    for ((key, value), (_, old)) in next.entries().into_iter().zip(before) {
        if value != old {
            PENDING.fetch_add(1, Ordering::Relaxed);
            if writer().send(Write::Set(key, value)).is_err() {
                finished(
                    key,
                    Some("The settings writer stopped. Restart Ink and try again.".into()),
                );
            }
        }
    }
}

/// Waits briefly for changes to reach the disk. Call before the window closes.
pub fn flush() {
    let (done, wait) = channel();
    if writer().send(Write::Flush(done)).is_ok() {
        wait.recv_timeout(Duration::from_secs(1)).ok();
    }
}

fn finished(key: &'static str, error: Option<String>) {
    let mut failures = FAILURES.lock().unwrap();
    if let Some(message) = error {
        failures.insert(key, message);
    } else {
        failures.remove(key);
    }
    PENDING.fetch_sub(1, Ordering::Release);
    FINISHED.fetch_add(1, Ordering::Release);
}

pub(super) fn saving() -> bool {
    PENDING.load(Ordering::Acquire) > 0
}

pub(super) fn writes_finished() -> usize {
    FINISHED.load(Ordering::Acquire)
}

/// A successful write to another key must not hide a failed preference.
pub fn failure() -> Option<String> {
    FAILURES.lock().unwrap().values().next().cloned()
}

/// Whether anything was ever saved.
pub fn exist() -> bool {
    rune::dirs::AppDirs::new(APP).is_some_and(|dirs| dirs.config().join("prefs.json").exists())
}
