#[derive(Clone)]
pub struct Destination {
    pub home: bool,
    pub tab: u64,
    pub document: String,
    pub page: String,
    pub revision: u64,
}

impl Destination {
    pub fn same_place(&self, now: &Self) -> bool {
        self.home == now.home
            && self.tab == now.tab
            && self.document == now.document
            && self.page == now.page
    }

    pub fn current(&self, now: &Self) -> bool {
        self.same_place(now) && (self.home || self.revision == now.revision)
    }

    pub fn address(&self) -> (&str, u64) {
        if self.home {
            (ink_model::DEFAULT_PAGE, 0)
        } else {
            (&self.page, self.revision)
        }
    }
}

/// Code editors often put highlighted source on the clipboard as a second HTML format.
pub fn fragment<'a>(text: &'a str, html: Option<&'a str>) -> &'a str {
    if text.trim_start().starts_with('<') {
        return text;
    }
    html.filter(|html| !html.trim().is_empty()).unwrap_or(text)
}
