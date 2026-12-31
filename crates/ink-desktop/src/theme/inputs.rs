//! Both the editor and the design exporter resolve the same authored DTCG inputs.

use std::{collections::BTreeMap, sync::LazyLock};

use anyhow::{Context, Result, bail, ensure};
use ink_model::{DesignSystem, Term, Theme, Variable, design::tokens};
use rune::{Color, TextStyle};
use rune_kit::{PaletteSeed, Radius};
use serde_json::Value;

use super::{Ink, Role, Roles};

const SOURCE: &str = include_str!("../../../../design/ink-ui.tokens.json");

pub(super) static INPUTS: LazyLock<Inputs> = LazyLock::new(|| {
    Inputs::parse(SOURCE)
        .expect("invalid design/ink-ui.tokens.json")
        .0
});

pub(super) struct Inputs {
    pub blume: Roles,
    pub wet: WetStyle,
    pub dark: Appearance,
    pub light: Appearance,
    pub radius: Radius,
    pub ui: TextStyle,
    pub ui_medium: TextStyle,
    pub small: TextStyle,
    pub small_medium: TextStyle,
    pub mono: TextStyle,
    pub field_alpha: f32,
    pub segmented_padding: f32,
    pub radio_border: f32,
    pub shadow_y: f32,
    pub shadow_blur: f32,
    pub menu: Menu,
}

pub(super) struct WetStyle {
    pub ink: super::Wet,
    pub dim: Color,
    pub track: Color,
    pub error: Color,
    pub menu_padding: f32,
    pub menu_row: f32,
    pub display: TextStyle,
    pub reading: TextStyle,
    pub title: TextStyle,
}

impl WetStyle {
    fn read(read: &mut Reader) -> Result<Self> {
        let mut pair = |name| -> Result<_> {
            Ok([
                read.color(&format!("wet/agent/{name}/0"))?,
                read.color(&format!("wet/agent/{name}/1"))?,
            ])
        };
        Ok(Self {
            ink: super::Wet {
                claude: pair("claude")?,
                codex: pair("codex")?,
                other: pair("other")?,
                blue: read.color("wet/blue")?,
                chosen: read.color("wet/chosen")?,
                deep: read.color("wet/deep")?,
                edge: read.color("wet/edge")?,
                line: read.color("wet/line")?,
                pale: read.color("wet/pale")?,
            },
            dim: read.color("wet/dim")?,
            track: read.color("wet/track")?,
            error: read.color("wet/error")?,
            menu_padding: read.px("wet/menu_padding")?,
            menu_row: read.positive("wet/menu_row")?,
            display: read.font_at("wet/type/display")?,
            reading: read.font_at("wet/type/reading")?,
            title: read.font_at("wet/type/title")?,
        })
    }
}

pub(super) struct Appearance {
    pub standard: Standard,
    pub seed: PaletteSeed,
    pub muted: Color,
    pub border: Color,
    pub ink: Ink,
    pub hover: f32,
    pub pressed: f32,
    pub shadow: f32,
    pub menu_hover: f32,
    pub menu_shadow: f32,
}

pub(super) struct Menu {
    pub label: TextStyle,
    pub detail: TextStyle,
    pub radius: f32,
    pub row: f32,
    pub row_radius: f32,
    pub padding: f32,
    pub separator_gap: f32,
    pub border_width: f32,
    pub border_muted: f32,
    pub border_edge: f32,
    pub near_y: f32,
    pub near_blur: f32,
    pub near_alpha: f32,
    pub far_y: f32,
    pub far_blur: f32,
}

impl Inputs {
    pub fn appearance(&self, dark: bool) -> &Appearance {
        if dark { &self.dark } else { &self.light }
    }

