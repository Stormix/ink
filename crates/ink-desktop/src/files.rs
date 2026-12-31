//! Opening, saving, importing and exporting. All file access happens off the UI thread.

use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

use ink_model::{
    Appearance, Asset, Document, Fill, ImageFit, MODEL_BYTES, MODEL_MIME, ModelView, Node, Paint,
    Point, Source,
};
pub use ink_owner::links::{display, relative_link};
use ink_owner::{ExternalChange, Library, Owner, Place, explain, token_sync::Conflicts};
use rune::{FileDialogOptions, Tx};

use crate::{
    edit, interchange,
    link::{Job, guard},
    settings::{t, tf},
    state::{Confirm, Ink, Session, new_id},
    tabs, video,
};

/// File types the Open dialog offers. Anything but `.ink` is imported as a new draft.
const OPENS: &[&str] = &["ink", "pen", "json", "fig", "svg"];

fn dialog(title: &str, filters: &[(&str, &[&str])], name: Option<String>) -> FileDialogOptions {
    let own = |(label, kinds): &(&str, &[&str])| {
        (
            label.to_string(),
            kinds.iter().map(|kind| kind.to_string()).collect(),
        )
    };
    FileDialogOptions {
        title: title.into(),
        file_name: name,
        filters: filters.iter().map(own).collect(),
        ..FileDialogOptions::default()
    }
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

/// A file name from a design, page or layer name.
fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect()
}

/// What a file becomes in the editor, and anything worth telling the user about it.
pub struct Loaded {
    pub owner: Owner,
    pub notes: Vec<String>,
}

type Shelf = Result<Library, String>;

/// Keeps a new design as a draft, or only in memory when the library is unavailable.
pub(crate) fn create(library: &Shelf, document: Document) -> Result<Owner, String> {
    match library {
        Ok(library) => library.create(document),
        Err(_) => Owner::new(document),
    }
    .map_err(|error| explain(&error))
}

/// Opens a design, or imports another format as a new one. The source is never written to.
pub fn load(library: &Shelf, path: &Path) -> Result<Loaded, String> {
    if extension(path) != "ink" {
        let (mut document, mut notes) = ink_pen::import(path)?;
        notes.extend(video::fill_posters(&mut document));
        let owner = create(library, document)?;
        return Ok(Loaded { owner, notes });
    }
    let owner = match library {
        Ok(library) => Place::file(path).and_then(|place| library.open(&place)),
        Err(_) => Owner::open(path),
    };
    owner
        .map(|owner| Loaded {
            owner,
            notes: vec![],
        })
        .map_err(|error| explain(&error))
}

/// Like `load`, for a file named on the command line. A new `.ink` file is created.
fn load_or_create(library: &Shelf, path: &Path) -> Result<Loaded, String> {
    if extension(path) == "ink" && !path.exists() {
        Owner::open(path).map_err(|error| format!("{error:#}"))?;
    }
    load(library, path)
}

/// Lists losses in a notice without filling the screen.
pub fn summary(notes: &[String]) -> String {
    match notes {
        [] => String::new(),
        [one] => one.clone(),
        [one, rest @ ..] => tf("{0}, and {1} more", &[one, &rest.len().to_string()]),
    }
}

// Documents

pub fn new(s: &mut Ink) {
    add_document(s, Document::default(), vec![], |_, _| {});
}

/// Opens a document that has no file yet, such as an import, as a draft in a new tab. Then runs
/// `then` with that tab.
pub fn add_document(
    s: &mut Ink,
    document: Document,
    notes: Vec<String>,
    then: impl FnOnce(&mut Ink, u64) + Send + 'static,
) {
    let library = s.library.clone();
    bring_in(
        s,
        document.name.clone(),
        None,
        t("A new design couldn’t be created").to_owned(),
        move || create(&library, document).map(|owner| Found::New(Loaded { owner, notes })),
        then,
    );
}

/// What opening a design came to.
pub enum Found {
    New(Loaded),
    /// The tab that already has it.
    Open(u64),
}

