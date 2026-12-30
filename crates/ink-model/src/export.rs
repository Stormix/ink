use serde::{Deserialize, Serialize};

pub const MAX_EXPORT_SETTINGS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Png,
    Jpeg,
    Webp,
    Svg,
    Pdf,
}

impl ExportFormat {
    pub fn is_vector(self) -> bool {
        matches!(self, Self::Svg | Self::Pdf)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSetting {
    pub format: ExportFormat,
    pub scale: f32,
    #[serde(default)]
    pub suffix: String,
}

impl ExportSetting {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.scale > 0. && self.scale <= 4.) {
            return Err("Choose an export scale above zero and up to 4×".into());
        }
        if self.format.is_vector() && self.scale != 1. {
            return Err("SVG and PDF use the layer’s size".into());
        }
        if self.suffix.chars().count() > 80 {
            return Err("Shorten the suffix to 80 characters or fewer".into());
        }
        if self.suffix.contains(char::is_control)
            || self
                .suffix
                .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        {
            return Err(
                "Remove line breaks, slashes and reserved filename characters from the suffix"
                    .into(),
            );
        }
        Ok(())
    }
}
