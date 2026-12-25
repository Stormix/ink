//! Ink's look. Change the seed, the Blume Soft colours or the tokens here and every panel, control
//! and overlay follows.

mod css;
mod import;
mod roles;

use std::sync::{
    Arc, LazyLock, RwLock,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use rune::{Color, Shadow, TextStyle};
use rune_kit::{
    Kit, KitExt, MenuMetrics, PaletteSeed, PopupRowMetrics, RadioLook, Radius, SegmentedMetrics,
    legible_on_all,
};

pub use import::{Imported, MAX_THEME_BYTES, ThemeError};
use roles::{Role, Roles};

/// Where one appearance gets its colours.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Look {
    /// Blume Soft when dark, and Ink's own colours when light.
    #[default]
    Standard,
    /// Ink's original grey when dark. The same as `Standard` when light.
    Classic,
    Imported(Arc<Imported>),
}

/// The editor's colours. Documents keep their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looks {
    pub dark: Look,
    pub light: Look,
    /// Raises an imported dark theme's black surfaces to near-black.
    pub near_black: bool,
}

/// The default dark colours.
const BLUME_SOFT: &[(Role, u32)] = &[
    (Role::Canvas, 0x07070a),
    (Role::Chrome, 0x0a0a0d),
    (Role::Sidebar, 0x0a0a0d),
    (Role::SurfaceOverlay, 0x141518),
    (Role::ToolbarControl, 0x151619),
    (Role::Secondary, 0x1c1d20),
    (Role::Border, 0x202125),
    (Role::Input, 0x323336),
    (Role::Text, 0xe5e6ea),
    (Role::TextMuted, 0xafb0b5),
    (Role::IconMuted, 0x999a9e),
    (Role::Placeholder, 0xabacb0),
    (Role::Accent, 0x755ae4),
    (Role::AccentForeground, 0xffffff),
    (Role::Focus, 0x998cfc),
    (Role::SearchMatchActive, 0xe072ba),
    (Role::Error, 0xf27166),
    (Role::ErrorForeground, 0xfea69c),
    (Role::ErrorSurface, 0x22110f),
    (Role::Warning, 0xe072ba),
    (Role::WarningForeground, 0xf2a4d5),
    (Role::WarningSurface, 0x1f101a),
];

/// The canvas, surface and accent of each dark palette, to choose between them.
pub const BLUME_SWATCHES: [u32; 3] = [0x07070a, 0x141518, 0x755ae4];
pub const CLASSIC_SWATCHES: [u32; 3] = [0x17181b, 0x242528, 0x387ffc];

struct Current {
    looks: Looks,
    dark: Kits,
    light: Kits,
}

struct Kits {
    editor: Arc<Kit>,
    chat: Arc<Kit>,
    menu: Arc<Kit>,
    tabs: Arc<Kit>,
}

impl Current {
    fn active(&self) -> &Kits {
        if is_dark() { &self.dark } else { &self.light }
    }
}

static CURRENT: LazyLock<RwLock<Current>> = LazyLock::new(|| {
    let looks = Looks::default();
    RwLock::new(Current {
        dark: build(true, &looks),
        light: build(false, &looks),
        looks,
    })
});

/// Changes the editor's colours. Takes effect on the next frame.
pub fn apply(looks: &Looks) {
    if CURRENT.read().unwrap().looks == *looks {
        return;
    }
    let next = Current {
        dark: build(true, looks),
        light: build(false, looks),
        looks: looks.clone(),
    };
    *CURRENT.write().unwrap() = next;
}

static LIGHT: AtomicBool = AtomicBool::new(false);

/// Whether the editor is dark now. Documents keep their own colours either way.
pub fn is_dark() -> bool {
    !LIGHT.load(Relaxed)
}

/// Switches every panel, control and overlay. Takes effect on the next frame.
pub fn set_dark(dark: bool) {
    LIGHT.store(!dark, Relaxed);
}

