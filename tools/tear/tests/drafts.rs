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
