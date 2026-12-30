use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use ink_model::{Batch, Command, Document, TextSpan};
use ink_owner::Owner;
use ink_pen::fonts::{self, File, Host, Want};
use ink_scene::text::Fonts;
use serde_json::json;
use tear_pbt::{prop_assert, prop_assert_eq};

#[path = "../../../crates/ink-desktop/src/typography/studio/matching.rs"]
mod matching;

#[path = "fonts/woff2.rs"]
mod woff2;

#[tear_pbt::test]
fn local_matches_respect_the_locked_role(heading: bool, similar: bool, varied: u8) {
    use ink_scene::text::{Face, FaceMetrics, Family};
    use matching::{Profile, Query, Role};
    let faces: Vec<_> = ["Georgia", "Verdana", "Inter", "Garamond"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let family = Family {
                name: (*name).into(),
                attached: i == 2,
                faces: vec![Face {
                    weight: 400,
                    italic: false,
                    variable: true,
                }],
            };
            Profile::new(
                &family,
                FaceMetrics {
                    x_height: Some(0.42 + f32::from(varied % 12) * 0.01),
                    average_width: Some(0.5),
                    ..Default::default()
                },
            )
        })
        .collect();
    let query = Query {
        role: None,
        heading: "Georgia",
        body: "Inter",
        search: "",
        similar,
    };
    let pairs = query.rank(&faces);
    prop_assert!(!pairs.is_empty());
    for pair in pairs {
        prop_assert!(pair.heading.unwrap() != pair.body.unwrap());
    }
    let role = if heading { Role::Heading } else { Role::Body };
    let locked = if heading { Role::Body } else { Role::Heading };
    let single = Query {
        role: Some(role),
        ..query
    };
    let ranked = single.rank(&faces);
    prop_assert!(
        ranked
            .iter()
            .all(|choice| choice.for_role(locked).is_none())
    );
    let best = &faces[ranked[0].for_role(role).unwrap()];
    let locked_index = if heading { 2 } else { 0 };
    prop_assert!(best.contrasts(&faces[locked_index]));
    prop_assert!(best.close_proportions(&faces[locked_index]));
    if similar {
        let current = if heading { 0 } else { 2 };
        prop_assert!(
            ranked
                .iter()
                .all(|choice| choice.for_role(role) != Some(current))
        );
    }
    let mood = Query {
        search: "classic",
        ..single
    }
    .rank(&faces);
    prop_assert!(!mood.is_empty());
    prop_assert!(
        mood.iter()
            .all(|choice| faces[choice.for_role(role).unwrap()].mood == "classic")
    );
    let missing = Query {
        role: Some(Role::Body),
        heading: "Georgia",
        body: "Missing",
        search: "ver dana",
        similar: true,
    }
    .rank(&faces);
    prop_assert_eq!(missing.len(), 1);
    prop_assert_eq!(missing[0].body, Some(1));
    prop_assert_eq!(
        matching::with_family("Missing, serif", "Verdana"),
        "Verdana, serif"
    );
}

const FAMILY: &str = "Inktests Grotesk";

/// A real font under a name that no computer has.
fn font() -> Vec<u8> {
    let mut bytes =
        include_bytes!("../../../crates/ink-desktop/assets/fonts/FamiljenGrotesk.ttf").to_vec();
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    for (old, new) in [
        (b"Familjen".to_vec(), b"Inktests".to_vec()),
        (wide("Familjen"), wide("Inktests")),
    ] {
        for at in 0..bytes.len() - old.len() {
            if bytes[at..].starts_with(&old) {
                bytes[at..at + new.len()].copy_from_slice(&new);
            }
        }
    }
    bytes
}

fn file(family: &'static str, name: &str, size: usize) -> File {
    File {
        family,
        license: "OFL-1.1",
        url: format!("{}test/{name}%5Bwght%5D.ttf", fonts::SOURCE),
        italic: false,
        weights: 400..=700,
        size,
        sha256: "0123456789abcdef",
    }
}

