//! The desktop resolves design/ink-ui.tokens.json into Rune kits and Ink's own tokens.

mod css;
mod export;
mod import;
mod inputs;
mod roles;
pub mod space;

use std::sync::{
    Arc, LazyLock, Mutex, RwLock,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use rune::{Color, Shadow, TextStyle};
use rune_kit::{
    ButtonMetrics, BySize, DialogMetrics, FieldMetrics, IconButtonMetrics, Kit, KitExt,
    MenuMetrics, PaletteSeed, PopupRowMetrics, RadioLook, SegmentedMetrics, legible_on_all,
};

pub use export::{design_variables, export_variables};
pub use import::{Imported, MAX_THEME_BYTES, ThemeError};
use inputs::{INPUTS, Inputs};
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

fn rgb(color: Color) -> u32 {
    let [r, g, b] = roles::bytes(color);
    u32::from_be_bytes([0, r, g, b])
}

pub fn blume_swatches() -> [u32; 3] {
    [Role::Canvas, Role::SurfaceOverlay, Role::Accent]
        .map(|role| rgb(INPUTS.blume.get(role).expect("required Blume role")))
}

pub fn classic_swatches() -> [u32; 3] {
    let dark = &INPUTS.dark;
    [dark.ink.canvas, dark.seed.bg, dark.ink.selection].map(rgb)
}

struct Current {
    looks: Looks,
    dark: Kits,
    light: Kits,
}

struct Kits {
    editor: Arc<Kit>,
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
        dark: INPUTS.build(true, &looks),
        light: INPUTS.build(false, &looks),
        looks,
    })
});

/// Changes the editor's colours. Takes effect on the next frame.
pub fn apply(looks: &Looks) {
    if CURRENT.read().unwrap().looks == *looks {
        return;
    }
    let next = Current {
        dark: INPUTS.build(true, looks),
        light: INPUTS.build(false, looks),
        looks: looks.clone(),
    };
    *CURRENT.write().unwrap() = next;
}

/// The kit `look` would give the editor in one appearance, for a picture of it. Nothing changes.
pub fn preview(look: &Look, dark: bool, near_black: bool) -> Arc<Kit> {
    type Made = (Look, bool, bool, Arc<Kit>);
    static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());
    const KEPT: usize = 64;

    let mut made = MADE.lock().unwrap();
    let same = |(of, was_dark, lifted, _): &Made| (of, *was_dark, *lifted) == (look, dark, near_black);
    if let Some((.., kit)) = made.iter().find(|entry| same(entry)) {
        return kit.clone();
    }
    let looks = Looks {
        dark: look.clone(),
        light: look.clone(),
        near_black,
    };
    let kit = INPUTS.build(dark, &looks).editor;
    if made.len() == KEPT {
        made.remove(0);
    }
    made.push((look.clone(), dark, near_black, kit.clone()));
    kit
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

/// Participants' colours, on a dark or a light surface.
pub fn presence(dark: bool) -> [u32; 6] {
    INPUTS.appearance(dark).ink.presence.map(rgb)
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
    /// The name of a screen, on Home and in setup.
    pub display: TextStyle,
    pub panel_title: TextStyle,
    /// Sentences to read, on Home and in setup.
    pub reading: TextStyle,
    /// A dialog, a drawer or a section.
    pub title: TextStyle,
    pub tab_label: TextStyle,
    pub tab_active: TextStyle,
    pub layer_label: TextStyle,
    pub layer_active: TextStyle,
}

impl KitExt for Ink {
    fn derive(kit: &Kit) -> Self {
        INPUTS.ink(kit)
    }
}

impl Inputs {
    fn ink(&self, kit: &Kit) -> Ink {
        let dark = kit.c.text_base.luminance() > kit.c.bg_base.luminance();
        Ink {
            handle: kit.c.white,
            on_measure: kit.c.white,
            ..self.appearance(dark).ink
        }
    }

    /// The role colours to use, or `None` for the classic dark and the usual light.
    fn roles(&self, dark: bool, looks: &Looks) -> Option<Roles> {
        let look = if dark { &looks.dark } else { &looks.light };
        let imported = match look {
            Look::Standard => None,
            Look::Classic => return None,
            Look::Imported(theme) => theme.roles(dark),
        };
        let Some(roles) = imported else {
            return dark.then(|| self.blume.clone());
        };
        let roles = roles.clone().opaque(self.fallback(dark).bg);
        Some(if dark && looks.near_black {
            roles.near_black()
        } else {
            roles
        })
    }

    /// Stands in for the colours a theme leaves out.
    fn fallback(&self, dark: bool) -> PaletteSeed {
        if dark {
            self.blume.seed(self.dark.seed)
        } else {
            self.light.seed
        }
    }

