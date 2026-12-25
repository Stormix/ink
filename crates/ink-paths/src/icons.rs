//! Built-in and imported icon sets, for searching and inserting as editable paths.
//!
//! SVG sets store `name|tags|path data`. Material Symbols ships a codepoint index and font.

mod material;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, OnceLock};

use ink_model::{Cap, Fill, IconSource, Join, Kind, Node, PathData, Rect, Stroke};

use crate::svg::parse;

pub struct Library {
    pub id: String,
    pub name: String,
    /// SPDX identifier.
    pub license: &'static str,
    /// Copyright notice and full licence text.
    pub notice: &'static str,
    pub url: &'static str,
    /// Side of the square the drawings are made in.
    pub view: f32,
    /// Line width in that square, for sets drawn with strokes. The others are filled.
    pub stroke: Option<f32>,
    data: &'static str,
}

fn phosphor(id: &'static str, name: &'static str, data: &'static str) -> Library {
    Library {
        id: id.into(),
        name: name.into(),
        license: "MIT",
        notice: include_str!(concat!(env!("OUT_DIR"), "/Phosphor")),
        url: "https://phosphoricons.com",
        view: 256.,
        stroke: None,
        data,
    }
}

pub const MATERIAL: &str = "material-symbols-rounded";

pub static LIBRARIES: LazyLock<[Arc<Library>; 5]> = LazyLock::new(|| {
    [
        Library {
            id: "lucide".into(),
            name: "Lucide".into(),
            license: "ISC",
            notice: include_str!(concat!(env!("OUT_DIR"), "/Lucide")),
            url: "https://lucide.dev",
            view: 24.,
            stroke: Some(2.),
            data: include_str!("icons/lucide.txt"),
        },
        phosphor(
            "phosphor-fill",
            "Phosphor Fill",
            include_str!("icons/phosphor.txt"),
        ),
        phosphor(
            "phosphor",
            "Phosphor Regular",
            include_str!("icons/phosphor-regular.txt"),
        ),
        phosphor(
            "phosphor-bold",
            "Phosphor Bold",
            include_str!("icons/phosphor-bold.txt"),
        ),
        Library {
            id: MATERIAL.into(),
            name: "Material Symbols Rounded".into(),
            license: "Apache-2.0",
            notice: include_str!(concat!(env!("OUT_DIR"), "/Material Symbols Rounded")),
            url: "https://fonts.google.com/icons",
            view: material::VIEW,
            stroke: None,
            data: include_str!("icons/material-rounded.txt"),
        },
    ]
    .map(Arc::new)
});

enum Drawing {
    Svg(Cow<'static, str>),
    Symbol(char),
}

pub struct Icon {
    pub library: Arc<Library>,
    pub name: String,
    /// Comma-separated search words.
    pub tags: &'static str,
    drawing: Drawing,
}

/// Every icon, by library and then by name.
fn all() -> &'static [Arc<Icon>] {
    static ALL: OnceLock<Vec<Arc<Icon>>> = OnceLock::new();
    ALL.get_or_init(|| {
        LIBRARIES
            .iter()
            .flat_map(|library| {
                library.data.lines().filter_map(move |line| {
                    if library.id == MATERIAL {
                        let (name, code) = line.split_once(' ')?;
                        let symbol = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
                        return Some(Icon {
                            library: library.clone(),
                            name: name.into(),
                            tags: "",
                            drawing: Drawing::Symbol(symbol),
                        });
                    }
                    let mut parts = line.splitn(3, '|');
                    Some(Icon {
                        library: library.clone(),
                        name: parts.next()?.into(),
                        tags: parts.next()?,
                        drawing: Drawing::Svg(Cow::Borrowed(parts.next()?)),
                    })
                })
            })
            .map(Arc::new)
            .collect()
    })
}

pub fn find(library: &str, name: &str) -> Option<&'static Icon> {
    static INDEX: LazyLock<HashMap<(&str, &str), &Icon>> = LazyLock::new(|| {
        all()
            .iter()
            .map(|icon| {
                (
                    (icon.library.id.as_str(), icon.name.as_str()),
                    icon.as_ref(),
                )
            })
            .collect()
    });
    INDEX.get(&(library, name)).copied()
}

pub type Families = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Default)]
pub struct Catalog {
    local: Vec<Arc<Library>>,
    icons: Vec<Arc<Icon>>,
}

impl Catalog {
    pub fn new(families: Families) -> Self {
        let mut catalog = Self::default();
        for (name, paths) in families {
            let library = Arc::new(Library {
                id: format!("local:{name}"),
                name,
                license: "NOASSERTION",
                notice: "",
                url: "",
                view: 24.,
                stroke: None,
                data: "",
            });
            catalog.icons.extend(paths.into_iter().map(|(name, data)| {
                Arc::new(Icon {
                    library: library.clone(),
                    name,
                    tags: "",
                    drawing: Drawing::Svg(Cow::Owned(data)),
                })
            }));
            catalog.local.push(library);
        }
        catalog
    }