/// The three colours the classic dark and the light kit are derived from.
fn seed(dark: bool) -> PaletteSeed {
    if dark {
        PaletteSeed {
            bg: Color::srgb(0x242528),
            fg: Color::srgb(0xeeeff1),
            accent: Color::srgb(0x89b7ff),
        }
    } else {
        PaletteSeed {
            bg: Color::srgb(0xfcfcfd),
            fg: Color::srgb(0x1d1f23),
            accent: Color::srgb(0x1f5fd0),
        }
    }
}

/// Participants' colours, on a dark or a light surface.
pub fn presence(dark: bool) -> [u32; 6] {
    if dark {
        [0xb8d2ff, 0x9cdcc6, 0xf5c78e, 0xe6b0dc, 0xd3d98c, 0xf2a59b]
    } else {
        [0x2b62c4, 0x17755a, 0x96570b, 0x9a3a86, 0x65700f, 0xb23a2a]
    }
}

/// Tokens the kit has no role for: the canvas, what is drawn over artwork, and participants.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    pub canvas: Color,
    /// The canvas grid, as bytes because it is drawn into a tile.
    pub dot: [u8; 3],
    pub dot_pitch: f32,
    pub frame_label: Color,
    /// Selection outlines and handles on artwork, saturated enough for light and dark documents.
    pub selection: Color,
    pub selection_fill: Color,
    pub handle: Color,
    pub handle_size: f32,
    pub measure: Color,
    pub on_measure: Color,
    pub guide: Color,
    /// Lines between document pixels at high zoom.
    pub pixel_grid: Color,
    pub component: Color,
    /// Behind the part of a name that matches a search.
    pub found: Color,
    /// The selected row in a list, and its text and icon.
    pub row: Color,
    pub on_row: Color,
    pub live: Color,
    /// Inspector field background.
    pub field: Color,
    pub presence: [Color; 6],
    pub on_presence: Color,
    /// Around a participant's marks, so that they show on artwork of any colour.
    pub presence_edge: Color,
    /// The cursor in Ink's mark, and its tip when the user works alone.
    pub paper: Color,
    pub tip: Color,
    pub gutter: f32,
    pub bar_height: f32,
    pub panel_title: TextStyle,
    pub tab_label: TextStyle,
    pub tab_active: TextStyle,
}

impl KitExt for Ink {
    fn derive(kit: &Kit) -> Self {
        // Each token reads (dark, light).
        let dark = kit.c.text_base.luminance() > kit.c.bg_base.luminance();
        let pick = |on_dark: u32, on_light: u32| Color::srgb(if dark { on_dark } else { on_light });
        Self {
            canvas: pick(0x17181b, 0xe9eaed),
            dot: if dark {
                [0x30, 0x31, 0x36]
            } else {
                [0xc6, 0xc8, 0xce]
            },
            dot_pitch: 24.0,
            frame_label: pick(0x9da1ab, 0x5c616b),
            selection: pick(0x387ffc, 0x1f6bf0),
            selection_fill: pick(0x387ffc, 0x1f6bf0).alpha(0.1),
            handle: kit.c.white,
            handle_size: 7.0,
            measure: Color::srgb(0x225fd1),
            on_measure: kit.c.white,
            guide: pick(0xff5c8a, 0xdf2560),
            pixel_grid: Color::srgb(0x808080).alpha(0.3),
            component: pick(0xb79cff, 0x7446d6),
            found: pick(0xf2c14e, 0xf5b915).alpha(if dark { 0.34 } else { 0.42 }),
            row: pick(0x2d405b, 0xd9e6fd),
            on_row: pick(0xd5e6ff, 0x133d86),
            live: pick(0x76d7ac, 0x18855a),
            field: pick(0x303135, 0xf0f1f4),
            presence: presence(dark).map(Color::srgb),
            on_presence: pick(0x1c2633, 0xffffff),
            presence_edge: pick(0x07070a, 0xffffff),
            paper: pick(0xf4f4f7, 0x07070a),
            tip: pick(0x998cfc, 0x755ae4),
            gutter: 18.0,
            bar_height: 50.0,
            panel_title: TextStyle::new(19., 650.).lh(25.),
            tab_label: TextStyle::new(13., 450.).lh(17.),
            tab_active: TextStyle::new(13., 650.).lh(17.),
        }
    }
}

