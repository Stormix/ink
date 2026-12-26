//! Layer tree state shared by the editor, search and drag handlers.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::{Arc, Weak},
};

use ink_model::Document;
use rune::TextEdit;

/// A layer dragged in the tree.
pub struct Layer(pub String);
/// A component dragged onto the canvas.
pub struct Component(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Above,
    Inside,
    Below,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drop {
    pub id: String,
    pub place: Place,
}

/// A search of the layer tree.
#[derive(Default)]
pub struct Find {
    pub edit: TextEdit,
    /// The match last stepped to.
    pub at: Option<String>,
    pub cache: RefCell<Option<Found>>,
}

/// The matches for one query in one version of the document, in the order rows are listed.
#[derive(Clone)]
pub struct Found {
    pub query: String,
    pub document: Arc<Document>,
    pub order: Rc<Vec<String>>,
    pub hits: Rc<HashMap<String, Hit>>,
}

pub enum Hit {
    /// Where in the name.
    Name(Range<usize>),
    /// The part of the layer’s text around the match.
    Text(String),
    Id,
}

pub struct Line {
    pub id: String,
    pub depth: usize,
    pub open: Option<bool>,
}

/// What the layer list remembers between frames.
#[derive(Default)]
pub struct Listed {
    /// The rows last listed. A large page has too many to list again each time the window changes.
    pub rows: RefCell<Option<Rows>>,
    /// The tab and selection the list last scrolled to. `None` asks for it again.
    pub followed: Option<(u64, Vec<String>)>,
    /// The closed layer a dragged one rests on, and when it opens.
    pub resting: Option<(String, f64)>,
    /// The part of the context menu that is open.
    pub submenu: Option<&'static str>,
}

/// Rows, and what they were made from.
pub struct Rows {
    pub document: Weak<Document>,
    pub expanded_layers: HashSet<String>,
    pub query: String,
    pub lines: Rc<Vec<Line>>,
}