fn want<'a>(file: &'a File, family: &str) -> Want<'a> {
    Want {
        file,
        family: family.into(),
    }
}

/// Moves the font of a layer to a span over its first word.
fn into_span(document: &mut Document, id: &str) {
    let node = document.nodes.get_mut(id).unwrap();
    let span = TextSpan {
        start: 0,
        end: 7,
        font_family: Some(std::mem::replace(&mut node.font_family, "serif".into())),
        font_weight: Some(std::mem::replace(&mut node.font_weight, 400)),
        italic: Some(std::mem::take(&mut node.typography.italic)),
        ..TextSpan::default()
    };
    node.typography.spans = vec![span];
}

/// The design after a save and a new start. An owner keeps its file locked, so the one that saves
/// is gone before the file opens again.
fn reopened(document: &Document) -> Arc<Document> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("design.ink");
    let owner = Owner::new(document.clone()).unwrap();
    owner.save_as(&path).unwrap();
    drop(owner);
    Owner::open(&path).unwrap().snapshot().document
}

/// A Pen file with one text layer for each family, weight and slant.
fn design(texts: &[(String, u16, bool)]) -> (Document, Vec<String>) {
    let layers: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(at, (family, weight, italic))| {
            json!({
                "type": "text", "id": format!("text{at}"), "content": "Private words",
                "fontFamily": family, "fontWeight": weight.to_string(),
                "fontStyle": if *italic { "italic" } else { "normal" }
            })
        })
        .collect();
    let file = json!({"version": ink_pen::SCHEMA, "children": layers}).to_string();
    ink_pen::read_pen(file.as_bytes(), "Private name", None).unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Whole,
    Short,
    Long,
    Damaged,
    Offline,
}

impl Answer {
    fn pick(kind: u8) -> Self {
        [
            Self::Whole,
            Self::Short,
            Self::Long,
            Self::Damaged,
            Self::Offline,
        ][usize::from(kind) % 5]
    }
}

struct Server {
    body: Vec<u8>,
    answers: Vec<Answer>,
    asked: RefCell<Vec<String>>,
    /// The most bytes taken from one answer.
    taken: Cell<usize>,
}

impl Server {
    fn new(answers: Vec<Answer>) -> Self {
        Self {
            body: font(),
            answers,
            asked: RefCell::default(),
            taken: Cell::new(0),
        }
    }
}

impl Host for Server {
    fn fetch(
        &self,
        url: &str,
        time: Duration,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        assert!(!time.is_zero());
        let answer = self.answers.get(self.asked.borrow().len()).copied();
        self.asked.borrow_mut().push(url.to_owned());
        let mut body = self.body.clone();
        match answer.unwrap_or(Answer::Offline) {
            Answer::Whole => {}
            Answer::Short => body.truncate(body.len() / 2),
            Answer::Long => body.resize(body.len() * 4, 0),
            Answer::Damaged => body[1000] ^= 1,
            Answer::Offline => return Err("That website couldn’t be found".into()),
        }
        let mut taken = 0;
        for part in body.chunks(16 * 1024) {
            take(part)?;
            taken += part.len();
            self.taken.set(self.taken.get().max(taken));
        }
        Ok(())
    }

    fn matches(&self, bytes: &[u8], _: &File) -> bool {
        bytes == self.body
    }
}

