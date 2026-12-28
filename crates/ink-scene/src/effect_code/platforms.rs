//! The files for each platform.

use super::{
    EffectControl, EffectFile, EffectSetting, EffectSource, EffectTarget,
    names::{self, number, numbers},
    template::render,
};
use crate::shader::{
    Program,
    port::{Dialect, translate, uniform},
};
use ink_model::Blend;
use std::fmt::Write as _;

struct Writer<'a> {
    source: &'a EffectSource,
    program: &'a Program,
    settings: &'a [EffectSetting],
    flags: Vec<&'static str>,
    /// What every template can use.
    shared: Vec<(&'static str, String)>,
}

pub(super) fn write(
    source: &EffectSource,
    program: &Program,
    settings: &[EffectSetting],
    warnings: &[String],
    targets: &[EffectTarget],
) -> Vec<EffectFile> {
    let reads = program.reads();
    let mut flags: Vec<_> = [
        ("layer", reads.layer),
        ("backdrop", reads.backdrop),
        ("pictures", reads.layer || reads.backdrop),
        ("outline", reads.outline),
        ("pointer", reads.pointer),
        ("time", reads.time),
    ]
    .into_iter()
    .filter_map(|(flag, on)| on.then_some(flag))
    .collect();
    flags.extend(targets.iter().map(|target| target.id()));
    let ty = names::type_name(&source.name);
    let slug = names::slug(&source.name);
    let shared = vec![
        // The comment that holds it is also inside the page.
        ("title", names::line(&source.name).replace(['<', '>'], "")),
        ("heading", names::markup(&source.name)),
        ("variable", names::variable(&ty)),
        ("name", ty.clone()),
        (
            "package",
            format!("com.example.ink{}", slug.replace('-', "")),
        ),
        ("function", format!("ink_{}", slug.replace('-', "_"))),
        ("type", ty.clone()),
        ("width", number(source.size[0])),
        ("height", number(source.size[1])),
        ("corner", number(source.corner)),
        ("moves", reads.time.to_string()),
    ];
    let writer = Writer {
        source,
        program,
        settings,
        flags,
        shared,
    };
    let mut files = vec![writer.readme(warnings), writer.record(warnings)];
    for target in EffectTarget::ALL {
        if !targets.contains(&target) {
            continue;
        }
        files.extend(match target {
            EffectTarget::Web => writer.web(),
            EffectTarget::ReactNative => writer.react_native(&ty),
            EffectTarget::SwiftUi => writer.swiftui(&ty),
            EffectTarget::Android => writer.android(&ty, &slug.replace('-', "")),
        });
    }
    files
}

fn file(path: impl Into<String>, text: String) -> EffectFile {
    EffectFile {
        path: path.into(),
        text,
    }
}