/// The role colours to use, or `None` for the classic dark and the usual light.
fn roles(dark: bool, looks: &Looks) -> Option<Roles> {
    let look = if dark { &looks.dark } else { &looks.light };
    let imported = match look {
        Look::Standard => None,
        Look::Classic => return None,
        Look::Imported(theme) => theme.roles(dark),
    };
    let Some(roles) = imported else {
        return dark.then(|| Roles::of(BLUME_SOFT));
    };
    let roles = roles.clone().opaque(fallback(dark).bg);
    Some(if dark && looks.near_black {
        roles.near_black()
    } else {
        roles
    })
}

/// Stands in for the colours a theme leaves out.
fn fallback(dark: bool) -> PaletteSeed {
    if dark {
        Roles::of(BLUME_SOFT).seed(seed(true))
    } else {
        seed(false)
    }
}

fn build(dark: bool, looks: &Looks) -> Kits {
    let roles = roles(dark, looks);
    let mut kit = Kit::from_palette(match &roles {
        Some(roles) => roles.seed(fallback(dark)),
        None => seed(dark),
    });
    // A theme file can call itself dark and still have a light background.
    let look = if dark { &looks.dark } else { &looks.light };
    let dark = kit.dark;
    kit.radius = Radius {
        xs: 3.0,
        sm: 5.0,
        md: 7.0,
        lg: 10.0,
        xl: 13.0,
    };
    if let Some(roles) = &roles {
        roles.paint(&mut kit);
    } else {
        let muted = Color::srgb(if dark { 0xacafb6 } else { 0x5b6069 });
        kit.c.border_base = Color::srgb(if dark { 0x393b3e } else { 0xd9dbe0 });
        kit.c.text_muted = muted;
        kit.c.icon_muted = muted;
    }
    if !dark {
        kit.c.knob = kit.c.white;
        kit.c.knob_on = kit.c.white;
    }
    let wash = if dark { kit.c.white } else { kit.c.black };
    kit.c.hover = wash.alpha(if dark { 0.06 } else { 0.05 });
    kit.c.pressed = wash.alpha(if dark { 0.11 } else { 0.09 });
    kit.ty.ui = TextStyle::new(12.0, 400.0).lh(16.0);
    kit.ty.ui_medium = TextStyle::new(12.0, 550.0).lh(16.0);
    kit.ty.ui_compact = kit.ty.ui;
    kit.ty.text_small = kit.ty.ui;
    kit.ty.small = TextStyle::new(11.0, 400.0).lh(15.0);
    kit.ty.small_medium = TextStyle::new(11.0, 550.0).lh(15.0);
    kit.ty.mono = TextStyle::new(11.0, 400.0).lh(16.0).mono();
    kit.metrics.segmented = Some(SegmentedMetrics {
        padding_x: 5.,
        ..SegmentedMetrics::kit(&kit)
    });
    kit.metrics.radio_look = Some(RadioLook {
        border_width: 1.,
        unchecked_border: Some(kit.c.text_faint),
        ..RadioLook::kit(&kit)
    });
    kit.elevation.floating = vec![Shadow {
        y: 4.0,
        blur: 16.0,
        color: kit.c.black.alpha(if dark { 0.18 } else { 0.10 }),
        ..Shadow::default()
    }];
    let mut ink = Ink::derive(&kit);
    if let Some(roles) = &roles {
        roles.ink(&kit, &mut ink);
    }
    let tab = ink.field;
    if *look == Look::Standard {
        // The same colour on a panel, and still visible on the different surface of a dialog.
        // Paint it once per field, because it adds up.
        ink.field = wash.alpha(0.047);
    }
    let editor = kit.with_ext(ink);
    let mut tabs = editor.clone();
    tabs.c.pressed = tab;
    tabs.ty.ui_compact = ink.tab_label;
    tabs.ty.ui_medium = ink.tab_label;
    let mut chat = editor.clone();
    chat.metrics.dialog = Some(rune_kit::DialogMetrics {
        padding: 12.,
        radius: chat.radius.xl,
        title: Some(chat.ty.body_medium.lh(22.)),
        ..rune_kit::DialogMetrics::kit(&chat)
    });
    Kits {
        chat: Arc::new(chat),
        tabs: Arc::new(tabs),
        menu: Arc::new(menu_style(editor.clone())),
        editor: Arc::new(editor),
    }
}

