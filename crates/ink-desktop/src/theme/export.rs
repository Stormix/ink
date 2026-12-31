//! Project the built-in appearances without changing the current user's theme.

use std::{collections::BTreeMap, ffi::OsString, fs, path::PathBuf};

use anyhow::{Context, Result, ensure};
use ink_model::{Term, Theme, ThemedValue, Variable, VariableKind};
use rune::{Color, Family, TextStyle};
use rune_kit::{ControlSize, Kit, TextRole};

use super::{Ink, Inputs, Look, Looks, space};

type Variables = BTreeMap<String, Variable>;

pub fn export_variables(args: impl Iterator<Item = OsString>) -> Result<()> {
    let paths = args.map(PathBuf::from).collect::<Vec<_>>();
    let [input, output] = paths.as_slice() else {
        anyhow::bail!("Usage: ink --design-tokens INPUT OUTPUT");
    };
    let text = fs::read_to_string(input).with_context(|| input.display().to_string())?;
    if let Ok(existing) = output.canonicalize() {
        ensure!(
            input.canonicalize()? != existing,
            "Choose an output path separate from the token source"
        );
    }
    let variables = design_variables(&text)?;
    let bytes = serde_json::to_vec_pretty(&variables)?;
    fs::write(output, bytes).with_context(|| output.display().to_string())
}

pub fn design_variables(text: &str) -> Result<Variables> {
    let (inputs, mut variables) = Inputs::parse(text)?;
    let views = [
        ("light", false, Look::Standard),
        ("dark", true, Look::Standard),
        ("classic", true, Look::Classic),
        ("blume", true, Look::Blume),
        ("wet", true, Look::Wet),
    ];
    for (mode, dark, look) in views {
        let kits = inputs.build(
            dark,
            &Looks {
                dark: look,
                ..Default::default()
            },
        );
        let mut out = Projection::default();
        for (context, kit) in [
            ("editor", &kits.editor),
            ("menu", &kits.menu),
            ("tabs", &kits.tabs),
        ] {
            out.prefix = context;
            out.kit(kit);
        }
        out.prefix = "ink";
        out.ink(
            kits.editor
                .extensions
                .get::<Ink>()
                .expect("Ink kit extension"),
        );

        if mode == "light" {
            variables.extend(out.variables);
        } else {
            for (name, value) in out.variables {
                let variable = variables
                    .get_mut(&name)
                    .with_context(|| format!("{name} has no light value"))?;
                ensure!(
                    variable.kind == value.kind,
                    "Type changed across modes for {name}"
                );
                if variable.values[0].value != value.values[0].value {
                    variable.values.push(ThemedValue {
                        theme: Theme::from([("mode".into(), mode.into())]),
                        value: value.values[0].value.clone(),
                    });
                }
            }
        }
    }
    Ok(variables)
}

#[derive(Default)]
struct Projection {
    variables: Variables,
    prefix: &'static str,
}

macro_rules! fields {
    ($out:expr, $path:expr, $from:expr => $($field:ident),+ $(,)?) => {{
        let group = $path;
        let source = &$from;
        $(source.$field.write($out, &format!("{group}/{}", stringify!($field)));)+
    }};
}

impl Projection {
    fn insert(&mut self, path: &str, kind: VariableKind, value: Term, unitless: bool) {
        let key = format!("{}/{}", self.prefix, path.trim_start_matches('/'));
        let mut variable = Variable::new(kind, value);
        variable.unitless = unitless;
        variable.description = source(&key);
        self.variables.insert(key, variable);
    }

    fn scalar(&mut self, path: &str, value: f32) {
        self.insert(path, VariableKind::Number, Term::Number(value), true);
    }