/// Only the addresses of cataloged files are ever asked for, whatever a design calls its fonts.
#[tear_pbt::test]
fn unknown_names_stay_on_this_computer(
    names: Vec<String>,
    picks: Vec<(u16, u16, bool)>,
    spans: bool,
) {
    let catalog = fonts::catalog();
    let mut texts: Vec<_> = names
        .iter()
        .map(|name| {
            let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
            (format!("Secret Client {name}"), 400, false)
        })
        .collect();
    texts.extend(picks.iter().map(|&(at, weight, italic)| {
        let family = catalog[usize::from(at) % catalog.len()].family;
        (family.to_owned(), weight % 900 + 100, italic)
    }));
    // A private name can also begin like a public one.
    texts.extend(picks.iter().map(|&(at, weight, italic)| {
        let family = catalog[usize::from(at) % catalog.len()].family;
        (format!("{family} Secret Bold"), weight % 900 + 100, italic)
    }));
    let (mut document, _) = design(&texts);
    if spans {
        for at in 0..texts.len() {
            into_span(&mut document, &format!("text{at}"));
        }
    }
    let wanted = fonts::wanted(&document, None);
    let server = Server::new(vec![]);
    fonts::download(&wanted, &server);
    for url in server.asked.borrow().iter() {
        prop_assert!(catalog.iter().any(|file| file.url == *url));
    }

    prop_assert!(wanted.len() <= fonts::FILES);
    prop_assert!(wanted.iter().map(|want| want.file.size).sum::<usize>() <= fonts::TOTAL);
    let distinct: BTreeSet<_> = wanted.iter().map(|want| &want.file.url).collect();
    prop_assert_eq!(distinct.len(), wanted.len());
    for want in &wanted {
        prop_assert!(catalog.contains(want.file));
        prop_assert_eq!(want.family.as_str(), want.file.family);
        prop_assert!(!Fonts::system().has(&want.family));
        prop_assert!(texts.iter().any(|(family, ..)| *family == want.family));
    }
    // Pasting layers only looks at what was pasted.
    prop_assert!(fonts::wanted(&document, Some(&BTreeSet::new())).is_empty());
}

#[tear_pbt::test]
fn the_nearest_style_is_chosen(at: u16, weight: u16, italic: bool, span: bool) {
    let catalog = fonts::catalog();
    let family = catalog[usize::from(at) % catalog.len()].family;
    if Fonts::system().has(family) {
        return;
    }
    let weight = weight % 900 + 100;
    let (mut document, _) = design(&[(family.to_owned(), weight, italic)]);
    if span {
        into_span(&mut document, "text0");
    }
    let wanted = fonts::wanted(&document, None);
    prop_assert_eq!(wanted.len(), 1);
    let off = |file: &File| {
        let nearest = weight.clamp(*file.weights.start(), *file.weights.end());
        (file.italic != italic, nearest.abs_diff(weight))
    };
    let own = catalog.iter().filter(|file| file.family == family);
    prop_assert_eq!(off(wanted[0].file), own.map(off).min().unwrap());
}

/// Another spelling keeps its name in the design. One that names a style only gets that style.
#[tear_pbt::test]
fn other_spellings_get_the_style_they_name(at: u16, kind: u8, weight: u16, agrees: bool) {
    let catalog = fonts::catalog();
    let family = catalog[usize::from(at) % catalog.len()].family;
    let joined = family.replace(' ', "");
    let (name, named) = match kind % 5 {
        0 => (family.replace(' ', "-"), None),
        1 => (format!("{family} Variable"), None),
        2 => (format!("{family} SemiBold"), Some((600, false))),
        3 => (format!("{joined}-BoldItalic"), Some((700, true))),
        _ => (format!("{family} Italic"), Some((400, true))),
    };
    let is_family = catalog.iter().any(|file| file.family == name);
    if Fonts::system().has(&name) || is_family {
        return;
    }
    let weight = match named {
        Some((weight, _)) if agrees => weight,
        _ => weight % 900 + 100,
    };
    let (document, _) = design(&[(name.clone(), weight, false)]);
    let wanted = fonts::wanted(&document, None);
    prop_assert!(wanted.len() <= 1);
    for want in &wanted {
        prop_assert_eq!(want.file.family, family);
        prop_assert_eq!(&want.family, &name);
    }
    let Some((named, italic)) = named else {
        prop_assert_eq!(wanted.len(), 1);
        return;
    };
    let fits = |file: &File| {
        let fixed = file.weights.start() == file.weights.end();
        file.italic == italic && file.weights.contains(&named) && (fixed || weight == named)
    };
    prop_assert!(wanted.iter().all(|want| fits(want.file)));
    let mut own = catalog.iter().filter(|file| file.family == family);
    prop_assert_eq!(wanted.len(), usize::from(own.any(fits)));
}

