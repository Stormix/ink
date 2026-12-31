//! The desktop resolves design/ink-ui.tokens.json into Rune kits and Ink's own tokens.

mod css;
mod export;
mod import;
mod inputs;
mod roles;
pub mod space;
mod standard;

use std::sync::{
    Arc, LazyLock, Mutex, RwLock,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use rune::{Color, El, LineCap, Shadow, Shape, TextStyle, el};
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
    /// Ink Dark or Ink Light.
    #[default]
    Standard,
    Wet,
    Blume,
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

pub fn code(color: Color) -> u32 {
    let [r, g, b] = roles::bytes(color);
    u32::from_be_bytes([0, r, g, b])
}

pub fn brand_colors(dark: bool) -> [Color; 2] {
    let p = &INPUTS.appearance(dark).standard;
    [p.main, p.dim]
}

pub fn standard_swatches() -> [u32; 3] {
    let p = &INPUTS.dark.standard;
    [p.canvas, p.bar, p.action].map(code)
}

pub fn wet_swatches() -> [u32; 3] {
    let wet = INPUTS.wet.ink;
    [wet.chosen, wet.blue, wet.pale].map(code)
}

pub fn blume_swatches() -> [u32; 3] {
    [Role::Canvas, Role::SurfaceOverlay, Role::Accent]
        .map(|role| code(INPUTS.blume.get(role).expect("required Blume role")))
}

pub fn classic_swatches() -> [u32; 3] {
    let dark = &INPUTS.dark;
    [dark.ink.canvas, dark.seed.bg, dark.ink.selection].map(code)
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
    let same =
        |(of, was_dark, lifted, _): &Made| (of, *was_dark, *lifted) == (look, dark, near_black);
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
pub fn presence(dark: bool) -> [[u32; 2]; ink_owner::SESSION_SLOTS] {
    INPUTS
        .appearance(dark)
        .ink
        .presence
        .map(|pair| pair.map(code))
}

#[derive(Clone, Copy, Debug)]
pub struct Wet {
    pub deep: Color,
    pub blue: Color,
    pub edge: Color,
    pub line: Color,
    pub pale: Color,
    pub chosen: Color,
    pub claude: [Color; 2],
    pub codex: [Color; 2],
    pub other: [Color; 2],
}

#[derive(Clone, Copy)]
enum AgentInk {
    Claude,
    Codex,
    Other,
}

impl AgentInk {
    fn for_name(name: &str) -> Self {
        let name = name.as_bytes();
        if name.windows(6).any(|s| s.eq_ignore_ascii_case(b"claude")) {
            Self::Claude
        } else if name.windows(5).any(|s| s.eq_ignore_ascii_case(b"codex")) {
            Self::Codex
        } else {
            Self::Other
        }
    }

    fn colors(self, wet: &Wet) -> [Color; 2] {
        match self {
            Self::Claude => wet.claude,
            Self::Codex => wet.codex,
            Self::Other => wet.other,
        }
    }
}

impl Wet {
    pub fn ruler_tick(self) -> Color {
        Color::srgb(0x4a4a4a)
    }

    pub fn ruler_number(self) -> Color {
        Color::srgb(0x8a8a8a)
    }

    pub fn menu_label(self) -> Color {
        Color::srgb(0xd0d0d0)
    }

    pub fn menu_icon(self) -> Color {
        Color::srgb(0x9a9a9a)
    }

    pub fn menu_key(self) -> Color {
        Color::srgb(0x808080)
    }

    pub fn drying_letters(self) -> [Color; 4] {
        [0x2f7bff, 0x5a98ff, 0x8fbaff, 0xc6dcff].map(Color::srgb)
    }

    pub fn draft_ground(self) -> Color {
        Color::srgb(0x111111)
    }

    pub fn turn_ground(self) -> Color {
        Color::srgb(0x05060a).alpha(0.72)
    }

    pub fn agent(&self, name: &str) -> [Color; 2] {
        AgentInk::for_name(name).colors(self)
    }
}

/// Tokens the kit has no role for: the canvas, what is drawn over artwork, and participants.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    pub wet: Option<Wet>,
    pub canvas: Color,
    /// The canvas grid, as bytes because it is drawn into a tile.
    pub dot: [u8; 3],
    pub dot_pitch: f32,
    pub frame_label: Color,
    /// Selection outlines and handles on artwork.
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
    pub presence: [[Color; 2]; ink_owner::SESSION_SLOTS],
    pub context: Context,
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

#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub added: rune_kit::StateColors,
    pub removed: rune_kit::StateColors,
    pub ask: Color,
    pub glass: Color,
    pub cell: Color,
    pub hatch: Color,
    pub hint: Color,
    pub tick: Color,
    pub text_off: Color,
    pub field_hover: Color,
    pub secondary_hover: Color,
    pub secondary_pressed: Color,
}

impl Context {
    fn from_kit(kit: &Kit) -> Self {
        Self {
            added: kit.c.success,
            removed: kit.c.danger,
            ask: kit.c.bg_base,
            glass: kit.c.layer_01,
            cell: kit.c.layer_02,
            hatch: kit.c.text_base.alpha(0.2),
            hint: kit.c.text_base.alpha(0.4),
            tick: kit.c.text_muted,
            text_off: kit.c.text_faint,
            field_hover: kit.c.hover,
            secondary_hover: kit.c.hover,
            secondary_pressed: kit.c.pressed,
        }
    }
}

impl Ink {
    pub fn participant(&self, name: &str, slot: usize) -> [Color; 2] {
        match self.wet {
            Some(wet) => wet.agent(name),
            None => self.presence[slot],
        }
    }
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
            context: Context::from_kit(kit),
            ..self.appearance(dark).ink
        }
    }

    /// Imported palettes and Blume share the T3 role resolver.
    fn roles(&self, dark: bool, looks: &Looks) -> Option<Roles> {
        let look = if dark { &looks.dark } else { &looks.light };
        let imported = match look {
            Look::Standard | Look::Wet | Look::Classic => return None,
            Look::Blume => None,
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
        let look = if dark { &looks.dark } else { &looks.light };
        let wet = dark && *look == Look::Wet;
        let standard = *look == Look::Standard || wet || (!dark && roles.is_none());
        let mut kit = Kit::from_palette(match &roles {
            Some(roles) => roles.seed(self.fallback(dark)),
            None if standard => self.appearance(dark).standard.seed(),
            None => self.appearance(dark).seed,
        });
        // A theme file can call itself dark and still have a light background.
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
        kit.ty.text_small_medium = self.ui_medium;
        kit.ty.text_xsmall = self.small;
        kit.ty.text_xsmall_medium = self.small_medium;
        kit.ty.body = palette.ink.reading;
        kit.ty.body_medium = palette.ink.title;
        kit.ty.small = self.small;
        kit.ty.small_medium = self.small_medium;
        kit.ty.mono = self.mono;
        let mut ink = self.ink(&kit);
        if let Some(roles) = &roles {
            roles.ink(&kit, &mut ink);
        }
        if wet {
            self.wet.paint(&palette.standard, &mut kit, &mut ink);
        } else if standard {
            palette.standard.paint(&mut kit, &mut ink);
        }
        control_sizes(&mut kit, &ink);
        kit.metrics.segmented = Some(SegmentedMetrics {
            padding_x: self.segmented_padding,
            radius: kit.radius.sm,
            ..SegmentedMetrics::kit(&kit)
        });
        let switch = if wet {
            rune_kit::SwitchMetrics {
                track_width: 44.,
                track_height: 22.,
                knob_width: 16.,
                knob_height: 16.,
                inset: 3.,
            }
        } else {
            rune_kit::SwitchMetrics {
                track_width: 28.,
                track_height: 16.,
                knob_width: 10.,
                knob_height: 10.,
                inset: 3.,
            }
        };
        kit.metrics.switch = Some(BySize {
            mini: switch,
            regular: switch,
            ..rune_kit::SwitchMetrics::NS_SWITCH
        });
        kit.metrics.progress = Some(rune_kit::ProgressMetrics {
            track_radius: 0.,
            fill_radius: 0.,
            ..rune_kit::ProgressMetrics::kit(&kit)
        });
        kit.metrics.radio_look = Some(RadioLook {
            size: 14.,
            dot_size: 6.,
            sheen: false,
            dot_depth: false,
            border_width: self.radio_border,
            unchecked_border: Some(kit.c.layer_03),
            ..RadioLook::kit(&kit)
        });
        kit.elevation.floating = vec![Shadow {
            y: self.shadow_y,
            blur: self.shadow_blur,
            color: kit.c.black.alpha(if standard {
                palette.standard.shadow_alpha
            } else {
                palette.shadow
            }),
            ..Shadow::default()
        }];
        let tab = if wet {
            self.wet.ink.chosen
        } else if standard {
            palette.standard.active
        } else {
            ink.field
        };
        if *look == Look::Blume {
            ink.field = wash.alpha(self.field_alpha);
        }
        let editor = kit.with_ext(ink);
        let mut tabs = editor.clone();
        tabs.c.pressed = tab;
        tabs.ty.ui_compact = ink.tab_label;
        tabs.ty.ui_medium = ink.tab_label;
        Kits {
            tabs: Arc::new(tabs),
            menu: Arc::new(self.menu_style(editor.clone(), standard)),
            editor: Arc::new(editor),
        }
    }

    // Rune shares the compact menu's type, hover and elevation with unrelated controls.
    fn menu_style(&self, mut kit: Kit, standard: bool) -> Kit {
        let palette = self.appearance(kit.dark);
        let menu = &self.menu;
        let wet = kit.ext::<Ink>().wet;
        let (padding, height) = self.menu_size(wet.is_some());
        let c = &mut kit.c;
        let surface = c.layer_01;
        c.hover = if let Some(wet) = wet {
            wet.blue
        } else if standard {
            palette.standard.active
        } else {
            roles::mix(surface, c.border_focus, palette.menu_hover)
        };
        let under = [surface, c.hover];
        c.icon_base = legible_on_all(c.icon_muted, &under, 3.);
        c.text_faint = legible_on_all(c.text_faint, &under, 4.5);
        c.border_muted = if standard {
            surface
        } else {
            roles::mix(surface, c.text_base, menu.border_muted)
        };
        let edge = roles::mix(surface, c.text_base, menu.border_edge);
        kit.radius.md = menu.radius;
        kit.ty.ui_compact = menu.label;
        kit.ty.small_medium = if wet.is_some() {
            keycap(menu.detail)
        } else {
            menu.detail.mono()
        };
        kit.metrics.popup_row = Some(PopupRowMetrics {
            height,
            radius: menu.row_radius,
            ..PopupRowMetrics::kit(&kit)
        });
        kit.metrics.menu = Some(MenuMetrics {
            padding,
            separator_above: menu.separator_gap,
            separator_below: menu.separator_gap,
            border_width: menu.border_width,
            border_color: Some(edge),
            check_placement: rune_kit::MenuCheckPlacement::Leading,
            check_color: Some(legible_on_all(kit.c.border_focus, &under, 3.)),
            ..MenuMetrics::kit(&kit)
        });
        if standard {
            // The linked library also addresses the second shadow of Classic and Blume.
            kit.elevation.floating.push(Shadow {
                color: Color::TRANSPARENT,
                ..Shadow::default()
            });
            return kit;
        }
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

    fn menu_size(&self, wet: bool) -> (f32, f32) {
        if wet {
            (self.wet.menu_padding, self.wet.menu_row)
        } else {
            (self.menu.padding, self.menu.row)
        }
    }
}

fn keycap(style: TextStyle) -> TextStyle {
    TextStyle {
        family: rune::Family::Named("Inter"),
        ..style
    }
}

/// One table for every button and field, so that call sites only choose a size.
fn control_sizes(kit: &mut Kit, ink: &Ink) {
    let (large, extra_large) = space::action_sizes(ink.wet.is_some());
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
        large: button(large, space::FIELD, r.sm, 16.),
        extra_large: button(extra_large, space::EDGE, r.md, 16.),
    });
    kit.metrics.icon_button = Some(BySize {
        small: IconButtonMetrics {
            size: space::mini_size(ink.wet.is_some()),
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
        title: Some(ink.title.lh(16.)),
        border_width: 1.,
        ..DialogMetrics::kit(kit)
    });
}