    fn kit(&mut self, kit: &Kit) {
        fields!(self, "color", kit.c =>
            page, bg_base, bg_deep, layer_01, layer_02, layer_03, layer_04,
            bg_inverse, bg_contrast, bg_button_neutral, bg_icon_button_contrast, bg_accent,
            submit_highlight, submit_hover, submit_fg, submit_icon, text_base, text_muted,
            text_faint, text_inverse, text_contrast, text_accent, icon_base, icon_muted,
            icon_faint, icon_inverse, icon_contrast, icon_accent, border_muted, border_base,
            border_strong, border_focus, hover, pressed, contrast_hover, contrast_pressed,
            scrim, depth_top, depth_bottom, white, black, knob, knob_on, surface_base,
            surface_weak, surface_hover, surface_raised, surface_raised_base, surface_raised_hover,
            surface_float, surface_disabled, border_weak, border_hover, border_active,
            border_disabled, text_strong, text_weak, text_invert_strong, icon_weaker,
            std_border, std_icon, std_icon_invert, std_icon_strong, std_text
        );
        for (name, state) in [
            ("success", kit.c.success),
            ("warning", kit.c.warning),
            ("danger", kit.c.danger),
            ("info", kit.c.info),
        ] {
            fields!(self, format!("color/{name}"), state => bg, fg, icon, border);
        }
        for role in TextRole::ALL {
            kit.role_color(role)
                .write(self, &format!("role/{}", role.name()));
        }
        fields!(self, "radius", kit.radius => xs, sm, md, lg, xl);
        fields!(self, "type", kit.ty =>
            ui, ui_medium, ui_compact, small, small_medium, body, body_medium,
            text_small, text_small_medium, text_xsmall, text_xsmall_medium, mono
        );
        fields!(self, "glyph", kit.glyph =>
            check, check_small, chevron_down, chevron_up, caret_right, triangle_down,
            triangle_right, close, clear, copy, search, lock, eye, eye_off, circle_x, dash
        );
        for (name, spring) in [
            ("control", kit.motion.control),
            ("overlay", kit.motion.overlay),
            ("disclosure", kit.motion.disclosure),
        ] {
            self.scalar(
                &format!("motion/{name}/duration_ms"),
                spring.duration * 1000.,
            );
            self.scalar(&format!("motion/{name}/bounce"), spring.bounce);
        }
        let e = &kit.elevation;
        for (name, layers) in [
            ("raised", e.raised.as_slice()),
            ("floating", &e.floating),
            ("overlay", &e.overlay),
            ("button_neutral", &e.button_neutral),
            ("button_contrast", &e.button_contrast),
            ("elements", &e.elements),
            ("switch_off", &e.switch_off),
            ("switch_on", &e.switch_on),
            ("md", &e.md),
            ("knob", &e.knob),
            ("input", e.input()),
        ] {
            for (i, shadow) in kit.shadow_layers(layers).enumerate() {
                fields!(self, format!("elevation/{name}/{i}"), shadow => x, y, blur, spread, color, inset);
            }
        }
        self.metrics(kit);
    }

