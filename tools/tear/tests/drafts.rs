use ink_model::{Document, Page};
use ink_owner::{Library, Owner, Reopen};
use serde_json::{Map, json};
use tear_pbt::prelude::*;

/// Opens a design as a draft, closes it without edits and opens what is left.
fn reopened(document: Document) -> Option<Document> {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let owner = library.create(document).unwrap();
    let left = owner.close_for_restart().unwrap();
    drop(owner);
    match left {
        Reopen::Blank => None,
        Reopen::Stored(place) => Some((*library.open(&place).unwrap().snapshot().document).clone()),
        Reopen::Recovery(id) => panic!("a draft became recovery copy {id}"),
    }
}

/// A Pen file can hold only variables. Importing it must not lose them.
#[tear_pbt::test]
fn an_import_without_layers_is_kept(colors: Vec<[u8; 3]>) {
    let variables: Map<_, _> = colors
        .iter()
        .enumerate()
        .map(|(i, [r, g, b])| {
            let value = format!("#{r:02x}{g:02x}{b:02x}");
            (
                format!("color-{i}"),
                json!({"type": "color", "value": value}),
            )
        })
        .collect();
    let file = json!({"version": "2.9", "children": [], "variables": variables}).to_string();
    let (document, _) = ink_pen::read_pen(file.as_bytes(), "Tokens", None).unwrap();
    prop_assert_eq!(document.design.variables.len(), colors.len());
    let want = (!colors.is_empty()).then(|| document.clone());
    prop_assert_eq!(
        Owner::new(document.clone()).unwrap().dirty(),
        want.is_some()
    );
    prop_assert_eq!(reopened(document), want);
}

/// Only a new design is blank, whatever it is called.
#[tear_pbt::test]
fn pages_without_layers_are_kept(extra: u8, renamed: bool, name: u8) {
    let extra = extra % 3;
    let mut document = Document {
        name: format!("Design {name}"),
        ..Document::default()
    };
    if renamed {
        document.pages[0].name = "Cover".into();
    }
    document.pages.extend((0..extra).map(|i| Page {
        id: format!("extra-{i}"),
        name: format!("Extra {i}"),
    }));
    let want = (renamed || extra > 0).then(|| document.clone());
    prop_assert_eq!(reopened(document), want);
}

#[tear_pbt::test]
fn canvas_comments_keep_their_anchor_and_history(
    on_layer: bool,
    position: [i16; 2],
    save_after: u8,
    assigned: bool,
) {
    use ink_model::{Batch, Command, Comment, Node, Point};
    use ink_owner::Place;

    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(&folder.path().join("library")).unwrap();
    let file = folder.path().join("review.ink");
    let layer = Node {
        id: "cover".into(),
        x: 120.,
        y: 80.,
        ..Default::default()
    };
    let request = Comment {
        id: "request".into(),
        node_id: Some(layer.id.clone()),
        author: "Designer".into(),
        session: "human".into(),
        text: "Check the contrast".into(),
        request_to: Some(if assigned { "agent" } else { "" }.into()),
        ..Default::default()
    };
    let mut owner = library
        .create(Document {
            roots: vec![layer.id.clone()],
            nodes: [(layer.id.clone(), layer)].into(),
            comments: vec![request.clone()],
            ..Default::default()
        })
        .unwrap();
    let added = Comment {
        id: "local".into(),
        node_id: on_layer.then(|| "cover".into()),
        position: Point {
            x: f32::from(position[0]) / 4.,
            y: f32::from(position[1]) / 4.,
        },
        author: "Designer".into(),
        session: "human".into(),
        text: "Review the heading".into(),
        created_at: 1,
        updated_at: 1,
        ..Default::default()
    };
    let edited = Comment {
        text: "Review the heading\nand subtitle".into(),
        updated_at: 2,
        ..added.clone()
    };
    let resolved = Comment {
        resolved: true,
        updated_at: 3,
        ..edited.clone()
    };
    let states = [
        vec![request.clone()],
        vec![request.clone(), added],
        vec![request.clone(), edited],
        vec![request, resolved],
    ];
    for (i, label) in ["Add comment", "Edit comment", "Resolve comment"]
        .into_iter()
        .enumerate()
    {
        let expected = &states[i + 1];
        owner
            .apply(Batch {
                author: "human".into(),
                request_id: label.into(),
                base_revision: owner.revision(),
                label: label.into(),
                commands: vec![Command::SetDocument {
                    patch: [("comments".into(), json!(expected))].into_iter().collect(),
                }],
            })
            .unwrap();
        if i == usize::from(save_after % 3) {
            owner.save_as(&file).unwrap();
            drop(owner);
            owner = library.open(&Place::File(file.clone())).unwrap();
        }
        let doc = owner.snapshot().document;
        prop_assert_eq!(&doc.comments, expected);
        prop_assert!(doc.comments[0].offered_to("agent"));
        prop_assert!(!doc.comments[1].pending_request());
        prop_assert!(!doc.comments[1].offered_to("agent"));
    }
    for (i, expected) in states.iter().enumerate().rev().skip(1) {
        owner
            .undo("human", &format!("undo-{i}"), None, true)
            .unwrap();
        prop_assert_eq!(&owner.snapshot().document.comments, expected);
    }
    for (i, expected) in states.iter().enumerate().skip(1) {
        owner
            .redo("human", &format!("redo-{i}"), None, true)
            .unwrap();
        prop_assert_eq!(&owner.snapshot().document.comments, expected);
    }
}

