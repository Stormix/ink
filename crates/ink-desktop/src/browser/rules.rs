//! What Ink's browser decides without a window: how an address reads, where Back goes once a page
//! lost its own history, and how wide a page may be. The panel and the canvas share these.

/// How many earlier addresses a page remembers.
pub const TRAIL: usize = 20;
/// How wide a page can be, in its own pixels.
pub const WIDEST: u32 = 4096;
pub const NARROWEST: u32 = 200;

/// A web address without what everyone knows.
pub fn short(url: &str) -> &str {
    let url = url.strip_prefix("https://").unwrap_or(url);
    let url = url.strip_prefix("http://").unwrap_or(url);
    url.strip_suffix('/').unwrap_or(url)
}

/// The part of an address that is kept among the recent sites. What follows a question mark can
/// be private.
pub fn public(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// A picture's name for the site it shows.
pub fn file_name(url: &str) -> String {
    let host = short(url).split(['/', ':', '?', '#']).next().unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    match host {
        "" => "page.png".into(),
        host => format!("{host}.png"),
    }
}

/// The nearest size a page can have to one of a frame's sides.
pub fn fit(side: f32) -> f32 {
    side.round().clamp(NARROWEST as f32, WIDEST as f32)
}

/// A width someone typed, if a page can have it.
pub fn width(typed: &str) -> Option<u32> {
    let width = typed.trim().parse().ok()?;
    (NARROWEST..=WIDEST).contains(&width).then_some(width)
}

/// The addresses a page had before the one it shows, oldest first. The browser forgets its own
/// history when a page is unloaded, and this is what Back goes by after that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trail(Vec<String>);

impl Trail {
    pub fn from(addresses: Vec<String>) -> Self {
        Self(addresses)
    }

    pub fn addresses(&self) -> &[String] {
        &self.0
    }

    /// Where Back goes.
    pub fn last(&self) -> Option<&str> {
        self.0.last().map(String::as_str)
    }

    /// The page shows another document now. Arriving where Back goes is going back.
    pub fn moved(&mut self, from: &str, to: &str) {
        if self.last() == Some(to) {
            self.0.pop();
        } else if !from.is_empty() && from != to {
            self.0.push(from.to_owned());
            let extra = self.0.len().saturating_sub(TRAIL);
            self.0.drain(..extra);
        }
    }
}

/// How Back gets to the address before this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Back {
    /// The browser still knows the way.
    Own,
    /// As a visit that takes the place of this one, so the browser's history and the trail agree.
    Return(String),
    Nowhere,
}

/// Where Back goes from the address `at`. `own` says whether the page's browser has somewhere to
/// go back to.
pub fn back(trail: &mut Trail, at: &str, own: bool) -> Back {
    if own {
        return Back::Own;
    }
    // A return that didn't open left the page at the address it was going to.
    while trail.last() == Some(at) {
        trail.0.pop();
    }
    match trail.last() {
        Some(address) => Back::Return(address.to_owned()),
        None => Back::Nowhere,
    }
}