    fn metrics(&mut self, kit: &Kit) {
        let m = &kit.metrics;
        let button = m
            .button
            .unwrap_or_else(|| rune_kit::ButtonMetrics::kit(kit));
        let icon = m
            .icon_button
            .unwrap_or_else(|| rune_kit::IconButtonMetrics::kit(kit));
        let switch = m.switch.unwrap_or(rune_kit::SwitchMetrics::NS_SWITCH);
        for (name, size) in [
            ("mini", ControlSize::Mini),
            ("small", ControlSize::Small),
            ("regular", ControlSize::Regular),
            ("large", ControlSize::Large),
            ("extra_large", ControlSize::ExtraLarge),
        ] {
            fields!(self, format!("metrics/button/{name}"), button.get(size) => height, padding_x, radius, icon);
            fields!(self, format!("metrics/icon_button/{name}"), icon.get(size) => size, radius, icon);
            fields!(self, format!("metrics/switch/{name}"), switch.get(size) => track_width, track_height, knob_width, knob_height, inset);
        }
        macro_rules! metric {
            ($key:ident, $ty:ident => $($field:ident),+ $(,)?) => {
                fields!(self, concat!("metrics/", stringify!($key)), m.$key.unwrap_or_else(|| rune_kit::$ty::kit(kit)) => $($field),+)
            };
        }
        metric!(switch_look, SwitchLook => sheen, knob_depth, track_border, track_border_off, track_border_on);
        metric!(field, FieldMetrics => height, large_height, padding_x, radius, focus_width, focus_offset);
        metric!(text_area, TextAreaMetrics => style, padding);
        metric!(focus_ring, FocusRingMetrics => width, offset);
        metric!(checkbox, CheckboxColors => fill, border, mark, unchecked_fill, unchecked_border, size, radius, border_width);
        metric!(checkbox_metrics, CheckboxMetrics => gap, text_gap, label_line_height, description_line_height);
        metric!(radio_look, RadioLook => size, dot_size, sheen, dot_depth, border_width, unchecked_fill, unchecked_border, checked_fill, checked_border, dot_fill);
        metric!(segmented, SegmentedMetrics => height, padding_x, radius, inset, gap);
        metric!(segmented_look, SegmentedLook => track_fill, track_border_width, track_border_color, indicator_fill, indicator_border_width, indicator_border_color, indicator_elevated, hover_fill, active_ink, inactive_ink, flat);
        metric!(progress, ProgressMetrics => height, border_width, track_radius, fill_radius);
        metric!(keybind, KeybindMetrics => height, padding_x, radius, border_width, border_color, label, fill, text_color);
        metric!(standard_switch, StandardSwitchMetrics => track_width, track_height, thumb, inset);
        metric!(badge, BadgeMetrics => height, padding_x, radius, border_width);
        metric!(callout, CalloutMetrics => padding_x, padding_y, gap, radius, border_width, neutral_fill, neutral_border);
        metric!(image_zoom, ImageZoomMetrics => bar_radius, preview_bar_fill, stage_backdrop_fill, stage_bar_fill, stage_bar_border_width, stage_bar_border_color);
        metric!(accordion, AccordionMetrics => radius, border_width, border_color, header_padding_x, header_padding_y, gap, chevron, header_fill, content_fill);
        metric!(tab_strip, TabStripMetrics => radius);
        metric!(dialog, DialogMetrics => radius, padding, title, fill, border_width, border_color);
        metric!(popup_row, PopupRowMetrics => height, radius, selected_fill);
        metric!(select, SelectMetrics => chevron, chevron_box);
        metric!(popover, PopoverMetrics => min_width, max_width, border_width, border_color);
        metric!(menu, MenuMetrics => padding, standard_padding, separator_above, separator_below, standard_separator_above, standard_separator_below, standard_inner_border, border_width, border_color, fill, check_color, selected_fill);
        metric!(popup_backdrop, PopupBackdrop => sigma, fill);
    }

    fn ink(&mut self, ink: &Ink) {
        fields!(self, "", ink =>
            canvas, dot_pitch, frame_label, selection, selection_fill, handle, handle_size,
            measure, on_measure, guide, pixel_grid, component, found, row, on_row, live, field,
            on_presence, presence_edge, paper, tip, gutter, bar_height
        );
        fields!(self, "", ink.context => ask, glass, cell, hatch, hint, tick, text_off, field_hover, secondary_hover, secondary_pressed
        );
        let [r, g, b] = ink.dot;
        Color::srgb_u8(r, g, b).write(self, "dot");
        for (i, color) in ink.presence.iter().enumerate() {
            color[0].write(self, &format!("presence/{i}"));
            color[1].write(self, &format!("presence_end/{i}"));
        }
        fields!(self, "type", ink => display, panel_title, reading, title, tab_label, tab_active, layer_label, layer_active);
        let (large, extra_large) = space::action_sizes(ink.wet.is_some());
        for (name, size) in [
            ("space/hair", space::HAIR),
            ("space/tight", space::TIGHT),
            ("space/label", space::LABEL),
            ("space/row", space::ROW),
            ("space/field", space::FIELD),
            ("space/edge", space::EDGE),
            ("space/group", space::GROUP),
            ("size/mini", space::MINI),
            ("size/small", space::SMALL),
            ("size/regular", space::REGULAR),
            ("size/bar", space::BAR),
            ("size/large", large),
            ("size/extra_large", extra_large),
        ] {
            size.write(self, name);
        }
        for (name, size) in [
            ("control", crate::widgets::CONTROL),
            ("panel_header", crate::widgets::PANEL_HEADER),
            ("panel_heading", crate::widgets::PANEL_HEADING),
            ("panel_footer", crate::widgets::PANEL_FOOTER),
            ("compact_width", crate::layers::COMPACT_WIDTH),
        ] {
            size.write(self, &format!("metrics/{name}"));
        }
    }
}