/// Names a file the way `bring_in` compares them, however the path was spelled.
pub fn source(path: &Path) -> String {
    let absolute = std::path::absolute(path);
    let name = display(absolute.as_deref().unwrap_or(path));
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name
    }
}

/// Reads a design in the background while a busy tab stands in for it, then runs `then` with its
/// tab. A second request for the same `source` is ignored, and so is a design whose busy tab was
/// closed meanwhile.
pub fn bring_in(
    s: &mut Ink,
    name: String,
    source: Option<String>,
    failure: String,
    work: impl FnOnce() -> Result<Found, String> + Send + 'static,
    then: impl FnOnce(&mut Ink, u64) + Send + 'static,
) {
    let Some(id) = tabs::begin(s, name, source) else {
        return;
    };
    let link = s.link.clone();
    s.link.run(
        move || {
            // Laying out a large design takes a while, so the tab is made here as well.
            guard(|| {
                Ok(work().map(|found| match found {
                    Found::New(Loaded { owner, notes }) => {
                        Ok((Box::new(Session::new(id, owner, link)), notes))
                    }
                    Found::Open(id) => Err(id),
                }))
            })
            .unwrap_or_else(|error| Err(explain(&error)))
        },
        move |s, found, _| {
            if !tabs::end(s, id) {
                return;
            }
            match found {
                Ok(Ok((session, notes))) => {
                    tabs::show(s, session, notes);
                    then(s, id);
                }
                Ok(Err(open)) => {
                    tabs::activate(s, open);
                }
                Err(error) => {
                    tabs::failed(s, failure, error);
                    if s.at_home {
                        crate::tabs_home::refresh(s);
                    }
                }
            }
            tabs::report(s);
        },
    );
}