/// One file under two names is fetched once, and both names work in the design.
#[test]
fn a_file_can_go_by_two_names() {
    let names = [FAMILY, "InktestsGrotesk", "Inktests-Grotesk"];
    let (document, _) = design(&names.map(|name| (name.to_owned(), 400, false)));
    let server = Server::new(vec![Answer::Whole]);
    let file = file(FAMILY, "Inktests", server.body.len());
    let found = fonts::download(&names.map(|name| want(&file, name)), &server);
    assert_eq!(server.asked.borrow().len(), 1);
    let (commands, families) = fonts::attach(&document, &found).unwrap();
    assert_eq!(families.len(), names.len());
    let owner = Owner::new(document).unwrap();
    let batch = Batch {
        author: "human".into(),
        request_id: "fonts".into(),
        base_revision: 0,
        label: "fonts".into(),
        commands,
    };
    owner.apply(batch).unwrap();
    let live = owner.snapshot().document;
    let local = Fonts::of(&live).fork();
    let face = ink_scene::text::Family {
        name: FAMILY.into(),
        attached: true,
        faces: local.faces(FAMILY),
    };
    let profiles = matching::profiles(&local, &[face]);
    assert_eq!(profiles.len(), 1);
    assert!(profiles[0].attached);
    assert!(Fonts::of(&Document::default()).metrics(FAMILY).is_none());
    for document in [&live, &reopened(&live)] {
        let fonts = Fonts::of(document);
        assert!(names.iter().all(|name| fonts.has(name)));
    }
}

#[test]
fn geist_works_offline_and_a_document_can_supply_its_own_face() {
    let (mut doc, _) = design(&[
        ("Geist".into(), 500, false),
        ("Geist Mono".into(), 400, false),
    ]);
    assert!(fonts::wanted(&doc, None).is_empty());
    assert!(doc.fonts.is_empty());
    let system = Fonts::of(&doc);
    for (family, data) in Fonts::BUNDLED {
        let face = ink_scene::text::FontSource::single(data).unwrap();
        assert_eq!(face.family, family);
        assert_eq!(face.weights, [100, 900]);
        assert!(system.has(family));
    }

    let sample = |fonts: &Fonts| {
        fonts
            .sample("Geist Mono", "iiiiiiii", 32., [0; 3])
            .unwrap()
            .width
    };
    let width = sample(&system);
    let (asset, mut faces) = ink_scene::text::decode_font(font()).unwrap();
    faces[0].family = "Geist Mono".into();
    faces[0].asset = "local".into();
    faces[0].file = "Local.ttf".into();
    doc.fonts = faces;
    doc.assets.insert("local".into(), asset);
    let local = sample(&Fonts::of(&doc));
    assert_ne!(local, width);
    assert_eq!(sample(&Fonts::of(&reopened(&doc))), local);
    assert_eq!(sample(&Fonts::system()), width);
}

