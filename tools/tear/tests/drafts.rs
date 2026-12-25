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
fn browser_capture_and_request_commit_together(stale: bool, width: u16) {
    use ink_model::{Batch, Command, Comment, DEFAULT_PAGE, Node, Patch};
    let owner = Owner::new(Document {
        id: "board".into(),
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
    let pin = Comment {
        id: "pin".into(),
        page_id: DEFAULT_PAGE.into(),
        node_id: Some("capture".into()),
        author: "Designer".into(),
        session: "user".into(),
        text: "Review this".into(),
        request_to: Some(String::new()),
        ..Default::default()
    };
    if stale {
        owner
            .apply(batch("concurrent", vec![create("other")]))
            .unwrap();
    }
    let edit = batch(
        "share",
        vec![
            create("capture"),
            Command::SetDocument {
                patch: Patch::from_iter([("comments".into(), json!([pin]))]),
            },
        ],
    );
    let result = owner.apply_current(DEFAULT_PAGE, edit, None);
    prop_assert_eq!(result.is_err(), stale);
    let doc = owner.snapshot().document;
    prop_assert_eq!(doc.nodes.contains_key("capture"), !stale);
    prop_assert_eq!(doc.comments.len(), usize::from(!stale));
    if !stale {
        owner.undo("user", "undo", None, true).unwrap();
    }
    let doc = owner.snapshot().document;
    prop_assert!(doc.comments.is_empty());
    prop_assert!(!doc.nodes.contains_key("capture"));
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