pub fn open(_: &mut Ink, tx: &mut Tx) {
    let options = dialog(t("Open"), &[(t("Designs"), OPENS)], None);
    tx.open_files(options, |s: &mut Ink, answer, _| match answer {
        Ok(Some(paths)) => {
            if !paths.is_empty() {
                crate::onboarding::close(s);
            }
            for path in paths {
                open_path(s, path);
            }
        }
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

/// Opens a file in a new tab, or shows the tab it is already open in.
///
/// Other formats become new drafts, some after a question about what to import.
pub fn open_path(s: &mut Ink, path: PathBuf) {
    if extension(&path) != "ink" {
        return interchange::open_path(s, path);
    }
    read(s, path, false);
}

/// Opens a file named on the command line. A new `.ink` file is created.
pub fn open_or_create(s: &mut Ink, path: PathBuf) {
    if extension(&path) != "ink" {
        return interchange::open_path(s, path);
    }
    read(s, path, true);
}

fn read(s: &mut Ink, path: PathBuf, create: bool) {
    let part =
        |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let failure = tf("{0} couldn’t be opened", &[&part(path.file_name())]);
    let (library, open) = (s.library.clone(), tabs::places(s));
    bring_in(
        s,
        part(path.file_stem()),
        Some(source(&path)),
        failure,
        move || {
            let place = Place::file(&path).ok();
            let known = open.iter().find(|(_, open)| Some(open) == place.as_ref());
            if let Some((id, _)) = known {
                return Ok(Found::Open(*id));
            }
            let load = if create { load_or_create } else { load };
            load(&library, &path).map(Found::New)
        },
        |_, _| {},
    );
}

/// Opens a recent design or draft, then runs `then` with its tab.
pub fn open_place(s: &mut Ink, place: Place, then: impl FnOnce(&mut Ink, u64) + Send + 'static) {
    if let Some((id, _)) = tabs::places(s).into_iter().find(|(_, open)| *open == place) {
        if tabs::activate(s, id) {
            then(s, id);
        }
        return;
    }
    let library = match &s.library {
        Ok(library) => library.clone(),
        Err(error) => {
            let error = error.clone();
            return s.fail(t("The design library is unavailable"), error);
        }
    };
    let (name, key) = match &place {
        Place::File(path) => {
            let name = path.file_stem().unwrap_or_default();
            (name.to_string_lossy().into_owned(), source(path))
        }
        Place::Draft(id) => (t("Draft").to_owned(), id.clone()),
    };
    bring_in(
        s,
        name,
        Some(key),
        t("The design couldn’t be opened").to_owned(),
        move || {
            let owner = library.open(&place).map_err(|error| explain(&error))?;
            let notes = vec![];
            Ok(Found::New(Loaded { owner, notes }))
        },
        then,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    Code,
    Ink,
}

pub struct TokenReview {
    pub conflicts: Conflicts,
    pub choices: BTreeMap<String, TokenSource>,
    then: Job,
}

impl TokenReview {
    pub fn remaining(&self) -> usize {
        self.conflicts
            .0
            .iter()
            .filter(|item| !self.choices.contains_key(&item.id))
            .count()
    }
}

pub fn resolve_tokens(s: &mut Ink) {
    if s.saving {
        return;
    }
    let Some(review) = s.token_review.take_if(|review| review.remaining() == 0) else {
        return;
    };
    let keep_ink = review
        .choices
        .into_iter()
        .filter_map(|(id, choice)| (choice == TokenSource::Ink).then_some(id))
        .collect();
    let owner = s.owner.clone();
    write(
        s,
        move || {
            crate::design_files::resolve(&owner, &review.conflicts, &keep_ink)
                .map_err(|error| error.context(crate::design_files::SyncFailed))
        },
        review.then,
    );
}

/// Saves, asking for a place the first time. Runs `then` once the document and any
/// opted-in token changes are on disk.
pub fn save(s: &mut Ink, tx: &mut Tx, then: impl FnOnce(&mut Ink, &mut Tx) + Send + 'static) {
    if s.saving || s.token_review.is_some() {
        return;
    }
    if s.at_home || !s.finish_drafts() {
        s.confirm = None;
        return;
    }
    if s.owner.path().is_none() {
        return save_as(s, tx, then);
    }
    // The disk bar already offers both ways to save a v2 design.
    if s.owner.status().upgrade.is_some() {
        s.confirm = None;
        return;
    }
    let owner = s.owner.clone();
    write(s, move || crate::design_files::save(&owner, None), then);
}

pub fn upgrade(s: &mut Ink, revision: u64) {
    if !s.saving && s.token_review.is_none() && s.finish_drafts() {
        let owner = s.owner.clone();
        write(
            s,
            move || crate::design_files::save(&owner, Some(revision)),
            |_, _| {},
        );
    }
}

/// Saves an independent design without switching tabs or clearing the original's dirty state.
pub fn save_copy(s: &mut Ink, tx: &mut Tx) {
    if s.at_home || !s.finish_drafts() {
        return;
    }
    let tab = s.tab_id;
    let name = tf("{0} copy.ink", &[&safe(tabs::title(s, tab))]);
    let options = dialog(
        t("Save a copy"),
        &[(t("Ink document"), &["ink"])],
        Some(name),
    );
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ink(path),
            Ok(None) => return,
            Err(error) => return s.fail(t("The file dialog couldn’t open"), error.to_string()),
        };
        let Some(owner) = tabs::owner_in(s, tab).cloned() else {
            return;
        };
        s.link.run(
            move || {
                let folder = path
                    .parent()
                    .ok_or_else(|| anyhow::anyhow!("Missing folder"))?;
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| anyhow::anyhow!("Invalid file name"))?;
                owner.save_copy(folder, name)
            },
            move |s, result, _| {
                tabs::with(s, tab, |s| match result {
                    Ok(copy) => s.say(t("Saved a copy"), display(&copy.path)),
                    Err(error) => s.fail(t("The copy couldn’t be saved"), explain(&error)),
                });
            },
        );
    });
}