    fn build(&self, dark: bool, looks: &Looks) -> Kits {
        let roles = self.roles(dark, looks);
        let mut kit = Kit::from_palette(match &roles {
            Some(roles) => roles.seed(self.fallback(dark)),
            None => self.appearance(dark).seed,
        });
        // A theme file can call itself dark and still have a light background.
        let look = if dark { &looks.dark } else { &looks.light };
        let dark = kit.dark;
        let palette = self.appearance(dark);
        kit.radius = self.radius;
        if let Some(roles) = &roles {
            roles.paint(&mut kit);
        } else {
            kit.c.border_base = palette.border;
            kit.c.text_muted = palette.muted;
            kit.c.icon_muted = palette.muted;
        }
        if !dark {
            kit.c.knob = kit.c.white;
            kit.c.knob_on = kit.c.white;
        }
        let wash = if dark { kit.c.white } else { kit.c.black };
        kit.c.hover = wash.alpha(palette.hover);
        kit.c.pressed = wash.alpha(palette.pressed);
        kit.ty.ui = self.ui;
        kit.ty.ui_medium = self.ui_medium;
        kit.ty.ui_compact = kit.ty.ui;
        kit.ty.text_small = kit.ty.ui;
        kit.ty.small = self.small;
        kit.ty.small_medium = self.small_medium;
        kit.ty.mono = self.mono;
        control_sizes(&mut kit, palette.ink.title);
        kit.metrics.segmented = Some(SegmentedMetrics {
            padding_x: self.segmented_padding,
            radius: kit.radius.sm,
            ..SegmentedMetrics::kit(&kit)
        });
        kit.metrics.radio_look = Some(RadioLook {
            border_width: self.radio_border,
            unchecked_border: Some(kit.c.text_faint),
            ..RadioLook::kit(&kit)
        });
        kit.elevation.floating = vec![Shadow {
            y: self.shadow_y,
            blur: self.shadow_blur,
            color: kit.c.black.alpha(palette.shadow),
            ..Shadow::default()
        }];
        let mut ink = self.ink(&kit);
        if let Some(roles) = &roles {
            roles.ink(&kit, &mut ink);
        }
        let tab = ink.field;
        if *look == Look::Standard {
            // The same colour on a panel, and still visible on the different surface of a dialog.
            // Paint it once per field, because it adds up.
            ink.field = wash.alpha(self.field_alpha);
        }
        let editor = kit.with_ext(ink);
        let mut tabs = editor.clone();
        tabs.c.pressed = tab;
        tabs.ty.ui_compact = ink.tab_label;
        tabs.ty.ui_medium = ink.tab_label;
        Kits {
            tabs: Arc::new(tabs),
            menu: Arc::new(self.menu_style(editor.clone())),
            editor: Arc::new(editor),
        }
    }

    // Rune shares the compact menu's type, hover and elevation with unrelated controls.
    fn menu_style(&self, mut kit: Kit) -> Kit {
        let palette = self.appearance(kit.dark);
        let menu = &self.menu;
        let c = &mut kit.c;
        let surface = c.layer_01;
        c.hover = roles::mix(surface, c.border_focus, palette.menu_hover);
        let under = [surface, c.hover];
        c.icon_base = legible_on_all(c.icon_muted, &under, 3.);
        c.text_faint = legible_on_all(c.text_faint, &under, 4.5);
        c.border_muted = roles::mix(surface, c.text_base, menu.border_muted);
        let edge = roles::mix(surface, c.text_base, menu.border_edge);
        kit.radius.md = menu.radius;
        kit.ty.ui_compact = menu.label;
        kit.ty.small_medium = menu.detail;
        kit.metrics.popup_row = Some(PopupRowMetrics {
            height: menu.row,
            radius: menu.row_radius,
            ..PopupRowMetrics::kit(&kit)
        });
        kit.metrics.menu = Some(MenuMetrics {
            padding: menu.padding,
            separator_above: menu.separator_gap,
            separator_below: menu.separator_gap,
            border_width: menu.border_width,
            border_color: Some(edge),
            check_color: Some(legible_on_all(kit.c.border_focus, &under, 3.)),
            ..MenuMetrics::kit(&kit)
        });
        kit.elevation.floating = vec![
            Shadow {
                y: menu.near_y,
                blur: menu.near_blur,
                color: kit.c.black.alpha(menu.near_alpha),
                ..Shadow::default()
            },
            Shadow {
                y: menu.far_y,
                blur: menu.far_blur,
                color: kit.c.black.alpha(palette.menu_shadow),
                ..Shadow::default()
            },
        ];
        kit
    }
}

/// One table for every button and field, so that call sites only choose a size.
fn control_sizes(kit: &mut Kit, title: TextStyle) {
    let r = kit.radius;
    let button = |height, padding_x, radius, icon| ButtonMetrics {
        height,
        padding_x,
        radius,
        icon,
    };
    kit.metrics.button = Some(BySize {
        mini: button(20., space::LABEL, r.xs, 12.),
        small: button(space::SMALL, space::ROW, r.sm, 14.),
        regular: button(space::REGULAR, space::FIELD, r.sm, 16.),
        large: button(space::LARGE, space::FIELD, r.sm, 16.),
        extra_large: button(space::EXTRA_LARGE, space::EDGE, r.md, 16.),
    });
    kit.metrics.icon_button = Some(BySize {
        small: IconButtonMetrics {
            size: space::MINI,
            radius: r.sm,
            icon: 16.,
        },
        // Rune lines a dialog's close button up with the title only at its own regular size.
        ..IconButtonMetrics::kit(kit)
    });
    kit.metrics.field = Some(FieldMetrics {
        height: space::REGULAR,
        large_height: space::LARGE,
        padding_x: space::ROW,
        radius: r.sm,
        ..FieldMetrics::kit(kit)
    });
    kit.metrics.dialog = Some(DialogMetrics {
        radius: r.xl,
        padding: space::EDGE,
        title: Some(title.lh(16.)),
        border_width: 1.,
        ..DialogMetrics::kit(kit)
    });
}

pub fn menu_height(rows: usize, separators: usize) -> f32 {
    let menu = &INPUTS.menu;
    2. * menu.padding + rows as f32 * menu.row + separators as f32 * (2. * menu.separator_gap + 1.)
}

/// `style` in one of the three weights Rune's Inter has, which are 400, 500 and 600.
pub fn weighted(style: TextStyle, weight: f32) -> TextStyle {
    TextStyle { weight, ..style }
}

pub fn kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().editor.clone()
}

pub fn tab_kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().tabs.clone()
}

pub fn menu_kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().menu.clone()
}

/// For a menu over the image viewer, which is dark in both themes.
pub fn dark_menu_kit() -> Arc<Kit> {
    CURRENT.read().unwrap().dark.menu.clone()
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
