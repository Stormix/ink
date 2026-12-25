//! T3 Code's colour roles, and how they land on the kit and on Ink's own tokens.

use rune::{Color, oklch_mapped};
use rune_kit::{Kit, PaletteSeed, legible_on_all, over};

use super::Ink;

/// An imported theme's canvas and other surfaces are at least this light with the near-black floor.
const CANVAS_FLOOR: u32 = 0x07070a;
const SURFACE_FLOOR: u32 = 0x0a0a0d;

macro_rules! roles {
    ($($variant:ident = $name:literal),+ $(,)?) => {
        /// The roles Ink has a use for.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Role { $($variant),+ }

        impl Role {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            /// The name in a theme file.
            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }
        }
    };
}

roles! {
    Canvas = "canvas",
    Chrome = "chrome",
    Toolbar = "toolbar",
    ToolbarControl = "toolbarControl",
    Surface = "surface",
    SurfaceRaised = "surfaceRaised",
    SurfaceOverlay = "surfaceOverlay",
    Sidebar = "sidebar",
    SidebarForeground = "sidebarForeground",
    SidebarRowSelected = "sidebarRowSelected",
    Text = "text",
    TextMuted = "textMuted",
    SecondaryLabel = "secondaryLabel",
    Placeholder = "placeholder",
    IconMuted = "iconMuted",
    Border = "border",
    Input = "input",
    Focus = "focus",
    Accent = "accent",
    AccentForeground = "accentForeground",
    AccentSurface = "accentSurface",
    AccentSurfaceForeground = "accentSurfaceForeground",
    Secondary = "secondary",
    SearchMatchActive = "searchMatchActiveBackground",
    Error = "error",
    ErrorForeground = "errorForeground",
    ErrorSurface = "errorSurface",
    Warning = "warning",
    WarningForeground = "warningForeground",
    WarningSurface = "warningSurface",
}

use Role::*;

/// The colours a theme sets for one appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct Roles([Option<Color>; Role::ALL.len()]);

impl Default for Roles {
    fn default() -> Self {
        Self([None; Role::ALL.len()])
    }
}

