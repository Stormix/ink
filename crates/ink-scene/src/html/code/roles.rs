//! The element a layer becomes. A link, a named text style and a landmark name say what a layer
//! is. Anything else is a guess, and the export says so.

use crate::{Item, Scene};
use ink_model::{CLICK, Document, HOVER, Kind, PRESS, StyleKind};

pub struct Role {
    pub tag: &'static str,
    pub attributes: Vec<(&'static str, String)>,
    /// Why, when the layer does not say what it is.
    pub guess: Option<String>,
}

impl Role {
    fn plain(tag: &'static str) -> Self {
        Self {
            tag,
            attributes: Vec::new(),
            guess: None,
        }
    }

    fn guessed(tag: &'static str, why: &str) -> Self {
        Self {
            guess: Some(format!("<{tag}> guessed from {why}")),
            ..Self::plain(tag)
        }
    }
}

fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];

/// The level a text style names, and whether it says so in as many words.
fn named_level(style: &str) -> Option<(usize, bool)> {
    let words = words(style);
    let digit = |word: &str| match word {
        "1" | "2" | "3" | "4" | "5" | "6" => word.parse::<usize>().ok(),
        _ => None,
    };
    for (at, word) in words.iter().enumerate() {
        if let Some(level) = word.strip_prefix('h').and_then(digit) {
            return Some((level, true));
        }
        if matches!(word.as_str(), "heading" | "headline" | "title" | "header")
            && let Some(level) = words.get(at + 1).and_then(|next| digit(next))
        {
            return Some((level, true));
        }
    }
    let has = |names: &[&str]| words.iter().any(|word| names.contains(&word.as_str()));
    if has(&["display", "hero"]) {
        Some((1, false))
    } else if has(&["subtitle", "subheading", "subhead"]) {
        Some((3, false))
    } else if has(&["title", "heading", "headline"]) {
        Some((2, false))
    } else {
        None
    }
}

fn stands_out(item: &Item) -> bool {
    let node = &item.node;
    let short = node.text.len() <= 120 && !node.text.trim().contains('\n');
    short && (node.font_size >= 28. || node.font_size >= 20. && node.font_weight >= 600)
}

/// Sizes of the texts that read as headings, largest first.
pub fn heads(scene: &Scene, roots: &[usize]) -> Vec<f32> {
    let mut sizes = Vec::new();
    let mut waiting = roots.to_vec();
    while let Some(index) = waiting.pop() {
        let item = &scene.items[index];
        if !item.node.visible {
            continue;
        }
        if item.node.kind == Kind::Text && stands_out(item) {
            sizes.push(item.node.font_size);
        }
        waiting.extend(&item.children);
    }
    sizes.sort_by(|a, b| b.total_cmp(a));
    sizes.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    sizes
}

/// `control` is true inside a button or a link, which hold no headings or paragraphs.
pub fn text(item: &Item, heads: &[f32], control: bool) -> Role {
    let node = &item.node;
    if control {
        return Role::plain("span");
    }
    if let Some(link) = &node.typography.link {
        return Role {
            attributes: vec![("href", link.clone())],
            ..Role::plain("a")
        };
    }
    if let Some(style) = node.design.styles.get(&StyleKind::Text) {
        match named_level(style) {
            Some((level, true)) => return Role::plain(HEADINGS[level - 1]),
            Some((level, false)) => {
                return Role::guessed(HEADINGS[level - 1], &format!("the text style {style}"));
            }
            None => return Role::plain("p"),
        }
    }
    let place = heads
        .iter()
        .position(|size| (size - node.font_size).abs() < 0.01)
        .filter(|_| stands_out(item));
    match place {
        Some(place) => Role::guessed(HEADINGS[place.min(5)], "its size and weight"),
        None => Role::plain("p"),
    }
}

/// `component` is the name of the component a layer is an instance of.
pub fn container(document: &Document, item: &Item, component: Option<&str>, control: bool) -> Role {
    let node = &item.node;
    if control || !matches!(node.kind, Kind::Frame | Kind::Group | Kind::Instance) {
        return Role::plain(if control { "span" } else { "div" });
    }
    let mut names = words(&node.name);
    names.extend(component.map(words).unwrap_or_default());
    let has = |wanted: &[&str]| names.iter().any(|word| wanted.contains(&word.as_str()));
    let button = |why: &str| Role {
        attributes: vec![("type", "button".into())],
        ..Role::guessed("button", why)
    };
    if has(&["button", "btn", "cta"]) {
        return button("its name");
    }
    if has(&["link"]) {
        return Role {
            attributes: vec![("href", "#".into())],
            ..Role::guessed("a", "its name")
        };
    }
    let reacts = [CLICK, HOVER, PRESS]
        .iter()
        .any(|trigger| node.design.interactions.contains_key(*trigger));
    // A whole screen that reacts is still a screen.
    if reacts && item.parent.is_some() && document.nodes.get(&node.id).is_none_or(|raw| !raw.component)
    {
        return button("what it does in the prototype");
    }
    for (tag, wanted) in [
        ("nav", &["nav", "navbar", "navigation"][..]),
        ("header", &["header", "topbar"]),
        ("footer", &["footer"]),
        ("main", &["main"]),
        ("section", &["section"]),
    ] {
        if has(wanted) {
            return Role::guessed(tag, "its name");
        }
    }
    Role::plain("div")
}
