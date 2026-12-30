use super::{Key, Look, check, write_new};
use ink_model::{Document, ExportFormat, ExportSetting};
use ink_scene::{ImageFormat, Scene, deck, film::Cancel};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Keep each output directly inside the chosen folder, even when layer names contain slashes.
pub(crate) fn clean(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    if clean.is_empty() { "Layer" } else { clean }.into()
}

fn filename(name: &str, setting: &ExportSetting) -> String {
    let ext = match setting.format {
        ExportFormat::Png => "png",
        ExportFormat::Jpeg => "jpg",
        ExportFormat::Webp => "webp",
        ExportFormat::Svg => "svg",
        ExportFormat::Pdf => "pdf",
    };
    let stem = format!("{}{}", clean(name), setting.suffix);
    let device = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || ["COM", "LPT"].iter().any(|prefix| {
            device.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    if reserved {
        format!("_{stem}.{ext}")
    } else {
        format!("{stem}.{ext}")
    }
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub enum Issue {
    Duplicate,
    Taken,
    Invalid(String),
}

pub struct Output {
    pub name: String,
    pub size: String,
    pub issue: Option<Issue>,
    key: Key,
    pdf: bool,
}

impl Output {
    fn new(key: &Key, scene: &Scene, id: &str, name: &str, setting: &ExportSetting) -> Self {
        let scale = setting.scale;
        let format = match setting.format {
            ExportFormat::Png => Some(ImageFormat::Png),
            ExportFormat::Jpeg => Some(ImageFormat::Jpeg),
            ExportFormat::Webp => Some(ImageFormat::WebP),
            ExportFormat::Svg | ExportFormat::Pdf => None,
        };
        let pdf = setting.format == ExportFormat::Pdf;
        let dimensions = match format {
            Some(kind) => ink_scene::picture_size(scene, &[id], kind, scale)
                .map(|(w, h)| format!("{w} × {h} px")),
            None if pdf => deck::pdf_page_size(scene, id)
                .map(|(w, h)| format!("{} × {} pt", number(w), number(h))),
            None => ink_scene::svg_area(scene, &[id])
                .map(|area| format!("{} × {}", number(area.width), number(area.height))),
        };
        let (size, issue) = match dimensions {
            Ok(size) => (size, None),
            Err(error) => (String::new(), Some(Issue::Invalid(error))),
        };
        Self {
            name: filename(name, setting),
            size,
            issue,
            pdf,
            key: Key {
                ids: vec![id.to_owned()],
                look: Look {
                    scale,
                    background: None,
                },
                format,
                scene: key.scene.clone(),
                tab: key.tab,
                revision: key.revision,
                page: key.page.clone(),
            },
        }
    }

    fn save(
        &self,
        document: &Document,
        scene: &Scene,
        path: &Path,
        cancel: &Cancel,
    ) -> anyhow::Result<Vec<String>> {
        if self.pdf {
            // The PDF scale sets the resolution of embedded effects, never the page dimensions.
            let pdf = deck::pdf(document, scene, &self.key.ids, 2.).map_err(anyhow::Error::msg)?;
            write_new(path, &pdf.bytes, cancel, |_| {})?;
            Ok(pdf.warnings)
        } else {
            let (_, warnings) = self.key.save(document, scene, path, cancel, |_| {})?;
            Ok(warnings)
        }
    }
}

fn number(value: f32) -> String {
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

/// The preview and writer use the exact same immutable document and resolved scene.
pub struct Plan {
    pub outputs: Vec<Output>,
    pub skipped: usize,
    folder: Option<PathBuf>,
    document: Arc<Document>,
    scene: Arc<Scene>,
}

impl Plan {
    pub fn new(
        key: &Key,
        document: Arc<Document>,
        folder: Option<PathBuf>,
        cancel: &Cancel,
    ) -> anyhow::Result<Self> {
        let scene = key
            .scene
            .0
            .upgrade()
            .ok_or(ink_scene::PictureError::Cancelled)?;
        let mut names = HashMap::new();
        let mut outputs: Vec<Output> = Vec::new();
        let mut skipped = 0;
        for id in &key.ids {
            check(cancel)?;
            let item = scene
                .get(id)
                .ok_or_else(|| anyhow::anyhow!("Missing layer {id}"))?;
            if !item.visible || item.node.export_settings.is_empty() {
                skipped += 1;
                continue;
            }
            for setting in &item.node.export_settings {
                check(cancel)?;
                setting.validate().map_err(anyhow::Error::msg)?;
                let mut output = Output::new(key, &scene, id, &item.node.name, setting);
                if let Some(first) = names.insert(output.name.to_lowercase(), outputs.len()) {
                    outputs[first].issue = Some(Issue::Duplicate);
                    output.issue = Some(Issue::Duplicate);
                } else if let Some(folder) = &folder {
                    match exists(&folder.join(&output.name)) {
                        Ok(true) => output.issue = Some(Issue::Taken),
                        Err(error) => output.issue = Some(Issue::Invalid(error.to_string())),
                        Ok(false) => {}
                    }
                }
                outputs.push(output);
            }
        }
        Ok(Self {
            outputs,
            skipped,
            folder,
            document,
            scene,
        })
    }

    pub fn ready(&self) -> bool {
        self.folder.is_some()
            && !self.outputs.is_empty()
            && self.outputs.iter().all(|o| o.issue.is_none())
    }

    pub fn save(
        &self,
        cancel: &Cancel,
        mut saved: impl FnMut(usize),
    ) -> anyhow::Result<Vec<String>> {
        anyhow::ensure!(
            self.ready(),
            "Check the folder and filenames before exporting"
        );
        let folder = self.folder.as_ref().unwrap();
        // Files may have appeared since the preview. Check the entire set again before writing.
        for output in &self.outputs {
            check(cancel)?;
            if exists(&folder.join(&output.name))? {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} already exists", output.name),
                )
                .into());
            }
        }
        let mut warnings = Vec::new();
        for (index, output) in self.outputs.iter().enumerate() {
            check(cancel)?;
            let path = folder.join(&output.name);
            warnings.extend(output.save(&self.document, &self.scene, &path, cancel)?);
            saved(index + 1);
        }
        Ok(warnings)
    }
}