/// The list ships with Ink, so there is nothing to generate.
#[test]
fn the_catalog_is_pinned_and_open() {
    let catalog = fonts::catalog();
    let lines = include_str!("../../../crates/ink-pen/src/fonts/catalog.tsv").lines();
    assert_eq!(catalog.len(), lines.count() - 1);
    for file in catalog {
        assert!(matches!(file.license, "OFL-1.1" | "Apache-2.0"));
        let path = file.url.strip_prefix(fonts::SOURCE).unwrap();
        let (commit, path) = path.split_once('/').unwrap();
        assert!(commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(path.starts_with("ofl/") || path.starts_with("apache/"));
        assert!(path.bytes().all(|b| b.is_ascii_graphic()) && !path.contains(".."));
        assert_eq!(file.sha256.len(), 64);
        assert!(file.size > 0 && file.size <= 4 * 1024 * 1024);
    }
}

/// Damaged files are left out, an answer never outgrows its file, and nothing is asked for once
/// the network is gone.
#[tear_pbt::test]
fn only_intact_files_get_in(kinds: Vec<u8>, foreign: u8) {
    let answers: Vec<_> = kinds
        .iter()
        .take(8)
        .map(|&kind| Answer::pick(kind))
        .collect();
    let server = Server::new(answers.clone());
    let foreign = usize::from(foreign % 8);
    let files: Vec<_> = (0..answers.len())
        .map(|at| {
            // Its bytes are intact but hold another family than the catalog says.
            let family = if at == foreign {
                "Elsewhere Sans"
            } else {
                FAMILY
            };
            file(family, &format!("Font{at}"), server.body.len())
        })
        .collect();
    let list: Vec<_> = files.iter().map(|file| want(file, file.family)).collect();
    let found = fonts::download(&list, &server);

    let reached = answers.iter().position(|answer| *answer == Answer::Offline);
    let asked = reached.map_or(answers.len(), |at| at + 1);
    prop_assert_eq!(server.asked.borrow().len(), asked);
    prop_assert!(server.taken.get() <= server.body.len());
    let good = answers[..reached.unwrap_or(answers.len())]
        .iter()
        .enumerate()
        .filter(|(at, answer)| **answer == Answer::Whole && *at != foreign)
        .count();
    prop_assert_eq!(found.len(), good);
}

/// Fonts arrive while the design is being edited, as one step that can be undone.
#[tear_pbt::test]
fn fonts_join_the_design_they_were_for(others: u8, replaced: bool, weight: u16, span: bool) {
    let mut texts = vec![(FAMILY.to_owned(), weight % 900 + 100, false)];
    for at in 0..others % 7 {
        texts.push((format!("Secret Client {at}"), 400, false));
    }
    let (mut document, notes) = design(&texts);
    if span {
        into_span(&mut document, "text0");
    }
    prop_assert!(notes.iter().any(|note| note.contains(FAMILY)));
    let owner = Owner::new(document).unwrap();
    let server = Server::new(vec![Answer::Whole]);
    let file = file(FAMILY, "Inktests", server.body.len());
    let found = fonts::download(&[want(&file, FAMILY)], &server);
    prop_assert_eq!(found.len(), 1);

    let edit = |label: &str, commands: Vec<Command>| {
        let document = owner.snapshot().document;
        let batch = Batch {
            author: "human".into(),
            request_id: label.into(),
            base_revision: document.revision,
            label: label.into(),
            commands,
        };
        owner.apply_on(&document.pages[0].id, batch).unwrap();
    };
    if replaced {
        let patch = json!({"font_family": "serif", "typography": {"spans": []}});
        edit(
            "replace",
            vec![Command::Update {
                id: "text0".into(),
                patch: patch.as_object().unwrap().clone(),
            }],
        );
    }
    let before = owner.snapshot().document;
    let Some((commands, families)) = fonts::attach(&before, &found) else {
        prop_assert!(replaced);
        return;
    };
    prop_assert!(!replaced);
    prop_assert_eq!(&families, &vec![FAMILY.to_owned()]);
    edit("fonts", commands);

    let live = owner.snapshot().document;
    for document in [&live, &reopened(&live)] {
        prop_assert!(Fonts::of(document).has(FAMILY));
        prop_assert_eq!(document.fonts[0].file.as_str(), "Inktests[wght].ttf");
        prop_assert_eq!(
            document.assets[&document.fonts[0].asset].data.as_ref(),
            server.body.as_slice()
        );
        // A second download of the same files has nothing left to do.
        prop_assert!(fonts::attach(document, &found).is_none());
        let after = fonts::update_notes(&notes, document, &families);
        let mentions = after.iter().filter(|note| note.contains(FAMILY)).count();
        prop_assert_eq!(mentions, 1);
        prop_assert_eq!(after.len(), 1 + usize::from(others % 7 > 0));
    }

    owner.undo("human", "undo", None, true).unwrap();
    let undone = owner.snapshot().document;
    prop_assert!(undone.fonts.is_empty() && undone.nodes == before.nodes);
}