#[tear_pbt::test]
fn browser_capture_for_chat_preserves_requests(stale: bool, width: u16) {
    use ink_model::{Batch, Command, Comment, DEFAULT_PAGE, Node};
    let existing = Node {
        id: "cover".into(),
        ..Default::default()
    };
    let pin = Comment {
        id: "pin".into(),
        page_id: DEFAULT_PAGE.into(),
        node_id: Some(existing.id.clone()),
        author: "Designer".into(),
        session: "user".into(),
        text: "Review this".into(),
        request_to: Some(String::new()),
        ..Default::default()
    };
    let owner = Owner::new(Document {
        id: "board".into(),
        roots: vec![existing.id.clone()],
        nodes: [(existing.id.clone(), existing)].into(),
        comments: vec![pin.clone()],
        ..Default::default()
    })
    .unwrap();
    let batch = |id: &str, commands| Batch {
        author: "user".into(),
        request_id: id.into(),
        base_revision: 0,
        label: id.into(),
        commands,
    };
    let create = |id: &str| Command::Create {
        node: Node {
            id: id.into(),
            width: f32::from(width % 4096 + 1),
            ..Default::default()
        },
        parent: None,
        index: None,
    };
    if stale {
        owner
            .apply(batch("concurrent", vec![create("other")]))
            .unwrap();
    }
    let edit = batch("share", vec![create("capture")]);
    let result = owner.apply_current(DEFAULT_PAGE, edit, None);
    prop_assert_eq!(result.is_err(), stale);
    let doc = owner.snapshot().document;
    prop_assert_eq!(doc.page_of("capture"), (!stale).then_some(DEFAULT_PAGE));
    prop_assert_eq!(doc.comments.as_slice(), std::slice::from_ref(&pin));
    if !stale {
        owner.undo("user", "undo", None, true).unwrap();
    }
    let doc = owner.snapshot().document;
    prop_assert_eq!(doc.comments.as_slice(), std::slice::from_ref(&pin));
    prop_assert_eq!(doc.page_of("capture"), None);
    prop_assert_eq!(doc.nodes.contains_key("other"), stale);
}

#[tear_pbt::test]
fn preview_addresses_require_one_origin(port: u16) {
    use ink_agent::web::canvas::Site;
    let port = port.max(1);
    let local = Site::parse(&format!("localhost:{port}/checkout?x=1")).unwrap();
    prop_assert_eq!(local.origin(), format!("http://localhost:{port}"));
    prop_assert!(Site::parse("https://example.com").is_ok());
    for bad in [
        "file:///tmp/site",
        "http://example.com",
        "https://user@example.com",
        "https://*.example.com",
        "https://192.168.1.1",
        "javascript:alert(1)",
        "*",
    ] {
        prop_assert!(Site::parse(bad).is_err());
    }
}
