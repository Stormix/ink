//! Imports Figma `.fig` files and layers copied from Figma.
//!
//! `open-pencil-fig` reads the records. Images come from the file itself. Nothing is downloaded.

mod components;
mod container;
mod exports;
pub mod full;
mod layers;
pub mod live;
pub mod merge;
pub mod outgoing;
mod tree;
mod vector;

use crate::report::Report;
use container::Archive;
use ink_model::{Document, Page};
use layers::Layers;
use open_pencil_fig::Kind;
use open_pencil_fig::expand::OccurrenceId;
use open_pencil_fig::index::RecordId;
use std::path::Path;

/// A Figma file that is ready to import, page by page.
pub struct File(Archive);

/// One page to choose from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageInfo {
    /// Position to pass to `File::import`.
    pub index: usize,
    pub name: String,
    /// Layers stored on the page, without the contents of instances.
    pub layers: usize,
}

impl File {
    pub fn open(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
        Self::read(bytes)
    }

    pub fn read(bytes: Vec<u8>) -> Result<Self, String> {
        Archive::open(bytes).map(Self)
    }

    /// Reads copied layers from clipboard HTML. `None` when it does not come from Figma.
    pub fn from_html(html: &str) -> Result<Option<Self>, String> {
        Ok(Archive::from_html(html)?.map(Self))
    }

    /// The pages in order. Figma's hidden page for library components is left out.
    pub fn pages(&self) -> Result<Vec<PageInfo>, String> {
        let index = &self.0.document.index;
        let mut out = Vec::new();
        for (position, page) in index.pages.iter().enumerate() {
            let fields = layers::record(&self.0, *page)?;
            if fields.internal_only() == Some(true) {
                continue;
            }
            let mut count = 0;
            let mut stack: Vec<RecordId> = index.children(*page).to_vec();
            while let Some(id) = stack.pop() {
                count += 1;
                stack.extend_from_slice(index.children(id));
            }
            let name = fields.name().map(|name| name.trim()).unwrap_or_default();
            out.push(PageInfo {
                index: position,
                name: if name.is_empty() {
                    format!("Page {}", out.len() + 1)
                } else {
                    name.chars().take(200).collect()
                },
                layers: count,
            });
        }
        Ok(out)
    }

    /// Imports the chosen pages as a new document, one Ink page for each.
    pub fn import(&self, pages: &[usize], name: &str) -> Result<(Document, Vec<String>), String> {
        self.convert(pages, name, true)
    }

    /// Imports every page as plain layers on one page, for placing in another document.
    pub fn layers(&self, name: &str) -> Result<(Document, Vec<String>), String> {
        let pages: Vec<usize> = self.pages()?.iter().map(|page| page.index).collect();
        let (mut document, notes) = self.convert(&pages, name, false)?;
        document.pages.truncate(1);
        for id in &document.roots {
            if let Some(node) = document.nodes.get_mut(id) {
                node.page_id.clone_from(&document.pages[0].id);
            }
        }
        Ok((document, notes))
    }

    fn convert(
        &self,
        pages: &[usize],
        name: &str,
        link: bool,
    ) -> Result<(Document, Vec<String>), String> {
        let known = self.pages()?;
        let chosen: Vec<&PageInfo> = known
            .iter()
            .filter(|page| pages.contains(&page.index))
            .collect();
        if chosen.is_empty() || pages.iter().any(|at| !known.iter().any(|p| p.index == *at)) {
            return Err("Choose pages that are in the Figma file".into());
        }
        let archive = &self.0;
        let mut layers = Layers::new(archive);
        match archive.kind {
            Kind::Design => {}
            Kind::Board => layers
                .report
                .note("This is a FigJam board, which Ink supports only in part"),
            Kind::Slides => layers
                .report
                .note("This is a Figma Slides file. Notes and transitions were left out"),
        }
        let mut roots = Vec::new();
        for page in &chosen {
            let expansion = archive
                .document
                .expand_page(page.index)
                .ok_or("The Figma page is missing")?;
            let values = archive
                .document
                .properties(&expansion)
                .map_err(|error| format!("The page {} cannot be read: {error}", page.name))?;
            if expansion.unresolved.missing_components > 0 {
                layers.report.add(
                    "Instances whose component is not in the file kept only what was stored",
                    &page.name,
                );
            }
            let view = layers::Page {
                expansion: &expansion,
                values: &values,
            };
            roots.push(layers.page(&view, OccurrenceId(0))?);
        }

        let mut document = Document {
            name: name.to_owned(),
            ..Document::default()
        };
        document.pages = chosen
            .iter()
            .enumerate()
            .map(|(index, page)| Page {
                id: format!("page-{}", index + 1),
                name: page.name.clone(),
            })
            .collect();
        for (page, ids) in document.pages.iter().zip(&roots) {
            for id in ids {
                if let Some(node) = layers.nodes.get_mut(id) {
                    node.page_id.clone_from(&page.id);
                }
            }
        }
        document.roots = roots.concat();
        note_variables(archive, &mut layers.report);
        if link {
            components::link(&mut layers, &document.roots)?;
            document.design.families = components::families(&layers);
        }
        document.nodes = layers.nodes;
        document.assets = layers.assets;
        let refused = |error| format!("The Figma file cannot be imported: {error}");
        document.validate().map_err(refused)?;
        let expanded = document.expanded().map_err(refused)?;
        crate::fonts::report_missing(&document, &expanded, &mut layers.report);
        Ok((document, layers.report.lines()))
    }
}

fn note_variables(archive: &Archive, report: &mut Report) {
    let index = &archive.document.index;
    let kind = archive
        .document
        .schema
        .enum_value(archive.document.schema.definition("NodeType"), "VARIABLE");
    if index.records.iter().any(|record| Some(record.ty) == kind) {
        report.note("Figma variables became the values they had");
    }
}
