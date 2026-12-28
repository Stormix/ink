use super::Shader;

#[derive(Clone, Copy, Debug)]
pub struct ShaderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub code: &'static str,
}

impl ShaderPreset {
    pub fn shader(&self) -> Shader {
        Shader::from_glsl(self.code)
    }
}

impl Shader {
    /// Match the saved source so editing a preset outside Ink never discards custom code.
    pub fn preset(&self) -> Option<&'static ShaderPreset> {
        let code = self.pen_ref()["code"].as_str()?;
        SHADER_PRESETS.iter().find(|p| p.code == code)
    }
}

macro_rules! presets {
    ($($dir:literal, $category:literal => { $($id:literal => $name:literal),+ $(,)? }),+ $(,)?) => {
        pub const SHADER_PRESETS: &[ShaderPreset] = &[
            $($(ShaderPreset {
                id: $id,
                name: $name,
                category: $category,
                code: include_str!(concat!("presets/", $dir, "/", $id, ".glsl")),
            },)+)+
        ];
    };
}

presets! {
    "backgrounds", "Backgrounds" => {
        "silk" => "Silk",
        "aurora" => "Aurora",
        "grain-gradient" => "Grain gradient",
        "clouds" => "Clouds",
        "glowing-wave" => "Glowing wave",
        "light-rays" => "Light rays",
        "fractal-noise" => "Fractal noise",
        "water-light" => "Water light",
    },
    "glass", "Glass and water" => {
        "liquid-glass" => "Liquid glass",
        "fluted-glass" => "Fluted glass",
        "frost" => "Frost",
        "raindrops" => "Raindrops",
        "ripple" => "Ripple",
        "lens" => "Lens",
        "moving-water" => "Moving water",
    },
    "materials", "Materials" => {
        "paper" => "Paper",
        "linen" => "Linen",
        "brushed-metal" => "Brushed metal",
        "liquid-metal" => "Liquid metal",
        "gummy" => "Gummy",
        "soft-3d-shape" => "Soft 3D shape",
        "foil" => "Foil",
        "hologram" => "Hologram",
    },
    "photos", "Photos" => {
        "duotone" => "Duotone",
        "gradient-map" => "Gradient map",
        "halftone" => "Halftone",
        "dither" => "Dither",
        "film-grain" => "Film grain",
        "light-leak" => "Light leak",
        "bloom" => "Bloom",
        "lens-blur" => "Lens blur",
    },
    "shape", "Shape" => {
        "warp" => "Warp",
        "liquid-merge" => "Liquid merge",
        "pixelate" => "Pixelate",
        "slice-shift" => "Slice shift",
        "displacement" => "Displacement",
        "outline-rings" => "Outline rings",
    },
    "reactions", "Reactions" => {
        "finger-light" => "Finger light",
        "press-ripple" => "Press ripple",
        "shine-sweep" => "Shine sweep",
        "soft-pulse" => "Soft pulse",
    },
}