pub fn save_as(s: &mut Ink, tx: &mut Tx, then: impl FnOnce(&mut Ink, &mut Tx) + Send + 'static) {
    if s.at_home || !s.finish_drafts() {
        s.confirm = None;
        return;
    }
    let tab = s.tab_id;
    let name = format!("{}.ink", safe(tabs::title(s, tab)));
    let options = dialog(t("Save as"), &[(t("Ink document"), &["ink"])], Some(name));
    tx.save_file(options, move |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => {
            tabs::with(s, tab, |s| {
                let owner = s.owner.clone();
                let original = owner.path();
                if s.saving || !crate::chat::flush(s) {
                    return;
                }
                write(
                    s,
                    move || owner.save_as(&with_ink(path)),
                    move |s, tx| {
                        tabs::with(s, tab, |s| {
                            if original.is_some() && original != s.owner.path() {
                                s.chat = Default::default();
                            }
                        });
                        then(s, tx);
                    },
                );
            });
        }
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

/// Adds the extension without cutting a name such as “Home v1.2” short.
fn with_ink(path: PathBuf) -> PathBuf {
    if extension(&path) == "ink" {
        return path;
    }
    let mut path = path.into_os_string();
    path.push(".ink");
    path.into()
}

fn write(
    s: &mut Ink,
    save: impl FnOnce() -> anyhow::Result<()> + Send + 'static,
    then: impl FnOnce(&mut Ink, &mut Tx) + Send + 'static,
) {
    s.saving = true;
    let tab = s.tab_id;
    s.link.run(
        move || guard(save),
        move |s, result, tx| {
            if let Err(error) = &result
                && let Some(conflicts) = error.downcast_ref::<Conflicts>()
            {
                tabs::with(s, tab, |s| {
                    s.saving = false;
                    s.token_review = Some(TokenReview {
                        conflicts: conflicts.clone(),
                        choices: BTreeMap::new(),
                        then: Box::new(then),
                    });
                });
                return;
            }
            let saved = tabs::with(s, tab, |s| {
                s.saving = false;
                match &result {
                    Ok(()) => {
                        s.say(t("Saved"), s.file_name());
                        crate::figma_sync::design::saved(s);
                    }
                    Err(error) => save_failed(s, error),
                }
            });
            if saved.is_some() && result.is_ok() {
                then(s, tx);
            }
        },
    );
}

/// Reports a failed save, unless the bar about trouble on disk already says it with the choices.
pub fn save_failed(s: &mut Ink, error: &anyhow::Error) {
    if error.is::<crate::design_files::SyncFailed>() {
        return s.fail(
            t("Design saved, but tokens couldn’t sync"),
            error.root_cause().to_string(),
        );
    }
    let reason = explain(error);
    if error.downcast_ref::<ExternalChange>().is_none()
        && s.owner.status().error.as_ref() != Some(&reason)
    {
        s.fail(t("The design couldn’t be saved"), reason);
    }
}

/// Saves over the version on disk that the user was asked about.
pub fn overwrite(s: &mut Ink, change: ExternalChange) {
    if s.finish_drafts() {
        let owner = s.owner.clone();
        write(s, move || owner.save_over(&change).map(|_| ()), |_, _| {});
    }
}

/// Takes the version on disk. Unsaved edits stay behind as recovered work on Home.
pub fn reload(s: &mut Ink, _: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let (tab, owner, unsaved) = (s.tab_id, s.owner.clone(), s.unsaved());
    s.link.run(
        move || owner.reload(),
        move |s, result, _| {
            tabs::with(s, tab, |s| match result {
                Ok(_) if unsaved => s.say(
                    t("Reloaded from disk"),
                    t("Your unsaved version is under Recovered work on Home"),
                ),
                Ok(_) => s.say(t("Reloaded from disk"), ""),
                Err(error) => s.fail(t("The design couldn’t be reloaded"), explain(&error)),
            });
            if unsaved {
                crate::tabs_home::refresh(s);
            }
        },
    );
}

// Export

/// Writes a file that must not exist yet, and returns its name.
fn write_new(path: &Path, bytes: &[u8]) -> Result<String, String> {
    let mut file = std::fs::File::create_new(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            t("Choose a new file name to keep the existing file").to_owned()
        } else {
            error.to_string()
        }
    })?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

/// Exports one page as a design of its own, a picture or a drawing.
pub fn export_page(s: &mut Ink, page: &str, kind: &'static str, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let document = s.full().clone();
    let Some(name) = document.pages.iter().find(|p| p.id == page) else {
        return;
    };
    let label = match kind {
        "ink" => t("Ink document"),
        "png" => t("PNG image"),
        _ => t("SVG image"),
    };
    let options = dialog(
        t("Export page"),
        &[(label, &[kind])],
        Some(format!("{}.{kind}", safe(&name.name))),
    );
    let page = page.to_owned();
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let Ok(Some(path)) = answer else { return };
        let path = path.with_extension(kind);
        s.link.run(
            move || {
                let (bytes, notes) = if kind == "ink" {
                    let page = document.export_page(&page)?;
                    let bytes = serde_json::to_vec(&page).map_err(|error| error.to_string())?;
                    (bytes, vec![])
                } else {
                    let view = document.page_view(&page)?;
                    let scene = ink_scene::resolve(&view);
                    if scene.items.is_empty() {
                        return Err(t("The page is empty").to_owned());
                    }
                    if kind == "png" {
                        let png = ink_scene::ImageFormat::Png;
                        let picture = ink_scene::picture(&scene, &[], png, 2.)?;
                        (picture.bytes, picture.warnings)
                    } else {
                        let options = ink_scene::SvgOptions::default();
                        let drawing = ink_scene::portable_svg(&view, &scene, &[], options)?;
                        (drawing.markup.into_bytes(), drawing.warnings)
                    }
                };
                Ok((write_new(&path, &bytes)?, notes))
            },
            |s, result: Result<(String, Vec<String>), String>, _| match result {
                Ok((name, notes)) if notes.is_empty() => s.say(t("Exported"), name),
                Ok((name, notes)) => s.say(tf("Exported {0}", &[&name]), summary(&notes)),
                Err(error) => s.fail(t("The page couldn’t be exported"), error),
            },
        );
    });
}

