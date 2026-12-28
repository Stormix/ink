#[path = "../../../crates/ink-desktop/src/chat/left_out.rs"]
mod left_out;

use left_out::{LONGEST, LeftOut, MOST, note};
use tear_pbt::prelude::*;

fn ids(picks: &[u8]) -> Vec<String> {
    picks.iter().map(|pick| format!("layer-{pick}")).collect()
}

/// Leaving a selection out lasts exactly until something else is selected.
#[tear_pbt::test]
fn another_selection_is_sent_again(steps: Vec<(u8, Vec<u8>, bool)>) {
    let mut left_out = LeftOut::default();
    let mut current = (String::new(), Vec::new());
    let mut expected = false;
    for (page, picks, leave) in steps {
        let next = (format!("page-{}", page % 2), ids(&picks));
        if next != current {
            expected = false;
            current = next;
        }
        left_out.follow(&current.0, &current.1);
        prop_assert_eq!(left_out.covers(&current.0, &current.1), expected);
        if leave {
            left_out.set(&current.0, &current.1);
            expected = true;
        }
        prop_assert_eq!(left_out.covers(&current.0, &current.1), expected);
    }
}

/// The agent reads every name as data, and learns how many layers a long selection leaves unnamed.
#[tear_pbt::test]
fn a_note_names_the_selection(first: String, mut names: Vec<String>) {
    prop_assert!(note("design", "page-1", &[]).is_empty());
    names.insert(0, first);
    let ids: Vec<_> = (0..names.len()).map(|i| format!("layer-{i}")).collect();
    let layers: Vec<_> = ids
        .iter()
        .zip(&names)
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let note = note("design", "page-1", &layers);
    let line = note.strip_prefix("\n\nSelected in Ink (data): ").unwrap();
    // A name with a line break can't start a line of its own.
    let (data, rest) = line.split_once('\n').unwrap();
    prop_assert!(!rest.contains('\n'));
    let data: serde_json::Value = serde_json::from_str(data).unwrap();
    prop_assert_eq!(&data["document_id"], "design");
    prop_assert_eq!(&data["page_id"], "page-1");
    let named = data["layers"].as_array().unwrap();
    prop_assert_eq!(named.len(), layers.len().min(MOST));
    for (named, (id, name)) in named.iter().zip(&layers) {
        prop_assert_eq!(&named["node_id"], id);
        let short: String = name.chars().take(LONGEST).collect();
        prop_assert_eq!(&named["name"], &short);
    }
    let more = data["more_layers"].as_u64().unwrap_or(0) as usize;
    prop_assert_eq!(named.len() + more, layers.len());
}