pub const MENU_ROW: f32 = 30.;
pub const MENU_PADDING: f32 = 5.;
pub const MENU_SEPARATOR_GAP: f32 = 4.;

// Rune shares the compact menu's type, hover and elevation with unrelated controls.
fn menu_style(mut kit: Kit) -> Kit {
    let dark = kit.dark;
    let c = &mut kit.c;
    let surface = c.layer_01;
    c.hover = roles::mix(surface, c.border_focus, if dark { 0.21 } else { 0.10 });
    let under = [surface, c.hover];
    c.icon_base = legible_on_all(c.icon_muted, &under, 3.);
    c.text_faint = legible_on_all(c.text_faint, &under, 4.5);
    c.border_muted = roles::mix(surface, c.text_base, 0.10);
    let edge = roles::mix(surface, c.text_base, 0.17);
    kit.radius.md = 11.;
    kit.ty.ui_compact = TextStyle::new(13., 450.).lh(18.);
    kit.ty.small_medium = TextStyle::new(11.5, 400.).lh(16.);
    kit.metrics.popup_row = Some(PopupRowMetrics {
        height: MENU_ROW,
        radius: 6.,
        ..PopupRowMetrics::kit(&kit)
    });
    kit.metrics.menu = Some(MenuMetrics {
        padding: MENU_PADDING,
        separator_above: MENU_SEPARATOR_GAP,
        separator_below: MENU_SEPARATOR_GAP,
        border_width: 1.,
        border_color: Some(edge),
        check_color: Some(legible_on_all(kit.c.border_focus, &under, 3.)),
        ..MenuMetrics::kit(&kit)
    });
    kit.elevation.floating = vec![
        Shadow {
            y: 3.,
            blur: 8.,
            color: kit.c.black.alpha(0.08),
            ..Shadow::default()
        },
        Shadow {
            y: 12.,
            blur: 32.,
            color: kit.c.black.alpha(if dark { 0.48 } else { 0.14 }),
            ..Shadow::default()
        },
    ];
    kit
}

pub fn kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().editor.clone()
}

pub fn chat_kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().chat.clone()
}

pub fn tab_kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().tabs.clone()
}

pub fn menu_kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().menu.clone()
}

pub fn ink() -> Ink {
    *kit()
        .extensions
        .get::<Ink>()
        .expect("every kit carries Ink's tokens")
}

/// Keep connected agents on distinct swatches while the palette has space.
#[derive(Default)]
pub struct PresenceColors {
    slots: [Option<String>; 6],
}

impl PresenceColors {
    pub fn update(&mut self, people: &[ink_model::Presence]) {
        for slot in &mut self.slots {
            slot.take_if(|id| !people.iter().any(|p| &p.session == id));
        }
        for person in people.iter().filter(|p| !p.human) {
            if self.slot(&person.session).is_none()
                && let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none())
            {
                *slot = Some(person.session.clone());
            }
        }
    }

    fn slot(&self, session: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|id| id.as_deref() == Some(session))
    }

    pub fn color(&self, session: &str) -> Color {
        ink().presence[self.index(session)]
    }

    /// The place of a participant's colour in `presence`.
    pub fn index(&self, session: &str) -> usize {
        self.slot(session).unwrap_or_else(|| {
            let hash = session.bytes().fold(2166136261u32, |hash, byte| {
                (hash ^ u32::from(byte)).wrapping_mul(16777619)
            });
            hash as usize % self.slots.len()
        })
    }
}