pub fn menu_height(rows: usize, separators: usize) -> f32 {
    let (padding, height) = INPUTS.menu_size(ink().wet.is_some());
    2. * padding + rows as f32 * height + separators as f32 * (2. * INPUTS.menu.separator_gap + 1.)
}

/// Keep the style's family and line height while changing its emphasis.
pub fn weighted(style: TextStyle, weight: f32) -> TextStyle {
    TextStyle { weight, ..style }
}

pub fn kit() -> Arc<Kit> {
    CURRENT.read().unwrap().active().editor.clone()
}

pub fn tooltip(k: &Kit) -> rune::HelpLook {
    let keys = if k.ext::<Ink>().wet.is_some() {
        keycap(k.ty.small)
    } else {
        k.ty.mono
    };
    rune::HelpLook::system(k.dark)
        .fill(k.c.layer_04)
        .ink(k.c.text_base)
        .font(k.ty.ui)
        .radius(k.radius.sm)
        .ring(0., Color::TRANSPARENT)
        .padding(8., 5.)
        .keycaps(Color::TRANSPARENT, k.c.text_muted, keys, false)
        .keycap_shape(14., 0., k.radius.sm, 4., 8.)
        .delay(0.5)
        .skip_delay(0.3)
}

pub fn action_kit(variant: rune_kit::ButtonVariant) -> Arc<Kit> {
    let mut kit = kit();
    if matches!(variant, rune_kit::ButtonVariant::Danger) {
        let removed = kit.ext::<Ink>().context.removed;
        Arc::make_mut(&mut kit).c.danger = removed;
    }
    kit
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

pub fn between(from: Color, to: Color, t: f32) -> Color {
    roles::mix(from, to, t)
}

pub fn corner(points: f32) -> f32 {
    if ink().wet.is_some() { 0. } else { points }
}

pub fn chosen() -> (Color, Color) {
    let k = kit();
    match k.ext::<Ink>().wet {
        Some(wet) => (wet.chosen, k.c.white),
        None => (k.c.bg_accent, k.c.submit_fg),
    }
}

pub fn opposite(color: Color) -> Color {
    if color.luminance() > 0.18 {
        Color::srgb(0x111111)
    } else {
        Color::WHITE
    }
}

pub fn stripe(pair: [Color; 2]) -> El {
    el().size(16., 7.)
        .shrink_by(0.)
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0., pair[0]), (0.94, pair[1])],
        )
        .mask_fade_x(0.75, 0.)
}