    pub fn parse(text: &str) -> Result<(Self, BTreeMap<String, Variable>)> {
        let (mut read, variables) = Reader::load(text)?;
        let mut blume = Roles::default();
        for role in Role::ALL {
            let key = format!("dark/{}", role.name());
            if read.0.contains_key(&key) {
                blume.set(*role, read.color(&key)?);
            }
        }
        for role in [
            Role::Canvas,
            Role::SurfaceOverlay,
            Role::Sidebar,
            Role::Accent,
            Role::Text,
        ] {
            ensure!(
                blume.get(role).is_some(),
                "Missing input/dark/{}",
                role.name()
            );
        }

        let dot_pitch = read.positive("ink/dot_pitch")?;
        let handle_size = read.positive("ink/handle_size")?;
        let selection_alpha = read.ratio("ink/selection_fill_alpha")?;
        let pixel_grid = read
            .color("ink/pixel_grid")?
            .alpha(read.ratio("ink/pixel_grid_alpha")?);
        let measure = read.color("ink/measure")?;
        let gutter = read.px("ink/gutter")?;
        let bar_height = read.positive("ink/bar_height")?;
        let mut display = read.font("display")?;
        display.tracking = -0.7;
        let panel_title = read.font("panel_title")?;
        let reading = read.font("reading")?;
        let title = read.font("title")?;
        let tab_label = read.font("tab_label")?;
        let tab_active = read.font("tab_active")?;
        let layer_label = read.font("layer_label")?;
        let layer_active = read.font("layer_active")?;

        let mut appearance = |mode: &str, palette: &str| -> Result<Appearance> {
            let key = |name| format!("ink/{mode}/{name}");
            let selection = read.color(&key("selection"))?;
            let seed = PaletteSeed {
                bg: read.color(&format!("{palette}/bg"))?,
                fg: read.color(&format!("{palette}/fg"))?,
                accent: read.color(&format!("{palette}/accent"))?,
            };
            let fallback = rune_kit::Kit::from_palette(seed);
            let found = read
                .color(&key("found"))?
                .alpha(read.ratio(&key("found_alpha"))?);
            let mut presence = [[Color::WHITE; 2]; ink_owner::SESSION_SLOTS];
            for (index, color) in presence.iter_mut().enumerate() {
                *color = [
                    read.color(&format!("ink/{mode}/presence/{index}"))?,
                    read.color(&format!("ink/{mode}/presence_end/{index}"))?,
                ];
            }
            Ok(Appearance {
                standard: Standard::read(&mut read, mode)?,
                seed,
                muted: read.color(&format!("{palette}/muted"))?,
                border: read.color(&format!("{palette}/border"))?,
                hover: read.ratio(&key("hover_alpha"))?,
                pressed: read.ratio(&key("pressed_alpha"))?,
                shadow: read.ratio(&key("shadow_alpha"))?,
                menu_hover: read.ratio(&key("menu_hover"))?,
                menu_shadow: read.ratio(&key("menu_shadow_alpha"))?,
                ink: Ink {
                    wet: None,
                    canvas: read.color(&key("canvas"))?,
                    dot: super::roles::bytes(read.color(&key("dot"))?),
                    dot_pitch,
                    frame_label: read.color(&key("frame_label"))?,
                    selection,
                    selection_fill: selection.alpha(selection_alpha),
                    handle: Color::WHITE,
                    handle_size,
                    measure,
                    on_measure: Color::WHITE,
                    guide: read.color(&key("guide"))?,
                    pixel_grid,
                    component: read.color(&key("component"))?,
                    found,
                    row: read.color(&key("row"))?,
                    on_row: read.color(&key("on_row"))?,
                    live: read.color(&key("live"))?,
                    field: read.color(&key("field"))?,
                    presence,
                    context: super::Context::from_kit(&fallback),
                    on_presence: read.color(&key("on_presence"))?,
                    presence_edge: read.color(&key("presence_edge"))?,
                    paper: read.color(&key("paper"))?,
                    tip: read.color(&key("tip"))?,
                    gutter,
                    bar_height,
                    display,
                    panel_title,
                    reading,
                    title,
                    tab_label,
                    tab_active,
                    layer_label,
                    layer_active,
                },
            })
        };
        let inputs = Self {
            blume,
            dark: appearance("dark", "classic")?,
            light: appearance("light", "light")?,
            wet: WetStyle::read(&mut read)?,
            radius: Radius {
                xs: read.px("radius/xs")?,
                sm: read.px("radius/sm")?,
                md: read.px("radius/md")?,
                lg: read.px("radius/lg")?,
                xl: read.px("radius/xl")?,
            },
            ui: read.font("ui")?,
            ui_medium: read.font("ui_medium")?,
            small: read.font("small")?,
            small_medium: read.font("small_medium")?,
            mono: read.font("mono")?.mono(),
            field_alpha: read.ratio("ink/field_alpha")?,
            segmented_padding: read.px("metrics/segmented_padding_x")?,
            radio_border: read.px("metrics/radio_border_width")?,
            shadow_y: read.px("shadow/y")?,
            shadow_blur: read.px("shadow/blur")?,
            menu: Menu {
                label: read.font("menu")?,
                detail: read.font("menu_small")?,
                radius: read.px("menu/radius")?,
                row: read.positive("menu/row")?,
                row_radius: read.px("menu/row_radius")?,
                padding: read.px("menu/padding")?,
                separator_gap: read.px("menu/separator_gap")?,
                border_width: read.px("menu/border_width")?,
                border_muted: read.ratio("menu/border_muted")?,
                border_edge: read.ratio("menu/border_edge")?,
                near_y: read.px("menu/near_y")?,
                near_blur: read.px("menu/near_blur")?,
                near_alpha: read.ratio("menu/near_alpha")?,
                far_y: read.px("menu/far_y")?,
                far_blur: read.px("menu/far_blur")?,
            },
        };
        if let Some(key) = read.0.keys().next() {
            bail!("The desktop does not use input/{key}");
        }
        Ok((inputs, variables))
    }
}

