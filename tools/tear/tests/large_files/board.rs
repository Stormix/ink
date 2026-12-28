use ink_model::{
    Batch, Command, DEFAULT_PAGE, Direction, Document, Kind, Layout, Node, Page, Sizing,
};

pub const SECOND: &str = "page-2";
pub const FRAMES: [(&str, &str); 3] = [("a", DEFAULT_PAGE), ("b", DEFAULT_PAGE), ("c", SECOND)];

fn add(document: &mut Document, parent: Option<&str>, node: Node) {
    match parent {
        Some(parent) => &mut document.nodes.get_mut(parent).unwrap().children,
        None => &mut document.roots,
    }
    .push(node.id.clone());
    document.nodes.insert(node.id.clone(), node);
}

fn text(id: &str) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind: Kind::Text,
        text: "Some words that can wrap".into(),
        font_size: 16.,
        width: 120.,
        height_mode: Sizing::Fit,
        ..Node::default()
    }
}

fn column(id: &str, page: &str, x: f32) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        page_id: page.into(),
        kind: Kind::Frame,
        x,
        width: 200.,
        height_mode: Sizing::Fit,
        layout: Layout {
            direction: Direction::Column,
            gap: 8.,
            ..Layout::default()
        },
        ..Node::default()
    }
}

/// Three frames on two pages, each with a text, a box and an instance of a component that is on
/// the second page.
pub fn board() -> Document {
    let mut document = Document {
        id: "board".into(),
        ..Document::default()
    };
    document.pages.push(Page {
        id: SECOND.into(),
        name: "Page 2".into(),
    });
    let card = Node {
        component: true,
        ..column("card", SECOND, 900.)
    };
    add(&mut document, None, card);
    add(&mut document, Some("card"), text("card-label"));
    for (index, (id, page)) in FRAMES.into_iter().enumerate() {
        add(&mut document, None, column(id, page, index as f32 * 300.));
        add(&mut document, Some(id), text(&format!("{id}-text")));
        let plain = Node {
            id: format!("{id}-box"),
            name: format!("{id}-box"),
            width: 40.,
            height: 30.,
            ..Node::default()
        };
        add(&mut document, Some(id), plain);
        let instance = Node {
            id: format!("{id}-card"),
            name: format!("{id}-card"),
            kind: Kind::Instance,
            master: Some("card".into()),
            width: 200.,
            height_mode: Sizing::Fit,
            ..Node::default()
        };
        add(&mut document, Some(id), instance);
    }
    document
}

pub fn batch(request: String, base_revision: u64, commands: Vec<Command>) -> Batch {
    Batch {
        author: "editor".into(),
        request_id: request,
        base_revision,
        label: "Edit".into(),
        commands,
    }
}
