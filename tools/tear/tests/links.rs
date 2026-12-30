#[path = "../../../crates/ink-desktop/src/chat/links.rs"]
mod links;

use ink_agent::web::canvas::destination;
use tear_pbt::prelude::*;

fn word(bytes: &[u8]) -> String {
    let word: String = bytes.iter().map(|b| char::from(b'a' + b % 26)).collect();
    // Words here never start an address of their own.
    format!("x{word}")
}

/// A sentence keeps its punctuation, and its addresses are found whole.
#[tear_pbt::test]
fn addresses_are_found_in_a_sentence(parts: Vec<(Vec<u8>, u8, bool)>) {
    const ENDS: [&str; 7] = ["", ".", ",", "!", "?)", "…", "\u{201d}"];
    let mut text = String::new();
    let mut wanted = Vec::new();
    for (bytes, end, secure) in &parts {
        text.push_str(&word(bytes));
        text.push(' ');
        let scheme = if *secure { "https" } else { "http" };
        let url = format!("{scheme}://{}.example/a_(b)?q={end}", word(bytes));
        let at = text.len();
        text.push_str(&url);
        // An ellipsis can be part of an address, so it needs a space.
        let end = ENDS[usize::from(end % 7)];
        if end == "…" {
            text.push(' ');
        }
        text.push_str(end);
        text.push('\n');
        wanted.push((at, url));
    }
    let found: Vec<_> = links::find(&text)
        .into_iter()
        .map(|range| (range.start, text[range].to_owned()))
        .collect();
    prop_assert_eq!(found, wanted);
}

#[tear_pbt::test]
fn only_the_requested_page_is_shared(bytes: Vec<u8>) {
    let url = format!("https://{}.example/", word(&bytes));
    let shared = |text: &str| links::mentioned(text).any(|address| address == url);
    for text in [
        format!("Redesign the hero on {url}."),
        format!("Use [this page]({url})"),
    ] {
        prop_assert!(shared(&text));
    }
    for text in [
        format!("See {url}other"),
        format!("See {url}?private=1"),
        format!("redirect={url}"),
    ] {
        prop_assert!(!shared(&text));
    }
}

/// Whatever a message says, the ranges can be drawn.
#[tear_pbt::test]
fn any_text_is_safe(before: String, after: String) {
    for text in [
        format!("{before}http{after}"),
        format!("{before}https://{after}"),
    ] {
        let mut last = 0;
        for range in links::find(&text) {
            prop_assert!(range.start >= last && range.start < range.end);
            prop_assert!(text.get(range.clone()).is_some());
            last = range.end;
        }
    }
}

/// Only an address by itself opens on paste.
#[tear_pbt::test]
fn words_around_an_address_keep_it_text(bytes: Vec<u8>) {
    let url = format!("https://{}.example/", word(&bytes));
    let padded = format!(" {url}\n");
    prop_assert_eq!(links::alone(&padded), Some(url.as_str()));
    prop_assert!(links::alone(&format!("{} {url}", word(&bytes))).is_none());
    prop_assert!(links::alone(&word(&bytes)).is_none());
}

/// What someone types opens a web page or a search, and never a file or a script.
#[tear_pbt::test]
fn typing_only_leads_to_the_web(typed: String, bytes: Vec<u8>) {
    let word = word(&bytes);
    for typed in [
        typed.clone(),
        format!("file:///{typed}"),
        format!("javascript:{typed}"),
    ] {
        if let Ok(url) = destination(&typed) {
            prop_assert!(url.starts_with("https://") || url.starts_with("http://"));
        }
    }
    prop_assert_eq!(
        destination(&format!("http://{word}.example")),
        Ok(format!("https://{word}.example"))
    );
    prop_assert_eq!(
        destination(&format!("localhost:3000/{word}")),
        Ok(format!("http://localhost:3000/{word}"))
    );
    prop_assert!(destination("http://192.168.1.1/").is_err());
    let search = destination(&format!("{word} {word}")).unwrap();
    prop_assert!(search.ends_with(&format!("?q={word}+{word}")));
}