struct Reader(BTreeMap<String, (Term, bool)>);

impl Reader {
    fn load(text: &str) -> Result<(Self, BTreeMap<String, Variable>)> {
        let text = text.trim_start_matches('\u{feff}');
        let file: Value = serde_json::from_str(text)?;
        ensure!(
            file["$extensions"]["ink"]["version"] == 1,
            "Expected Ink UI tokens version 1"
        );
        let import = tokens::import(&DesignSystem::default(), text).map_err(anyhow::Error::msg)?;
        ensure!(import.notes.is_empty(), "{}", import.notes.join("\n"));
        ensure!(
            import.styles.is_empty() && import.themes.is_empty(),
            "Theme inputs must be unthemed variables"
        );
        let mut system = DesignSystem {
            variables: import.variables,
            ..Default::default()
        };
        let mut resolved = BTreeMap::new();
        for (name, variable) in &mut system.variables {
            ensure!(variable.values.len() == 1, "{name} must have one value");
            let node = name.split('/').fold(&file, |node, key| &node[key]);
            let kind = &node["$type"];
            let value = &node["$value"];
            variable.unitless = kind == "number";
            if let Some(target) = variable.aliases().next() {
                let to = target.split('/').fold(&file, |node, key| &node[key]);
                ensure!(
                    kind == &to["$type"],
                    "Incompatible units in {name} and {target}"
                );
                continue;
            }
            match kind.as_str() {
                Some("number") => ensure!(value.is_number(), "Expected a number at {name}"),
                Some("dimension") => ensure!(
                    value["unit"] == "px" && value["value"].is_number(),
                    "Expected px at {name}"
                ),
                Some("color") => {
                    let hex = value
                        .as_str()
                        .is_some_and(|s| s.starts_with('#') && s.len() == 7);
                    let rgb = value["colorSpace"] == "srgb"
                        && value["components"].as_array().is_some_and(|parts| {
                            parts.len() == 3
                                && parts
                                    .iter()
                                    .all(|v| v.as_f64().is_some_and(|v| (0.0..=1.0).contains(&v)))
                        });
                    ensure!(
                        hex || rgb && value.get("alpha").is_none_or(|a| a.as_f64() == Some(1.)),
                        "Expected an opaque sRGB colour at {name}"
                    );
                }
                _ => bail!("Unsupported type at {name}"),
            }
        }
        for (name, variable) in &system.variables {
            let key = name
                .strip_prefix("input/")
                .context("Expected the input group")?;
            let term = system
                .resolve(name, &Theme::new())
                .map_err(anyhow::Error::msg)?;
            resolved.insert(key.to_owned(), (term.clone(), variable.unitless));
        }
        Ok((Self(resolved), system.variables))
    }

    fn color(&mut self, name: &str) -> Result<Color> {
        match self.0.remove(name) {
            Some((Term::Text(s), false)) => {
                rune::color::hex(&s).with_context(|| format!("Invalid input/{name}"))
            }
            _ => bail!("Expected colour input/{name}"),
        }
    }

    fn number(&mut self, name: &str, unitless: bool) -> Result<f32> {
        match self.0.remove(name) {
            Some((Term::Number(n), bare)) if bare == unitless => Ok(n),
            _ if unitless => bail!("Expected a unitless number at input/{name}"),
            _ => bail!("Expected a length in px at input/{name}"),
        }
    }

    fn px(&mut self, name: &str) -> Result<f32> {
        let value = self.number(name, false)?;
        ensure!(value >= 0., "Negative input/{name}");
        Ok(value)
    }