pub fn export_pen(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let document = s.full().clone();
    let notes = ink_pen::preflight(&document);
    if notes.is_empty() {
        save_pen_copy(s, tx, document);
    } else {
        s.confirm = Some(Confirm::ExportPen(document, notes));
    }
}

pub fn save_pen_copy(s: &mut Ink, tx: &mut Tx, document: Arc<Document>) {
    let name = Path::new(&s.file_name())
        .with_extension("json")
        .to_string_lossy()
        .into_owned();
    let options = dialog(
        t("Export for Pen"),
        &[(t("Pen schema JSON"), &["json"])],
        Some(name),
    );
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let Ok(Some(path)) = answer else { return };
        s.link.run(
            move || ink_pen::export(&document, &path),
            |s, result, _| match result {
                Ok(notes) if notes.is_empty() => s.say("Exported for Pen", "Everything was kept"),
                Ok(notes) => s.say("Exported for Pen", summary(&notes)),
                Err(error) => s.fail("The document couldn’t be exported", error),
            },
        );
    });
}

// Images

/// Images are stored inside the design, which can be at most 256 MiB.
const LARGEST_IMAGE: u64 = 100 * 1024 * 1024;
pub const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp"];
/// What a fill takes: `IMAGES` and videos.
pub const MEDIA: &[&str] = &["png", "jpg", "jpeg", "webp", "mp4", "m4v", "mov", "webm"];
pub const MODELS: &[&str] = &["glb"];
pub type OpenedModel = Arc<ink_scene::Model>;
/// The box a model starts in.
const MODEL_SIZE: [f32; 2] = [640., 480.];

struct Picture {
    name: String,
    asset: Asset,
    /// The still image of a video.
    poster: Option<Asset>,
    size: [f32; 2],
    opened: Option<OpenedModel>,
}

pub fn read_model(path: &Path) -> Result<(Asset, OpenedModel), String> {
    let meta = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() || meta.len() > MODEL_BYTES {
        return Err(t("Choose a model up to 64 MB").to_owned());
    }
    open_model(std::fs::read(path).map_err(|error| error.to_string())?)
}

/// Drawing is quick while the second part is held, because the file isn't read again.
pub fn open_model(data: Vec<u8>) -> Result<(Asset, OpenedModel), String> {
    let asset = Asset {
        mime: MODEL_MIME.into(),
        data: data.into(),
    };
    let opened = ink_scene::open_model(&asset)?;
    Ok((asset, opened))
}

