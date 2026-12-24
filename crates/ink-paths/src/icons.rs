//! Icon sets that ship with Ink, for searching and inserting as editable paths.
//!
//! Each line of a set is `name|tags|path data`. The licence texts sit beside the data and are part
//! of the binary, which is how both licences ask to be passed on.

use std::sync::OnceLock;

use ink_model::{Cap, Fill, IconSource, Join, Kind, Node, PathData, Rect, Stroke};

use crate::svg::parse;

pub struct Library {
    pub id: &'static str,
    pub name: &'static str,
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

pub static LIBRARIES: [Library; 2] = [
    Library {
        id: "lucide",
        name: "Lucide",
        license: "ISC",
        notice: include_str!("icons/LUCIDE-LICENSE.txt"),
        url: "https://lucide.dev",
        view: 24.,
        stroke: Some(2.),
        data: include_str!("icons/lucide.txt"),
    },
    Library {
        id: "phosphor-fill",
        name: "Phosphor Fill",
        license: "MIT",
        notice: include_str!("icons/PHOSPHOR-LICENSE.txt"),
        url: "https://phosphoricons.com",
        view: 256.,
        stroke: None,
        data: include_str!("icons/phosphor.txt"),
    },
];

#[derive(Clone, Copy)]
pub struct Icon {
    pub library: &'static Library,
    pub name: &'static str,
    /// Comma-separated search words.
    pub tags: &'static str,
    /// SVG path data in the library's square.
    pub data: &'static str,
}

/// Every icon, by library and then by name.
pub fn all() -> &'static [Icon] {
    static ALL: OnceLock<Vec<Icon>> = OnceLock::new();
    ALL.get_or_init(|| {
        LIBRARIES
            .iter()
            .flat_map(|library| {
                library.data.lines().filter_map(move |line| {
                    let mut parts = line.splitn(3, '|');
                    Some(Icon {
                        library,
                        name: parts.next()?,
                        tags: parts.next()?,
                        data: parts.next()?,
                    })
                })
            })
            .collect()
    })
}

pub fn find(library: &str, name: &str) -> Option<&'static Icon> {
    all()
        .iter()
        .find(|icon| icon.library.id == library && icon.name == name)
}

/// Icons where every word of the query appears in the name or tags, best matches first. An empty
/// query lists everything.
pub fn search(query: &str, library: Option<&str>, limit: usize) -> Vec<&'static Icon> {
    let query = query.trim().to_lowercase().replace(' ', "-");
    let words: Vec<&str> = query.split('-').filter(|word| !word.is_empty()).collect();
    let mut found: Vec<(u8, &Icon)> = all()
        .iter()
        .filter(|icon| library.is_none_or(|id| icon.library.id == id))
        .filter_map(|icon| Some((rank(icon, &query, &words)?, icon)))
        .collect();
    found.sort_by_key(|(rank, icon)| (*rank, icon.name.len(), icon.name));
    if words.is_empty() {
        found.sort_by_key(|(_, icon)| icon.name);
    }
    found
        .into_iter()
        .take(limit)
        .map(|(_, icon)| icon)
        .collect()
}

/// Lower is better. `None` when a word is missing altogether.
fn rank(icon: &Icon, query: &str, words: &[&str]) -> Option<u8> {
    if icon.name == query {
        return Some(0);
    }
    if !query.is_empty() && icon.name.starts_with(query) {
        return Some(1);
    }
    words.iter().try_fold(1, |worst, word| {
        let starts = |text: &str, by: char| text.split(by).any(|part| part.starts_with(word));
        let rank = if starts(icon.name, '-') {
            2
        } else if icon.tags.split(',').any(|tag| tag == *word) {
            3
        } else if starts(icon.tags, ',') {
            4
        } else if icon.name.contains(word) || icon.tags.contains(word) {
            5
        } else {
            return None;
        };
        Some(worst.max(rank))
    })
}

impl Icon {
    pub fn path(&self) -> Result<PathData, String> {
        parse(self.data)
    }

    /// An editable path layer that remembers where the icon came from. The caller places it.
    pub fn node(&self, id: String, size: f32, color: &str) -> Result<Node, String> {
        let view = self.library.view;
        let mut node = Node {
            id,
            name: self.title(),
            kind: Kind::Path,
            width: size,
            height: size,
            path: self.path()?,
            view_box: Some(Rect {
                x: 0.,
                y: 0.,
                width: view,
                height: view,
            }),
            ..Node::default()
        };
        node.shape.icon = Some(IconSource {
            library: self.library.id.into(),
            name: self.name.into(),
            license: self.library.license.into(),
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
        let mut title = self.name.replace('-', " ");
        if let Some(first) = title.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        title
    }
}