impl Writer<'_> {
    fn render(&self, template: &str, values: Vec<(&'static str, String)>) -> String {
        let mut all = values;
        all.extend(self.shared.iter().cloned());
        render(template, &self.flags, &all)
    }

    /// One piece of text for each setting.
    fn each(&self, write: impl Fn(&EffectSetting) -> String) -> String {
        self.settings.iter().map(write).collect()
    }

    /// From the colour of the program to what the platform puts on the screen, with the colour
    /// multiplied by its alpha. Like the canvas, most effects go over the content they read,
    /// while linked effects and the presets that reshape a layer replace it.
    fn finish(&self) -> String {
        let shader = &self.source.shader;
        let linked = shader.linked_code.is_some();
        let mut out = String::from(if linked {
            "    vec4 ink_color = vec4(min(ink_result.rgb, vec3(ink_result.a)), ink_result.a);\n"
        } else {
            "    vec4 ink_color = vec4(ink_result.rgb * ink_result.a, ink_result.a);\n"
        });
        let opacity = number_with_point(self.source.opacity);
        if self.program.reads().layer {
            out.push_str(if linked {
                "    vec4 ink_under = LAYER;\n"
            } else {
                "    vec4 ink_under = LAYER;\n    ink_under.rgb *= ink_under.a;\n"
            });
            let reshapes = shader
                .preset()
                .is_some_and(|preset| preset.category == "Shape");
            if ((linked && self.source.list == super::EffectList::Effect) || reshapes)
                && self.source.blend == Blend::Normal
            {
                if self.source.opacity != 1. {
                    let _ = writeln!(out, "    ink_color = mix(ink_under, ink_color, {opacity});");
                } else {
                    out.truncate(out.find("    vec4 ink_under").unwrap_or(out.len()));
                }
                return out;
            }
            if self.source.opacity != 1. {
                let _ = writeln!(out, "    ink_color *= {opacity};");
            }
            out.push_str("    ink_color += ink_under * (1.0 - ink_color.a);\n");
        } else if self.source.opacity != 1. {
            let _ = writeln!(out, "    ink_color *= {opacity};");
        }
        out
    }

    fn shader(&self, template: &str, dialect: Dialect) -> String {
        let port = self.program.port(dialect);
        let under = match dialect {
            Dialect::Metal => "ink_layer(layer, ink_size, ink_point / ink_size)",
            _ => "ink_layer(ink_point / ink_size)",
        };
        let finish = self.finish().replace("LAYER", under);
        let sampled = if self.source.shader.linked_code.is_some() {
            "return found;"
        } else {
            "return found.a > 0.0 ? vec4(found.rgb / found.a, found.a) : vec4(0.0);"
        };
        let uniforms = self.each(|setting| {
            let ty = lanes_type(setting.value.len());
            format!("uniform {ty} {};\n", uniform(&setting.name))
        });
        let params = self.params();
        self.render(
            template,
            vec![
                ("helpers", port.helpers),
                (
                    "body",
                    format!("{}{}", port.body, translate(dialect, &finish)),
                ),
                ("sampled", translate(dialect, sampled).trim_end().into()),
                ("uniforms", uniforms),
                ("params", params),
            ],
        )
    }

    /// The arguments after the size in Metal, in the order the Swift file passes them.
    fn params(&self) -> String {
        let reads = self.program.reads();
        let own = [
            (reads.backdrop, "texture2d<half> ink_background"),
            (reads.outline, "float ink_corner"),
            (reads.time, "float ink_time"),
            (reads.pointer, "float2 ink_pointer"),
        ];
        let own = own
            .into_iter()
            .filter_map(|(on, text)| on.then(|| text.to_owned()));
        let settings = self.settings.iter().map(|setting| {
            let ty = lanes_type(setting.value.len()).replace("vec", "float");
            format!("{ty} {}", uniform(&setting.name))
        });
        own.chain(settings)
            .map(|param| format!(",\n    {param}"))
            .collect()
    }

    fn web(&self) -> Vec<EffectFile> {
        let shader = self.shader(include_str!("templates/web.frag"), Dialect::Glsl);
        let controls = self.each(|setting| {
            let (kind, range) = match setting.control {
                EffectControl::Number { min, max, step } => (
                    "number",
                    format!(
                        ", min: {}, max: {}, step: {}",
                        number(min),
                        number(max),
                        number(step)
                    ),
                ),
                EffectControl::Switch => ("switch", String::new()),
                EffectControl::Color => ("color", String::new()),
                EffectControl::Point => ("point", String::new()),
            };
            format!(
                "  {}: {{ label: {}, type: \"{kind}\", uniform: \"{}\", lanes: {}, value: [{}]{range} }},\n",
                setting.key,
                names::quoted(&setting.label),
                uniform(&setting.name),
                setting.value.len(),
                numbers(&setting.value, ""),
            )
        });
        let example = self.settings.first().map_or(String::new(), |setting| {
            format!("{}: [{}]", setting.key, numbers(&setting.value, ""))
        });
        let module = self.render(
            include_str!("templates/web.js"),
            vec![
                ("shader", shader.trim_end().into()),
                ("controls", format!("{{\n{controls}}}")),
                ("example", example),
            ],
        );
        let inline = module.replace("\nexport ", "\n");
        let page = self.render(include_str!("templates/web.html"), vec![("module", inline)]);
        vec![file("web/effect.js", module), file("web/index.html", page)]
    }

    fn react_native(&self, ty: &str) -> Vec<EffectFile> {
        let shader = self.shader(include_str!("templates/skia.sksl"), Dialect::Sksl);
        let fields = self.each(|setting| {
            let ty = match (&setting.control, setting.value.len()) {
                (EffectControl::Switch, _) => "boolean".into(),
                (_, 1) => "number".into(),
                (_, lanes) => format!("[{}]", vec!["number"; lanes].join(", ")),
            };
            format!("  /** {} */\n  {}: {ty};\n", comment(setting), setting.key)
        });
        let defaults = self.each(|setting| {
            let value = match (&setting.control, setting.value.as_slice()) {
                (EffectControl::Switch, value) => (value[0] != 0.).to_string(),
                (_, [one]) => number(*one),
                (_, many) => format!("[{}]", numbers(many, "")),
            };
            format!("  {}: {value},\n", setting.key)
        });
        let values = self.each(|setting| {
            let name = uniform(&setting.name);
            let key = &setting.key;
            match setting.control {
                EffectControl::Switch => format!("      {name}: settings.{key} ? 1 : 0,\n"),
                _ => format!("      {name}: settings.{key},\n"),
            }
        });
        let text = self.render(
            include_str!("templates/react_native.tsx"),
            vec![
                ("shader", shader),
                ("fields", fields),
                ("defaults", defaults),
                ("values", values),
            ],
        );
        vec![file(format!("react-native/{ty}Effect.tsx"), text)]
    }

    fn swiftui(&self, ty: &str) -> Vec<EffectFile> {
        let metal = self.shader(include_str!("templates/swiftui.metal"), Dialect::Metal);
        let fields = self.each(|setting| {
            let key = &setting.key;
            let value = numbers(&setting.value, "");
            let field = match (&setting.control, setting.value.len()) {
                (EffectControl::Switch, _) => format!("{key} = {}", setting.value[0] != 0.),
                (_, 1) => format!("{key}: Double = {value}"),
                (_, lanes) => format!("{key} = SIMD{lanes}<Double>({value})"),
            };
            format!("    /// {}\n    public var {field}\n", comment(setting))
        });
        let values = self.each(|setting| {
            let key = &setting.key;
            let argument = match (&setting.control, setting.value.len()) {
                (EffectControl::Switch, _) => format!(".float(settings.{key} ? 1.0 : 0.0)"),
                (_, 1) => format!(".float(settings.{key})"),
                (_, lanes) => {
                    let parts: Vec<_> = ["x", "y", "z", "w"][..lanes]
                        .iter()
                        .map(|lane| format!("settings.{key}.{lane}"))
                        .collect();
                    format!(".float{lanes}({})", parts.join(", "))
                }
            };
            format!("                {argument},\n")
        });
        let swift = self.render(
            include_str!("templates/swiftui.swift"),
            vec![("fields", fields), ("values", values)],
        );
        vec![
            file(format!("swiftui/{ty}Effect.swift"), swift),
            file(format!("swiftui/{ty}Effect.metal"), metal),
        ]
    }

    fn android(&self, ty: &str, folder: &str) -> Vec<EffectFile> {
        let shader = self.shader(include_str!("templates/skia.sksl"), Dialect::Sksl);
        let fields = self.each(|setting| {
            let key = &setting.key;
            let field = match (&setting.control, setting.value.as_slice()) {
                (EffectControl::Switch, value) => format!("var {key} = {}", value[0] != 0.),
                (_, [one]) => format!("var {key} = {}f", number(*one)),
                (_, many) => format!("val {key} = floatArrayOf({})", numbers(many, "f")),
            };
            format!("    /** {} */\n    {field}\n", comment(setting))
        });
        let values = self.each(|setting| {
            let value = match setting.control {
                EffectControl::Switch => format!("if (settings.{}) 1f else 0f", setting.key),
                _ => format!("settings.{}", setting.key),
            };
            let name = uniform(&setting.name);
            format!("        shader.setFloatUniform(\"{name}\", {value})\n")
        });
        let rows = self.each(|setting| {
            let key = &setting.key;
            let label = names::kotlin(&setting.label);
            let row = match setting.control {
                EffectControl::Number { min, max, .. } => format!(
                    "slider({label}, {}f, {}f, settings.{key}) {{ settings.{key} = it }}",
                    number(min),
                    number(max)
                ),
                EffectControl::Switch => {
                    format!("toggle({label}, settings.{key}) {{ settings.{key} = it }}")
                }
                EffectControl::Color => {
                    let all = ["red", "green", "blue", "opacity"];
                    let names = all[..setting.value.len()]
                        .iter()
                        .map(|name| format!("\"{name}\""))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("lanes({label}, listOf({names}), settings.{key})")
                }
                EffectControl::Point => {
                    format!("lanes({label}, listOf(\"X\", \"Y\"), settings.{key})")
                }
            };
            format!("            {row}\n")
        });
        let code = format!("android/app/src/main/java/com/example/ink{folder}");
        let label = names::resource(&self.source.name);
        let plain = |template: &str| self.render(template, Vec::new());
        vec![
            file(
                format!("{code}/{ty}Effect.kt"),
                self.render(
                    include_str!("templates/android/Effect.kt"),
                    vec![("shader", shader), ("fields", fields), ("values", values)],
                ),
            ),
            file(
                format!("{code}/MainActivity.kt"),
                self.render(
                    include_str!("templates/android/MainActivity.kt"),
                    vec![("rows", rows)],
                ),
            ),
            file(
                "android/app/src/main/AndroidManifest.xml",
                plain(include_str!("templates/android/AndroidManifest.xml")),
            ),
            file(
                "android/app/src/main/res/values/strings.xml",
                self.render(
                    include_str!("templates/android/strings.xml"),
                    vec![("label", label)],
                ),
            ),
            file(
                "android/app/build.gradle.kts",
                plain(include_str!("templates/android/build.gradle.kts")),
            ),
            file(
                "android/settings.gradle.kts",
                plain(include_str!("templates/android/settings.gradle.kts")),
            ),
            file(
                "android/gradle/wrapper/gradle-wrapper.properties",
                plain(include_str!("templates/android/gradle-wrapper.properties")),
            ),
        ]
    }

    /// The settings for another program to read.
    fn record(&self, warnings: &[String]) -> EffectFile {
        let settings: Vec<_> = self.settings.iter().map(EffectSetting::json).collect();
        let reads = self.program.reads();
        let record = serde_json::json!({
            "name": self.source.name,
            "size": self.source.size.map(exact),
            "corner": exact(self.source.corner),
            "opacity": exact(self.source.opacity),
            "blend": self.source.blend,
            "moves": reads.time,
            "follows_pointer": reads.pointer,
            "changes_content": reads.layer,
            "needs_backdrop": reads.backdrop,
            "settings": settings,
            "notes": warnings,
        });
        let text = serde_json::to_string_pretty(&record).unwrap_or_default();
        file("effect.json", text + "\n")
    }

    fn readme(&self, warnings: &[String]) -> EffectFile {
        let ty = names::type_name(&self.source.name);
        let mut settings = String::new();
        if !self.settings.is_empty() {
            settings
                .push_str("## Settings\n\n| Setting | Property | Value |\n| --- | --- | --- |\n");
            for setting in self.settings {
                let _ = writeln!(
                    settings,
                    "| {} | `{}` | {} |",
                    names::markup(&setting.label).replace('|', "\\|"),
                    setting.key,
                    numbers(&setting.value, "")
                );
            }
        }
        let mut notes = String::new();
        if !warnings.is_empty() {
            notes.push_str("\n## Differences from the design\n\n");
            for warning in warnings {
                let _ = writeln!(notes, "- {}.", names::markup(warning));
            }
        }
        let swift = if self.program.reads().layer {
            format!(".modifier({ty}Effect())")
        } else {
            format!("{ty}Effect()")
        };
        let text = self.render(
            include_str!("templates/README.md"),
            vec![("settings", settings), ("notes", notes), ("swift", swift)],
        );
        file("README.md", text)
    }
}