    pub fn libraries(&self) -> impl Iterator<Item = &Library> {
        LIBRARIES.iter().chain(&self.local).map(Arc::as_ref)
    }

    pub fn find(&self, library: &str, name: &str) -> Option<&Icon> {
        if library.starts_with("local:") {
            self.icons
                .iter()
                .find(|i| i.library.id == library && i.name == name)
                .map(Arc::as_ref)
        } else {
            find(library, name)
        }
    }

    /// Icons where every word of the query appears in the name or tags, best matches first. An empty
    /// query lists everything.
    pub fn search(&self, query: &str, library: Option<&str>, limit: usize) -> Vec<Arc<Icon>> {
        let query = query.trim().to_lowercase().replace([' ', '_'], "-");
        let material = query.replace('-', "_");
        let words: Vec<&str> = query.split('-').filter(|word| !word.is_empty()).collect();
        let mut found: Vec<(u8, &Arc<Icon>)> = all()
            .iter()
            .chain(&self.icons)
            .filter(|icon| library.is_none_or(|id| icon.library.id == id))
            .filter_map(|icon| {
                if words.is_empty() {
                    return Some((0, icon));
                }
                let query = if icon.library.id == MATERIAL {
                    &material
                } else {
                    &query
                };
                Some((rank(icon, query, &words)?, icon))
            })
            .collect();
        if words.is_empty() {
            found.sort_by_key(|(_, icon)| icon.name.as_str());
        } else {
            found.sort_by_key(|(rank, icon)| (*rank, icon.name.len(), icon.name.as_str()));
        }
        found
            .into_iter()
            .take(limit)
            .map(|(_, icon)| icon.clone())
            .collect()
    }
}

/// Lower is better. `None` when a word is missing altogether.
fn rank(icon: &Icon, query: &str, words: &[&str]) -> Option<u8> {
    let normalized;
    let name = if icon.library.id.starts_with("local:") {
        normalized = icon.name.to_lowercase().replace([' ', '_'], "-");
        normalized.as_str()
    } else {
        &icon.name
    };
    if name == query {
        return Some(0);
    }
    if !query.is_empty() && name.starts_with(query) {
        return Some(1);
    }
    words.iter().try_fold(1, |worst, word| {
        let rank = if name.split(['-', '_']).any(|part| part.starts_with(word)) {
            2
        } else if icon.tags.split(',').any(|tag| tag == *word) {
            3
        } else if icon.tags.split(',').any(|tag| tag.starts_with(word)) {
            4
        } else if name.contains(word) || icon.tags.contains(word) {
            5
        } else {
            return None;
        };
        Some(worst.max(rank))
    })
}

impl Icon {
    pub fn svg(&self) -> Result<Cow<'_, str>, String> {
        match &self.drawing {
            Drawing::Svg(data) => Ok(Cow::Borrowed(data)),
            Drawing::Symbol(_) => Ok(Cow::Owned(crate::to_svg(&self.path(None)?))),
        }
    }

    pub fn path(&self, weight: Option<u16>) -> Result<PathData, String> {
        match &self.drawing {
            Drawing::Svg(data) => parse(data),
            Drawing::Symbol(code) => material::path(*code, weight.unwrap_or(400)),
        }
    }

    /// An editable path layer that remembers where the icon came from. The caller places it.
    pub fn node(&self, id: String, size: f32, color: &str) -> Result<Node, String> {
        self.weighted_node(id, size, color, None)
    }

    pub fn weighted_node(
        &self,
        id: String,
        size: f32,
        color: &str,
        weight: Option<u16>,
    ) -> Result<Node, String> {
        let view = self.library.view;
        let mut node = Node {
            id,
            name: self.title(),
            kind: Kind::Path,
            width: size,
            height: size,
            path: self.path(weight)?,
            view_box: Some(Rect {
                x: 0.,
                y: 0.,
                width: view,
                height: view,
            }),
            ..Node::default()
        };
        node.shape.icon = Some(IconSource {
            library: self.library.id.clone(),
            name: self.name.clone(),
            license: self.library.license.into(),
            weight,
        });
        match self.library.stroke {
            Some(width) => {
                node.stroke = Some(Stroke {
                    color: color.into(),
                    width: width * size / view,
                });
                node.appearance.stroke.cap = Cap::Round;
                node.appearance.stroke.join = Join::Round;
            }
            None => {
                node.fill = Some(Fill::Solid {
                    color: color.into(),
                });
            }
        }
        Ok(node)
    }

    /// The name as people write it, such as “Arrow down”.
    pub fn title(&self) -> String {
        let mut title = self.name.replace(['-', '_'], " ");
        if let Some(first) = title.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        title
    }
}