    fn positive(&mut self, name: &str) -> Result<f32> {
        let value = self.px(name)?;
        ensure!(value > 0., "Expected positive input/{name}");
        Ok(value)
    }

    fn ratio(&mut self, name: &str) -> Result<f32> {
        let value = self.number(name, true)?;
        ensure!(
            (0.0..=1.0).contains(&value),
            "Expected input/{name} in 0..1"
        );
        Ok(value)
    }

    fn font(&mut self, name: &str) -> Result<TextStyle> {
        self.font_at(&format!("type/{name}"))
    }

    fn font_at(&mut self, name: &str) -> Result<TextStyle> {
        let size = self.positive(&format!("{name}/size"))?;
        let weight = self.number(&format!("{name}/weight"), true)?;
        let height = self.positive(&format!("{name}/height"))?;
        ensure!(
            (0.1..=4096.).contains(&size) && (0.1..=100.).contains(&(height / size)),
            "Invalid text size or line height at input/{name}"
        );
        ensure!(
            (1.0..=1000.0).contains(&weight) && weight.fract() == 0.,
            "Invalid input/{name}/weight"
        );
        Ok(TextStyle::new(size, weight).lh(height))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Standard {
    pub canvas: Color,
    pub panel: Color,
    pub ask: Color,
    pub bar: Color,
    pub glass: Color,
    pub edge: Color,
    pub line: Color,
    pub field: Color,
    pub field_hover: Color,
    pub cell: Color,
    pub row: Color,
    pub row_hover: Color,
    pub chip: Color,
    pub active: Color,
    pub track: Color,
    pub main: Color,
    pub soft: Color,
    pub second: Color,
    pub dim: Color,
    pub off: Color,
    pub action: Color,
    pub on_action: Color,
    pub action_hover: Color,
    pub action_pressed: Color,
    pub secondary: Color,
    pub secondary_hover: Color,
    pub secondary_pressed: Color,
    pub disabled: Color,
    pub selection: Color,
    pub grid: Color,
    pub tick: Color,
    pub glass_alpha: f32,
    pub veil_alpha: f32,
    pub grid_alpha: f32,
    pub hatch_alpha: f32,
    pub hint_alpha: f32,
    pub shadow_alpha: f32,
}

impl Standard {
    fn read(read: &mut Reader, mode: &str) -> Result<Self> {
        let key = |role: &str| format!("standard/{mode}/{role}");
        Ok(Self {
            canvas: read.color(&key("canvas"))?,
            panel: read.color(&key("panel"))?,
            ask: read.color(&key("ask"))?,
            bar: read.color(&key("bar"))?,
            glass: read.color(&key("glass"))?,
            edge: read.color(&key("edge"))?,
            line: read.color(&key("line"))?,
            field: read.color(&key("field"))?,
            field_hover: read.color(&key("field_hover"))?,
            cell: read.color(&key("cell"))?,
            row: read.color(&key("row"))?,
            row_hover: read.color(&key("row_hover"))?,
            chip: read.color(&key("chip"))?,
            active: read.color(&key("active"))?,
            track: read.color(&key("track"))?,
            main: read.color(&key("main"))?,
            soft: read.color(&key("soft"))?,
            second: read.color(&key("second"))?,
            dim: read.color(&key("dim"))?,
            off: read.color(&key("off"))?,
            action: read.color(&key("action"))?,
            on_action: read.color(&key("on_action"))?,
            action_hover: read.color(&key("action_hover"))?,
            action_pressed: read.color(&key("action_pressed"))?,
            secondary: read.color(&key("secondary"))?,
            secondary_hover: read.color(&key("secondary_hover"))?,
            secondary_pressed: read.color(&key("secondary_pressed"))?,
            disabled: read.color(&key("disabled"))?,
            selection: read.color(&key("selection"))?,
            grid: read.color(&key("grid"))?,
            tick: read.color(&key("tick"))?,
            glass_alpha: read.ratio(&key("glass_alpha"))?,
            veil_alpha: read.ratio(&key("veil_alpha"))?,
            grid_alpha: read.ratio(&key("grid_alpha"))?,
            hatch_alpha: read.ratio(&key("hatch_alpha"))?,
            hint_alpha: read.ratio(&key("hint_alpha"))?,
            shadow_alpha: read.ratio(&key("shadow_alpha"))?,
        })
    }
}