impl Roles {
    pub fn of(colors: &[(Role, u32)]) -> Self {
        let mut out = Self::default();
        for (role, color) in colors {
            out.set(*role, Color::srgb(*color));
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn get(&self, role: Role) -> Option<Color> {
        self.0[role as usize]
    }

    pub fn set(&mut self, role: Role, color: Color) {
        self.0[role as usize] = Some(color);
    }

    /// The first of these roles that is set.
    fn first(&self, roles: &[Role]) -> Option<Color> {
        roles.iter().find_map(|role| self.get(*role))
    }

    /// Blends translucent colours over the panel, because the kit's surfaces and text are opaque.
    pub fn opaque(mut self, fallback: Color) -> Self {
        let panel = [Sidebar, Surface, Canvas]
            .into_iter()
            .filter_map(|role| self.get(role))
            .find(|color| color.a >= 1.)
            .unwrap_or(fallback);
        for color in self.0.iter_mut().flatten().filter(|color| color.a < 1.) {
            *color = over(*color, panel);
        }
        self
    }

    /// Lifts surfaces off pure black.
    pub fn near_black(mut self) -> Self {
        for (role, floor) in [
            (Canvas, CANVAS_FLOOR),
            (Chrome, SURFACE_FLOOR),
            (Toolbar, SURFACE_FLOOR),
            (ToolbarControl, SURFACE_FLOOR),
            (Surface, SURFACE_FLOOR),
            (SurfaceRaised, SURFACE_FLOOR),
            (SurfaceOverlay, SURFACE_FLOOR),
            (Sidebar, SURFACE_FLOOR),
            (Secondary, SURFACE_FLOOR),
        ] {
            let floor = Color::srgb(floor);
            if self
                .get(role)
                .is_some_and(|c| c.luminance() < floor.luminance())
            {
                self.set(role, floor);
            }
        }
        self
    }

    /// The colours the kit is derived from. Anything missing comes from `base`.
    pub fn seed(&self, base: PaletteSeed) -> PaletteSeed {
        let bg = self
            .first(&[Sidebar, Surface, Canvas, Chrome])
            .unwrap_or(base.bg);
        PaletteSeed {
            bg,
            fg: legible_on_all(self.get(Text).unwrap_or(base.fg), &[bg], 4.5),
            accent: self.first(&[Accent, Focus]).unwrap_or(base.accent),
        }
    }

    /// Puts the theme's own colours over the ones the kit derived. Text is moved only when it
    /// would be too faint to read.
    pub fn paint(&self, kit: &mut Kit) {
        let field = self.field(kit);
        let c = &mut kit.c;
        let slots: [(&mut Color, &[Role]); 14] = [
            (&mut c.bg_deep, &[Chrome, Toolbar]),
            (&mut c.layer_01, &[SurfaceOverlay, SurfaceRaised]),
            (&mut c.layer_02, &[Secondary]),
            (&mut c.layer_03, &[Input]),
            (&mut c.surface_raised, &[SurfaceOverlay, SurfaceRaised]),
            (&mut c.surface_raised_base, &[SurfaceOverlay, SurfaceRaised]),
            (&mut c.bg_button_neutral, &[Secondary]),
            (&mut c.border_base, &[Border]),
            (&mut c.border_strong, &[Input]),
            (&mut c.border_focus, &[Focus, Accent]),
            (&mut c.submit_fg, &[AccentForeground]),
            (&mut c.text_muted, &[TextMuted]),
            (&mut c.icon_muted, &[IconMuted, TextMuted]),
            (&mut c.text_faint, &[Placeholder]),
        ];
        for (slot, roles) in slots {
            if let Some(color) = self.first(roles) {
                *slot = color;
            }
        }
        let under = [c.bg_base, c.layer_01, field];
        for (state, [fg, icon, bg]) in [
            (&mut c.danger, [ErrorForeground, Error, ErrorSurface]),
            (&mut c.warning, [WarningForeground, Warning, WarningSurface]),
        ] {
            if self.first(&[fg, icon, bg]).is_none() {
                continue;
            }
            state.fg = self.first(&[fg, icon]).unwrap_or(state.fg);
            state.icon = self.first(&[icon, fg]).unwrap_or(state.icon);
            state.bg = self.get(bg).unwrap_or(state.bg);
            state.border = mix(state.bg, state.icon, 0.35);
            state.fg = legible_on_all(state.fg, &under, 4.5);
        }
        c.text_muted = legible_on_all(c.text_muted, &under, 4.5);
        c.icon_muted = legible_on_all(c.icon_muted, &under, 4.5);
        c.text_faint = legible_on_all(c.text_faint, &under, 3.);
        c.icon_faint = c.text_faint;
        c.text_accent = legible_on_all(c.text_accent, &under, 4.5);
        c.icon_accent = c.text_accent;
    }

    fn field(&self, kit: &Kit) -> Color {
        self.first(&[ToolbarControl, Secondary])
            .unwrap_or(kit.c.layer_02)
    }

    /// Fits Ink's tokens to the theme. T3 has no roles for the grid, what is drawn over artwork,
    /// or participants.
    pub fn ink(&self, kit: &Kit, ink: &mut Ink) {
        let c = &kit.c;
        ink.canvas = self.first(&[Canvas, Chrome, Surface]).unwrap_or(c.bg_base);
        ink.field = self.field(kit);

        let mut dot = mix(ink.canvas, c.text_muted, 0.16);
        for _ in 0..40 {
            if contrast(dot, ink.canvas) >= 1.45 {
                break;
            }
            dot = mix(dot, c.text_muted, 0.05);
        }
        ink.dot = bytes(dot);

        let label = self.first(&[SecondaryLabel, TextMuted]);
        ink.frame_label = legible_on_all(label.unwrap_or(c.text_muted), &[ink.canvas], 4.5);

        // Artwork can be any colour, so a grey or pale accent can't mark a selection as it is.
        let [_, a, b, _] = c.bg_accent.to_oklab();
        if a.hypot(b) >= 0.06 {
            ink.selection = c.bg_accent;
        }
        let under = [Color::WHITE, Color::BLACK, ink.canvas];
        ink.selection = legible_on_all(ink.selection, &under, 3.);
        ink.selection_fill = ink.selection.alpha(0.1);
        ink.measure = legible_on_all(ink.selection, &[ink.on_measure], 4.5);
        if hue_gap(ink.component, ink.selection) < 30. {
            ink.component = oklch_mapped(if kit.dark { 0.78 } else { 0.5 }, 0.12, 200.);
        }
        if let Some(found) = self.get(SearchMatchActive) {
            ink.found = found.alpha(ink.found.a);
        }

        // Rows also mark the chosen segment inside a field, so they must stand off from both.
        ink.row = self
            .first(&[SidebarRowSelected, AccentSurface])
            .filter(|row| contrast(*row, ink.field) >= 1.2 && contrast(*row, c.bg_base) >= 1.2)
            .unwrap_or_else(|| {
                (6..20)
                    .map(|step| mix(c.bg_base, ink.selection, step as f32 * 0.05))
                    .find(|row| contrast(*row, ink.field) >= 1.35)
                    .unwrap_or(ink.selection)
            });
        let on_row = self.first(&[AccentSurfaceForeground, SidebarForeground]);
        ink.on_row = legible_on_all(on_row.unwrap_or(c.text_base), &[ink.row], 7.);
    }
}

fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(super) fn mix(a: Color, b: Color, amount: f32) -> Color {
    let (a, b) = (a.to_oklab(), b.to_oklab());
    Color::from_oklab(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount))
}

fn hue_gap(a: Color, b: Color) -> f32 {
    let hue = |color: Color| {
        let [_, a, b, _] = color.to_oklab();
        b.atan2(a).to_degrees()
    };
    let gap = (hue(a) - hue(b)).rem_euclid(360.);
    gap.min(360. - gap)
}

fn bytes(color: Color) -> [u8; 3] {
    let code = color.hex();
    std::array::from_fn(|i| u8::from_str_radix(&code[1 + i * 2..3 + i * 2], 16).unwrap_or(0))
}
