use crate::report::Report;
use ink_model::{ExportFormat, ExportSetting, MAX_EXPORT_SETTINGS, Node};
use open_pencil_fig::model::{ExportConstraintType, ImageType, NodeChange};

pub(super) fn read(fields: &NodeChange, node: &mut Node, report: &mut Report) {
    for row in fields.export_settings().into_iter().flatten() {
        if node.export_settings.len() == MAX_EXPORT_SETTINGS {
            report.add(
                format!("Only the first {MAX_EXPORT_SETTINGS} export settings fit"),
                &node.name,
            );
            break;
        }
        let format = match &row.image_type {
            None | Some(ImageType::Png) => ExportFormat::Png,
            Some(ImageType::Jpeg) => ExportFormat::Jpeg,
            Some(ImageType::Svg) => ExportFormat::Svg,
            Some(ImageType::Pdf) => ExportFormat::Pdf,
            Some(ImageType::Unlisted(name)) if name.as_str() == "WEBP" => ExportFormat::Webp,
            _ => {
                report.add("Unsupported export formats were left out", &node.name);
                continue;
            }
        };
        let mut scale = match &row.constraint {
            None => 1.,
            Some(c) if c.r#type == ExportConstraintType::ContentScale => c.value as f32,
            Some(_) => {
                report.add(
                    "Exports with a fixed width or height were left out",
                    &node.name,
                );
                continue;
            }
        };
        if format.is_vector() && scale != 1. {
            report.add("SVG and PDF exports use the layer's size", &node.name);
            scale = 1.;
        }
        let setting = ExportSetting {
            scale,
            format,
            suffix: row.suffix.clone().unwrap_or_default(),
        };
        if setting.validate().is_ok() {
            node.export_settings.push(setting);
        } else {
            report.add(
                "Exports with an invalid scale or suffix were left out",
                &node.name,
            );
        }
    }
}