pub fn unassigned() -> El {
    let color = kit().c.text_faint;
    let mut shape = Shape::new();
    for x in [-4., 0., 4., 8., 12.] {
        shape = shape.line([x, 7.], [x + 7., 0.], 1., LineCap::Butt, color);
    }
    el().size(16., 7.)
        .shrink_by(0.)
        .clip_rounded(0.)
        .shape(shape)
}

/// Cache the owner's assignment outside paint, including recently disconnected authors.
#[derive(Default)]
pub struct PresenceColors {
    slots: std::collections::HashMap<String, (usize, AgentInk)>,
}

impl PresenceColors {
    pub fn update(&mut self, owner: &ink_owner::Owner, people: &[ink_model::Presence]) {
        self.slots
            .retain(|session, _| owner.session_slot(session).is_some());
        for person in people.iter().filter(|p| !p.human) {
            if let Some(slot) = owner.session_slot(&person.session) {
                self.slots.insert(
                    person.session.clone(),
                    (slot, AgentInk::for_name(&person.name)),
                );
            }
        }
    }

    pub fn slot(&self, session: &str) -> Option<usize> {
        self.slots.get(session).map(|&(slot, _)| slot)
    }

    pub fn pair(&self, session: &str) -> [Color; 2] {
        self.assigned(session)
            .unwrap_or_else(|| ink().presence[ink_owner::fallback_slot(session)])
    }

    pub fn assigned(&self, session: &str) -> Option<[Color; 2]> {
        let &(slot, agent) = self.slots.get(session)?;
        let ink = ink();
        Some(match ink.wet {
            Some(wet) => agent.colors(&wet),
            None => ink.presence[slot],
        })
    }
}
