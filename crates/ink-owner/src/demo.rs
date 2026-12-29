use ink_model::{Document, Fill, Kind, Node, Stroke};

/// Each Somna entry opens the entire design at a different screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starter {
    Player,
    Booking,
    Night,
    Cabin,
}

impl Starter {
    pub const ALL: [Self; 4] = [Self::Player, Self::Booking, Self::Night, Self::Cabin];

    pub fn frame(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Booking => "booking",
            Self::Night => "night",
            Self::Cabin => "cabin",
        }
    }

    pub fn target(self, document: &Document) -> Option<&str> {
        let mut first = None;
        for id in &document.roots {
            if let Some(node) = document.nodes.get(id)
                && node.kind == Kind::Frame
                && node.visible
                && document.has_page(&node.page_id)
            {
                if id == self.frame() {
                    return Some(id);
                }
                first.get_or_insert(id.as_str());
            }
        }
        first
    }

    pub fn version(self) -> &'static str {
        match self {
            Self::Player => "Player v1",
            Self::Booking | Self::Night | Self::Cabin => "Somna v1",
        }
    }

    /// A library slot identifies storage. Agents distinguish open copies by document ID.
    pub fn copy(self) -> anyhow::Result<Document> {
        match self {
            Self::Player => Ok(demo()),
            Self::Booking | Self::Night | Self::Cabin => {
                let mut document =
                    crate::storage::parse(include_bytes!("../../../apps/web/public/Somna-v1.ink"))?;
                document.id = uuid::Uuid::new_v4().to_string();
                document.revision = 0;
                Ok(document)
            }
        }
    }
}

const INK: &str = "#191918";
const PAPER: &str = "#F8F6F1";

fn solid(color: &str) -> Option<Fill> {
    Some(Fill::Solid {
        color: color.into(),
    })
}

fn layer(id: &str, name: &str, kind: Kind, [x, y, width, height]: [f32; 4]) -> Node {
    Node {
        id: id.into(),
        name: name.into(),
        kind,
        x,
        y,
        width,
        height,
        ..Node::default()
    }
}

fn label(id: &str, text: &str, box_: [f32; 4], size: f32, weight: u16) -> Node {
    Node {
        text: text.into(),
        font_size: size,
        font_family: "Arial".into(),
        font_weight: weight,
        fill: solid(INK),
        ..layer(id, text, Kind::Text, box_)
    }
}

fn add(doc: &mut Document, parent: &str, node: Node) {
    if parent.is_empty() {
        doc.roots.push(node.id.clone());
    } else {
        doc.nodes
            .get_mut(parent)
            .expect("parent created first")
            .children
            .push(node.id.clone());
    }
    doc.nodes.insert(node.id.clone(), node);
}

/// A local, editable copy of the workspace study. No simulated collaborators.
pub fn demo() -> Document {
    let mut doc = Document {
        name: "Player".into(),
        ..Document::default()
    };
    add(
        &mut doc,
        "",
        Node {
            fill: solid(PAPER),
            radius: 6.,
            clip: true,
            ..layer("player", "Player", Kind::Frame, [0., 0., 366., 624.])
        },
    );
    add(
        &mut doc,
        "player",
        label(
            "heading",
            "N O W   P L A Y I N G",
            [115., 24., 154., 20.],
            13.,
            700,
        ),
    );
    add(
        &mut doc,
        "player",
        Node {
            fill: solid("#FF592E"),
            clip: true,
            ..layer("cover", "Cover", Kind::Frame, [26., 63., 314., 314.])
        },
    );
    for i in 0..42 {
        let id = format!("groove-{i}");
        add(
            &mut doc,
            "cover",
            Node {
                rotation: -113. + 3.1 * i as f32,
                stroke: Some(Stroke {
                    color: INK.into(),
                    width: 2.55,
                }),
                ..layer(
                    &id,
                    &format!("Groove {}", i + 1),
                    Kind::Ellipse,
                    [20., 109., 274., 96.],
                )
            },
        );
    }
    add(
        &mut doc,
        "cover",
        label("mark", "FORMA®", [14., 11., 96., 22.], 16., 700),
    );
    add(
        &mut doc,
        "cover",
        label("edition", "STEREO  /  07", [229., 285., 82., 16.], 10., 500),
    );
    add(
        &mut doc,
        "player",
        label("title", "Parallel Lines", [26., 398., 285., 40.], 31., 700),
    );
    add(
        &mut doc,
        "player",
        Node {
            fill: solid("#565751"),
            ..label("artist", "Mira Vale", [26., 438., 200., 25.], 18., 400)
        },
    );
    add(
        &mut doc,
        "player",
        layer("progress", "Progress", Kind::Group, [26., 485., 314., 33.]),
    );
    for (id, width, color) in [("duration", 314., "#D6D4D0"), ("elapsed", 119., INK)] {
        add(
            &mut doc,
            "progress",
            Node {
                fill: solid(color),
                radius: 2.,
                ..layer(id, id, Kind::Rectangle, [0., 0., width, 4.])
            },
        );
    }
    add(
        &mut doc,
        "progress",
        label("position", "1:28", [0., 10., 46., 20.], 13., 400),
    );
    add(
        &mut doc,
        "progress",
        label("length", "3:52", [287., 10., 34., 20.], 13., 400),
    );
    add(
        &mut doc,
        "player",
        layer("controls", "Controls", Kind::Group, [26., 534., 314., 60.]),
    );
    add(
        &mut doc,
        "controls",
        Node {
            fill: solid(INK),
            ..layer("play", "Playback", Kind::Ellipse, [128., 1., 58., 58.])
        },
    );
    for (id, parent, x, y, path, filled) in [
        ("collapse", "player", 26., 20., "M3 8L12 17L21 8", false),
        (
            "options",
            "player",
            316.,
            21.,
            "M3 12H5M11 12H13M19 12H21",
            false,
        ),
        (
            "favorite",
            "player",
            315.,
            407.,
            "M12 21L3 12C-3 5 6-2 12 6C18-2 27 5 21 12Z",
            false,
        ),
        (
            "shuffle",
            "controls",
            0.,
            18.,
            "M2 5H5C11 5 13 19 19 19H22M18 15L22 19L18 23M2 19H5Q7 19 9 16M15 8Q17 5 19 5H22M18 1L22 5L18 9",
            false,
        ),
        (
            "back",
            "controls",
            66.,
            18.,
            "M4 3H7V21H4ZM20 3V21L7 12Z",
            true,
        ),
        (
            "pause",
            "controls",
            145.,
            18.,
            "M5 2H10V22H5ZM14 2H19V22H14Z",
            true,
        ),
        (
            "next",
            "controls",
            224.,
            18.,
            "M17 3H20V21H17ZM4 3L17 12L4 21Z",
            true,
        ),
        (
            "repeat",
            "controls",
            290.,
            18.,
            "M2 11Q2 5 8 5H21M17 1L21 5L17 9M22 13Q22 19 16 19H3M7 15L3 19L7 23",
            false,
        ),
    ] {
        let color = if id == "pause" { PAPER } else { INK };
        add(
            &mut doc,
            parent,
            Node {
                path: ink_paths::parse(path).expect("valid icon outline"),
                fill: if filled { solid(color) } else { None },
                stroke: (!filled).then(|| Stroke {
                    color: color.into(),
                    width: 2.,
                }),
                ..layer(id, id, Kind::Path, [x, y, 24., 24.])
            },
        );
    }
    doc
}