fn read_media(path: &Path) -> Result<Picture, String> {
    if is_model(path) {
        let name = path.file_stem().unwrap_or_default();
        let (asset, opened) = read_model(path)?;
        return Ok(Picture {
            name: name.to_string_lossy().into_owned(),
            asset,
            poster: None,
            size: MODEL_SIZE,
            opened: Some(opened),
        });
    }
    if !is_video(path) {
        return read_picture(path);
    }
    let clip = video::read(path)?;
    let name = path.file_stem().unwrap_or_default();
    Ok(Picture {
        name: name.to_string_lossy().into_owned(),
        asset: clip.asset,
        poster: Some(clip.poster),
        size: clip.size,
        opened: None,
    })
}

pub(crate) fn picture_asset(path: &Path) -> Result<(Asset, [f32; 2]), String> {
    read_picture(path).map(|picture| (picture.asset, picture.size))
}

fn read_picture(path: &Path) -> Result<Picture, String> {
    let meta = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() || meta.len() > LARGEST_IMAGE {
        return Err(t("Choose an image file up to 100 MB").to_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let (mime, [width, height]) =
        measure(&bytes).ok_or("Ink can place PNG, JPEG and WebP images")?;
    if width == 0 || height == 0 {
        return Err("The image has no size".into());
    }
    Ok(Picture {
        name: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        asset: Asset {
            mime: mime.into(),
            data: bytes.into(),
        },
        poster: None,
        size: [width as f32, height as f32],
        opened: None,
    })
}

pub fn is_image(path: &Path) -> bool {
    IMAGES.contains(&extension(path).as_str())
}

pub fn is_media(path: &Path) -> bool {
    MEDIA.contains(&extension(path).as_str())
}

fn is_model(path: &Path) -> bool {
    MODELS.contains(&extension(path).as_str())
}

pub fn is_video(path: &Path) -> bool {
    is_media(path) && !is_image(path)
}

pub fn read_image(path: &Path) -> Result<Arc<[u8]>, String> {
    read_picture(path).map(|picture| picture.asset.data)
}

/// Reads an image's type and size from its header.
fn measure(bytes: &[u8]) -> Option<(&'static str, [u32; 2])> {
    let be16 = |at: usize| {
        Some(u32::from(u16::from_be_bytes(
            bytes.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let be32 = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let le16 = |at: usize| {
        Some(u32::from(u16::from_le_bytes(
            bytes.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("image/png", [be32(16)?, be32(20)?]));
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut at = 2;
        loop {
            let marker = *bytes.get(at + 1)?;
            if bytes[at] != 0xff {
                return None;
            }
            // Start-of-frame markers, without the tables that share their range.
            if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                return Some(("image/jpeg", [be16(at + 7)?, be16(at + 5)?]));
            }
            at += 2 + be16(at + 2)? as usize;
        }
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        let size = match bytes.get(12..16)? {
            b"VP8 " => [le16(26)? & 0x3fff, le16(28)? & 0x3fff],
            b"VP8L" => {
                let bits = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
                [(bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1]
            }
            b"VP8X" => {
                let side = |at: usize| Some(le16(at)? + (u32::from(*bytes.get(at + 2)?) << 16) + 1);
                [side(24)?, side(27)?]
            }
            _ => return None,
        };
        return Some(("image/webp", size));
    }
    None
}

pub fn choose_image(_: &mut Ink, tx: &mut Tx) {
    tx.open_files(
        dialog(
            t("Place image, video or 3D model"),
            &[(t("Images, videos and 3D models"), &[MEDIA, MODELS].concat())],
            None,
        ),
        |s: &mut Ink, answer, _| {
            if let Ok(Some(paths)) = answer {
                let at = s.view.to_world(s.view.size.map(|side| side / 2.));
                place(s, paths, at);
            }
        },
    );
}

/// Files dropped on the canvas: documents open in tabs, images, videos and models are placed.
pub fn drop(s: &mut Ink, paths: &[PathBuf], at: Point) {
    let (images, others): (Vec<PathBuf>, Vec<PathBuf>) = paths
        .iter()
        .cloned()
        .partition(|path| is_media(path) || is_model(path));
    if !images.is_empty() {
        place(s, images, at);
    }
    for path in others {
        open_path(s, path);
    }
}

fn place(s: &mut Ink, paths: Vec<PathBuf>, at: Point) {
    let tab = s.tab_id;
    s.link.run(
        move || {
            paths
                .iter()
                .map(|path| read_media(path))
                .collect::<Vec<_>>()
        },
        move |s, pictures, _| {
            tabs::with(s, tab, |s| put(s, pictures, at));
        },
    );
}

/// Places a picture of a website at the size the page has there.
/// `reveal` moves the view to the picture. Without it the view only moves when no part of the
/// picture would be on screen.
pub fn place_capture(
    s: &mut Ink,
    name: &str,
    file: Vec<u8>,
    wide: f32,
    [x, y]: [f32; 2],
    reveal: bool,
) {
    let Some((mime, [width, height])) = measure(&file) else {
        return;
    };
    let size = [wide.round(), (wide * height as f32 / width as f32).round()];
    let picture = Picture {
        name: name.trim_end_matches(".png").to_owned(),
        asset: Asset {
            mime: mime.into(),
            data: file.into(),
        },
        poster: None,
        size,
        opened: None,
    };
    let at = Point {
        x: x + size[0] / 2.,
        y: y + size[1] / 2.,
    };
    put(s, vec![Ok(picture)], at);
    if let Some(area) = s.bounds(&s.selection) {
        if reveal || !s.sees(area) {
            s.set_camera(s.view.fit(area, s.insets(), 1.));
        }
    }
}

/// Places a model under an asset ID that was chosen for it.
pub fn place_model(s: &mut Ink, name: String, id: String, asset: Asset, at: Point) -> bool {
    let [width, height] = MODEL_SIZE;
    let node = Node {
        id: new_id("image"),
        name,
        x: (at.x - width / 2.).round(),
        y: (at.y - height / 2.).round(),
        width,
        height,
        appearance: Appearance {
            fills: vec![Paint {
                source: Source::Model {
                    model: ModelView::new(id.clone()),
                },
                ..Paint::default()
            }],
            ..Appearance::default()
        },
        ..Node::default()
    };
    edit::create(s, node, vec![(id, asset)]).is_some()
}

fn put(s: &mut Ink, pictures: Vec<Result<Picture, String>>, at: Point) {
    for (index, picture) in pictures.into_iter().enumerate() {
        let Picture {
            name,
            asset,
            poster,
            size: [width, height],
            opened,
        } = match picture {
            Ok(picture) => picture,
            Err(error) => {
                s.fail("The file couldn’t be placed", error);
                continue;
            }
        };
        let id = new_id("asset");
        let offset = index as f32 * 24.;
        if let Some(_opened) = opened {
            let at = Point {
                x: at.x + offset,
                y: at.y + offset,
            };
            place_model(s, name, id, asset, at);
            continue;
        }
        let mut assets = vec![(id.clone(), asset)];
        let (fill, appearance) = match poster {
            None => (
                Some(Fill::Image {
                    asset: id,
                    fit: ImageFit::Cover,
                }),
                Appearance::default(),
            ),
            Some(poster) => {
                let still = new_id("asset");
                assets.push((still.clone(), poster));
                let source = Source::Image {
                    asset: id,
                    fit: ImageFit::Cover,
                    crop: None,
                    link: None,
                    poster: Some(still),
                };
                let fills = vec![Paint {
                    source,
                    ..Paint::default()
                }];
                (
                    None,
                    Appearance {
                        fills,
                        ..Appearance::default()
                    },
                )
            }
        };
        let node = Node {
            id: new_id("image"),
            name,
            x: (at.x - width / 2. + offset).round(),
            y: (at.y - height / 2. + offset).round(),
            width,
            height,
            fill,
            appearance,
            ..Node::default()
        };
        edit::create(s, node, assets);
    }
}
