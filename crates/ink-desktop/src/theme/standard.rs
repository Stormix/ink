//! Ink's authored palettes bypass the contrast corrections for third-party themes.

use rune::Color;
use rune_kit::{CheckboxColors, Kit, PaletteSeed, SegmentedLook, SwitchLook, over};

use super::{
    Ink,
    inputs::{Standard, WetStyle},
    keycap, opposite, roles,
};

impl WetStyle {
    pub fn paint(&self, base: &Standard, kit: &mut Kit, ink: &mut Ink) {
        let palette = Standard {
            active: self.ink.chosen,
            row: self.ink.chosen,
            field: base.bar,
            field_hover: base.secondary,
            chip: base.edge,
            dim: self.dim,
            track: self.track,
            secondary: base.edge,
            ..*base
        };
        palette.paint(kit, ink);
        kit.c.border_focus = self.ink.line;
        kit.c.border_active = self.ink.line;
        kit.c.knob = self.dim;
        kit.c.knob_on = kit.c.white;
        kit.c.danger.fg = self.error;
        kit.c.danger.icon = self.error;
        kit.c.danger.border = self.error;
        kit.ty.body = self.reading;
        kit.ty.body_medium = self.title;
        let mut keys = rune_kit::KeybindMetrics::kit(kit);
        keys.label = keycap(keys.label);
        kit.metrics.keybind = Some(keys);
        kit.metrics.focus_ring = Some(rune_kit::FocusRingMetrics {
            width: 1.5,
            offset: 2.,
        });
        ink.wet = Some(self.ink);
        ink.frame_label = Color::srgb(0x8f8f8f);
        ink.tip = self.ink.line;
        ink.guide = self.ink.line;
        ink.measure = self.ink.edge;
        ink.on_measure = kit.c.white;
        ink.selection_fill = self.ink.edge.alpha(ink.selection_fill.a);
        ink.display = self.display;
        ink.reading = self.reading;
        ink.panel_title = self.title;
        ink.title = self.title;
        ink.tab_label = ink.tab_active;
        ink.layer_active = ink.layer_label;
    }
}

impl Standard {
    pub fn seed(&self) -> PaletteSeed {
        PaletteSeed {
            bg: self.panel,
            fg: self.main,
            accent: self.action,
        }
    }

    pub fn paint(&self, kit: &mut Kit, ink: &mut Ink) {
        let c = &mut kit.c;
        c.page = self.panel;
        c.bg_base = self.panel;
        c.bg_deep = self.canvas;
        c.layer_01 = self.bar;
        c.layer_02 = self.chip;
        c.layer_03 = self.track;
        c.layer_04 = self.active;
        c.bg_button_neutral = self.secondary;
        c.bg_icon_button_contrast = self.action;
        c.bg_contrast = self.action;
        c.bg_accent = self.action;
        c.submit_fg = self.on_action;
        c.submit_icon = self.on_action;
        c.submit_highlight = Color::TRANSPARENT;
        c.submit_hover = self.action_hover;
        c.text_base = self.main;
        c.text_muted = self.second;
        c.text_faint = self.dim;
        c.text_contrast = self.on_action;
        c.text_accent = self.action;
        c.icon_base = self.soft;
        c.icon_muted = self.second;
        c.icon_faint = self.dim;
        c.icon_contrast = self.on_action;
        c.icon_accent = self.action;
        c.border_muted = self.edge;
        c.border_base = self.line;
        c.border_strong = self.track;
        c.border_focus = self.selection;
        c.hover = self.row_hover;
        c.pressed = self.active;
        c.contrast_hover = self.action_hover;
        c.contrast_pressed = self.action_pressed;
        c.scrim = c.black.alpha(self.veil_alpha);
        c.knob = self.second;
        c.knob_on = self.on_action;
        c.surface_base = self.field;
        c.surface_weak = self.cell;
        c.surface_hover = self.field_hover;
        c.surface_raised = self.bar;
        c.surface_raised_base = self.bar;
        c.surface_raised_hover = self.chip;
        c.surface_float = self.bar;
        c.surface_disabled = self.disabled;
        c.border_weak = self.line;
        c.border_hover = self.track;
        c.border_active = self.selection;
        c.border_disabled = self.edge;
        c.text_weak = self.soft;
        c.text_invert_strong = self.on_action;
        c.icon_weaker = self.off;
        c.std_border = self.track;
        c.std_icon = self.soft;
        c.std_icon_invert = self.on_action;
        for state in [&mut c.warning, &mut c.info, &mut c.danger, &mut c.success] {
            state.fg = self.main;
            state.icon = self.soft;
            state.bg = self.cell;
            state.border = self.track;
        }
        kit.roles = kit
            .roles
            .with(rune_kit::TextRole::Added, ink.context.added.fg)
            .with(rune_kit::TextRole::Removed, ink.context.removed.fg);
        // Keep the layer indices addressable in Ink UI for Blume and Classic.
        for shadow in kit
            .elevation
            .button_neutral
            .iter_mut()
            .chain(&mut kit.elevation.button_contrast)
        {
            shadow.color = Color::TRANSPARENT;
        }
        kit.metrics.switch_look = Some(SwitchLook::flat(kit));
        kit.metrics.checkbox = Some(CheckboxColors {
            size: 14.,
            fill: self.action,
            border: self.action,
            mark: self.on_action,
            unchecked_border: Some(self.track),
            ..CheckboxColors::kit(kit)
        });
        kit.metrics.segmented_look = Some(SegmentedLook {
            track_fill: self.field,
            indicator_fill: self.active,
            hover_fill: self.field_hover,
            ..SegmentedLook::flat(kit)
        });
        ink.canvas = self.canvas;
        ink.dot = roles::bytes(over(self.grid.alpha(self.grid_alpha), self.canvas));
        ink.frame_label = self.second;
        ink.selection = self.selection;
        ink.selection_fill = self.selection.alpha(ink.selection_fill.a);
        ink.handle = opposite(self.selection);
        ink.measure = self.selection;
        ink.on_measure = ink.handle;
        ink.guide = self.selection;
        ink.component = self.selection;
        ink.found = self.main.alpha(0.18);
        ink.row = self.row;
        ink.on_row = self.main;
        ink.live = self.main;
        ink.field = self.field;
        ink.on_presence = self.on_action;
        ink.presence_edge = ink.handle;
        ink.paper = self.main;
        ink.tip = self.main;
        ink.context.ask = self.ask;
        ink.context.glass = self.glass.alpha(self.glass_alpha);
        ink.context.cell = self.cell;
        ink.context.hatch = self.grid.alpha(self.hatch_alpha);
        ink.context.hint = self.selection.alpha(self.hint_alpha);
        ink.context.tick = self.tick;
        ink.context.text_off = self.off;
        ink.context.field_hover = self.field_hover;
        ink.context.secondary_hover = self.secondary_hover;
        ink.context.secondary_pressed = self.secondary_pressed;
    }
}