impl EffectSetting {
    pub fn json(&self) -> serde_json::Value {
        let mut out = serde_json::json!({
            "name": self.name,
            "property": self.key,
            "label": self.label,
            "value": self.value.iter().copied().map(exact).collect::<Vec<_>>(),
        });
        out["type"] = match self.control {
            EffectControl::Number { min, max, step } => {
                out["min"] = exact(min).into();
                out["max"] = exact(max).into();
                out["step"] = exact(step).into();
                "number"
            }
            EffectControl::Switch => "switch",
            EffectControl::Color => "color",
            EffectControl::Point => "point",
        }
        .into();
        out
    }
}

/// Keeps `0.3` from becoming `0.30000001192092896` in JSON.
fn exact(value: f32) -> f64 {
    number(value).parse().unwrap_or_default()
}

fn lanes_type(lanes: usize) -> String {
    if lanes == 1 {
        "float".into()
    } else {
        format!("vec{lanes}")
    }
}

fn number_with_point(value: f32) -> String {
    format!("{value:?}")
}

fn comment(setting: &EffectSetting) -> String {
    match setting.control {
        EffectControl::Number { min, max, .. } => {
            format!("{}, from {} to {}", setting.label, number(min), number(max))
        }
        EffectControl::Point => format!("{}, as fractions from the bottom left", setting.label),
        _ => setting.label.clone(),
    }
}
