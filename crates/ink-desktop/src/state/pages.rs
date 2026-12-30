//! Page list state shared by navigation and the editor.

use std::{
    cell::{Ref, RefCell},
    collections::HashMap,
    sync::{Arc, Weak},
};

use ink_model::{Document, Rect};
use rune::TextEdit;

use super::Ink;

/// A page dragged in the list.
pub struct Dragged(pub String);

pub struct Naming {
    pub page: String,
    /// The name and revision when typing began, so a rename by someone else conflicts.
    pub name: String,
    pub base: u64,
    pub edit: TextEdit,
}

#[derive(Default)]
pub struct Pages {
    maps: RefCell<Maps>,
    pub naming: Option<Naming>,
    pub followed: Option<(u64, String)>,
    /// Where a dragged page would land: beside this page, and whether after it.
    pub drop: Option<(String, bool)>,
}

#[derive(Default)]
struct Maps {
    document: Weak<Document>,
    pages: HashMap<String, PageMap>,
}

#[derive(Default)]
pub struct PageMap {
    pub count: usize,
    pub area: Option<Rect>,
    pub marks: Vec<Rect>,
}

impl Ink {
    /// Resolved root bounds include fitted frames and rotations, even on other pages.
    pub fn page_map(&self, page: &str) -> Ref<'_, PageMap> {
        let maps = &self.pages.maps;
        if !std::ptr::eq(maps.borrow().document.as_ptr(), Arc::as_ptr(&self.full)) {
            let mut next = Maps {
                document: Arc::downgrade(&self.full),
                ..Maps::default()
            };
            for page in &self.full.pages {
                next.pages.insert(page.id.clone(), PageMap::default());
            }
            for id in &self.full.roots {
                if let Some(item) = self.full_scene.get(id) {
                    let Some(map) = next.pages.get_mut(&item.node.page_id) else {
                        continue;
                    };
                    map.count += 1;
                    map.area = crate::geometry::union(map.area.into_iter().chain([item.bounds]));
                    // Keep the 18 × 12 drawing bounded even with thousands of roots.
                    if map.marks.len() < 64 {
                        map.marks.push(item.bounds);
                    }
                }
            }
            maps.replace(next);
        }
        Ref::map(maps.borrow(), |maps| &maps.pages[page])
    }
}
