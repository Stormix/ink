#[path = "../../../crates/ink-desktop/src/browser/rules.rs"]
#[allow(dead_code)]
mod rules;

use rules::{Back, TRAIL, Trail};
use tear_pbt::prelude::*;

/// The history a browser keeps for one page, which is gone when the page is unloaded.
struct Own {
    visits: Vec<String>,
    at: usize,
}

/// A page as the editor keeps it, beside what it should remember: every address that led to the
/// one it shows, as if it had never been unloaded.
struct Page {
    own: Option<Own>,
    url: String,
    trail: Trail,
    expected: Vec<String>,
    visited: u32,
}

impl Page {
    fn new() -> Self {
        let mut page = Self {
            own: None,
            url: String::new(),
            trail: Trail::default(),
            expected: vec![],
            visited: 0,
        };
        page.visit();
        page
    }

    /// Selecting an unloaded page loads its address again, with nothing behind it.
    fn wake(&mut self) -> &mut Own {
        let url = self.url.clone();
        self.own.get_or_insert_with(|| Own {
            visits: vec![url],
            at: 0,
        })
    }

    fn arrive(&mut self, to: String) {
        let from = std::mem::replace(&mut self.url, to);
        self.trail.moved(&from, &self.url);
    }

    /// Follows a link to an address the page was never at.
    fn visit(&mut self) {
        self.visited += 1;
        let to = format!("https://site.example/{}", self.visited);
        if !self.url.is_empty() {
            let own = self.wake();
            own.visits.truncate(own.at + 1);
            own.visits.push(to.clone());
            own.at += 1;
        }
        self.expected.push(to.clone());
        self.arrive(to);
    }

    /// Presses Back the way the editor does. False when there is nowhere to go.
    fn back(&mut self) -> bool {
        let own = self.wake();
        let has = own.at > 0;
        match rules::back(&mut self.trail, &self.url, has) {
            Back::Own => {
                let own = self.wake();
                own.at -= 1;
                let to = own.visits[own.at].clone();
                self.arrive(to);
            }
            Back::Return(to) => {
                // The visit takes the place of the one on screen, and the way back is forgotten.
                *self.wake() = Own {
                    visits: vec![to.clone()],
                    at: 0,
                };
                self.arrive(to);
            }
            Back::Nowhere => return false,
        }
        self.expected.pop();
        true
    }
}

/// Back goes through every earlier address in turn, however often the page was unloaded on the
/// way and wherever it turned around.
#[tear_pbt::test]
fn back_reaches_every_earlier_address(turns: Vec<u8>) {
    let mut page = Page::new();
    for turn in turns.into_iter().take(TRAIL - 1) {
        match turn % 4 {
            0 | 1 => page.visit(),
            2 => page.own = None,
            _ => {
                let more = page.expected.len() > 1;
                prop_assert_eq!(page.back(), more, "at {}", page.url);
            }
        }
        prop_assert_eq!(Some(&page.url), page.expected.last());
    }
    page.own = None;
    while page.expected.len() > 1 {
        prop_assert!(page.back(), "stuck at {} with {:?}", page.url, page.trail);
        prop_assert_eq!(Some(&page.url), page.expected.last());
    }
    prop_assert!(!page.back(), "went back from the first address");
}

/// The trail stays short, and never leads to the address the page already shows.
#[tear_pbt::test]
fn the_trail_stays_short(moves: Vec<u8>) {
    let mut trail = Trail::default();
    let mut at = String::from("https://site.example/0");
    for to in moves {
        let to = format!("https://site.example/{}", to % 32);
        trail.moved(&at, &to);
        at = to;
        prop_assert!(trail.addresses().len() <= TRAIL);
        prop_assert!(trail.last() != Some(at.as_str()), "{trail:?} at {at}");
    }
}

/// Only what comes before a question mark or a hash is kept among recent sites.
#[tear_pbt::test]
fn recent_sites_keep_nothing_private(path: u16, secret: u16, hash: bool) {
    let mark = if hash { '#' } else { '?' };
    let url = format!("https://site.example/{path}{mark}token={secret}");
    let kept = rules::public(&url);
    prop_assert_eq!(kept, format!("https://site.example/{path}"));
    prop_assert_eq!(rules::short(kept), format!("site.example/{path}"));
}

/// A page is never narrower or wider than a browser can draw.
#[tear_pbt::test]
fn widths_stay_in_range(width: u32) {
    let typed = format!(" {width} ");
    let fits = (rules::NARROWEST..=rules::WIDEST).contains(&width);
    prop_assert_eq!(rules::width(&typed), fits.then_some(width));
}
