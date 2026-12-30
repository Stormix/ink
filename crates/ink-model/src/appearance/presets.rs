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

    pub fn apply_to(&self, shader: &mut Shader) -> bool {
        let current = shader.preset();
        if current.is_some_and(|p| p.id == self.id) {
            return false;
        }
        let mut next = self.shader();
        if self.category == "Gradient finishes"
            && current.is_some_and(|p| p.category == self.category)
        {
            let uniforms = &shader.pen_ref()["uniforms"];
            for name in [
                "colorA",
                "colorB",
                "colorC",
                "colorD",
                "colorE",
                "center",
                "gradientAngle",
                "spread",
            ] {
                if let Some(value) = uniforms.get(name) {
                    next.set_uniform(name, value.clone());
                }
            }
        }
        next.mask.clone_from(&shader.mask);
        next.blend = shader.blend;
        next.opacity = shader.opacity;
        next.detail = shader.detail;
        *shader = next;
        true
    }
}

impl Shader {
    /// Match the saved source so editing a preset outside Ink never discards custom code.
    pub fn preset(&self) -> Option<&'static ShaderPreset> {
        let code = self.pen_ref()["code"].as_str()?;
        SHADER_PRESETS.iter().find(|p| p.code == code)
    }
}

macro_rules! preset_code {
    ("finishes", $id:literal) => {
        concat!(
            include_str!("presets/finishes/gradient.glsl"),
            "\n",
            include_str!(concat!("presets/finishes/", $id, ".glsl"))
        )
    };
    ($dir:literal, $id:literal) => {
        include_str!(concat!("presets/", $dir, "/", $id, ".glsl"))
    };
}

macro_rules! presets {
    ($($dir:tt, $category:literal => { $($id:literal => $name:literal),+ $(,)? }),+ $(,)?) => {
        pub const SHADER_PRESETS: &[ShaderPreset] = &[
            $($(ShaderPreset {
                id: $id,
                name: $name,
                category: $category,
                code: preset_code!($dir, $id),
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
    "finishes", "Gradient finishes" => {
        "gradient-smooth" => "Gradient · Smooth",
        "gradient-grain" => "Gradient · Grain",
        "gradient-dither" => "Gradient · Dither",
        "gradient-halftone" => "Gradient · Halftone",
        "gradient-hatch" => "Gradient · Hatch",
        "gradient-fluted" => "Gradient · Fluted",
        "gradient-contour" => "Gradient · Contour",
        "gradient-facet" => "Gradient · Facet",
        "gradient-weave" => "Gradient · Weave",
        "gradient-chrome" => "Gradient · Chrome",
    },
}