trait Project {
    fn write(&self, out: &mut Projection, path: &str);
}

impl Project for Color {
    fn write(&self, out: &mut Projection, path: &str) {
        let mut hex = self.hex().to_ascii_uppercase();
        if hex.ends_with("FF") {
            hex.truncate(7);
        }
        out.insert(path, VariableKind::Color, Term::Text(hex), false);
    }
}

impl Project for f32 {
    fn write(&self, out: &mut Projection, path: &str) {
        out.insert(path, VariableKind::Number, Term::Number(*self), false);
    }
}

impl Project for bool {
    fn write(&self, out: &mut Projection, path: &str) {
        out.insert(path, VariableKind::Boolean, Term::Boolean(*self), false);
    }
}

impl Project for rune::Icon {
    fn write(&self, out: &mut Projection, path: &str) {
        out.insert(
            path,
            VariableKind::Text,
            Term::Text(self.name.into()),
            false,
        );
    }
}

impl<T: Project> Project for Option<T> {
    fn write(&self, out: &mut Projection, path: &str) {
        if let Some(value) = self {
            value.write(out, path);
        }
    }
}

impl Project for TextStyle {
    fn write(&self, out: &mut Projection, path: &str) {
        fields!(out, path, self => size, tracking, italic);
        out.scalar(&format!("{path}/weight"), self.weight);
        let line = if self.line_height > 0. {
            self.line_height / self.size
        } else {
            1.25
        };
        out.scalar(&format!("{path}/line_height"), line);
        let family = match self.family {
            Family::Sans => "Geist",
            Family::Mono => "Geist Mono",
            Family::SystemMono => "ui-monospace",
            Family::Named(name) => name,
        };
        out.insert(
            &format!("{path}/family"),
            VariableKind::Text,
            Term::Text(family.into()),
            false,
        );
    }
}

fn source(key: &str) -> String {
    let (scope, role) = key.split_once('/').unwrap();
    let input = match (scope, role) {
        ("menu", "radius/md") => "input/menu/radius",
        (_, "color/bg_accent") => {
            "input/standard/{mode}/action, input/dark/accent, input/classic/accent"
        }
        (_, "color/bg_base") => "input/standard/{mode}/panel, input/dark/sidebar, input/classic/bg",
        (_, "color/text_base") => "input/standard/{mode}/main, input/dark/text, input/classic/fg",
        ("ink", "field") => {
            "input/standard/{mode}/field, input/ink/field_alpha, input/ink/dark/field"
        }
        ("ink", "canvas") => {
            "input/standard/{mode}/canvas, input/dark/canvas, input/ink/dark/canvas"
        }
        (_, role) if role.starts_with("radius/") => return format!("Computed from input/{role}"),
        (_, role) if role.starts_with("type/") => "input/type",
        (_, role) if role.starts_with("metrics/") => "input/metrics and Rune Kit",
        (_, role) if role.starts_with("motion/") || role.starts_with("glyph/") => "Rune Kit",
        ("ink", role) if role.starts_with("space/") || role.starts_with("size/") => {
            return "Set in crates/ink-desktop/src/theme/space.rs".into();
        }
        ("menu", _) => "input/menu and the editor theme",
        ("ink", _) => "input/ink and the editor theme",
        (_, role) if role.starts_with("elevation/floating/") => "input/shadow and input/ink",
        _ => "input/standard, input/dark and input/classic",
    };
    format!("Computed from {input}")
}
