//! Importing Pen, Figma and SVG, and saving Pen copies. Files and conversions stay off the UI
//! thread, and a result is dropped when the tab it was meant for is no longer in front.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    panic::{UnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use crate::widgets::Button;
use ink_model::{Command, Document, Rect};
use ink_pen::figma;
use ink_scene::text::Fonts;
use rune::{ClipboardContent, El, FileDialogOptions, Tx, col, row, text};
use rune_kit::{ButtonVariant, Checkbox, ControlSize};
use serde_json::json;

use crate::{
    appearance, figma_sync, files, icons,
    icons::icon,
    settings::{Action, Group, ready, t, tf, tn},
    state::Ink,
    theme::kit,
    theme::space::EDGE,
    typography,
    widgets::{CONTROL, mini, section, surface},
};

const OPENS: &[&str] = &["fig", "svg", "pen", "json"];
/// The clipboard format with Figma's own data. Rune removes that from the HTML it hands out.
const RAW_HTML: &str = "HTML Format";
pub const LISTED: usize = 40;

#[derive(Default)]
pub struct State {
    /// Figma files waiting for a choice of pages. The panel shows the first.
    figma: VecDeque<Picker>,
    export: Option<Export>,
    report: Option<Report>,
    /// Listens for the Figma plugin while it is connected or may connect.
    pub sync: Option<figma_sync::Server>,
    /// What Ink and Figma both changed and nobody chose yet, by document ID.
    pub questions: BTreeMap<String, Vec<figma::merge::Clash>>,
    /// The documents whose questions someone left for later.
    pub later: BTreeSet<String>,
    /// What Figma didn't get from Ink the last time, by document ID.
    pub stays: BTreeMap<String, Vec<figma::outgoing::Stay>>,
    /// What is running, by job number.
    busy: BTreeMap<u64, Job>,
    job: u64,
}

struct Job {
    label: String,
    /// The file or design it works on. Only one job at a time may have it.
    subject: Option<String>,
}

/// A Figma file waiting for a choice of pages.
struct Picker {
    name: String,
    subject: String,
    file: Arc<figma::File>,
    pages: Vec<figma::PageInfo>,
    chosen: BTreeSet<usize>,
}

/// A Pen copy waiting for approval of what it leaves out, or for another name.
struct Export {
    tab: u64,
    document: Arc<Document>,
    name: String,
    notes: Vec<String>,
    /// Why the last name did not work.
    refused: Option<String>,
}

struct Report {
    title: String,
    notes: Vec<String>,
}

pub struct ImportNotice {
    notes: Vec<String>,
    images: usize,
    pub ask: bool,
}

pub fn imported(s: &mut Ink, notes: Vec<String>) {
    let missing = appearance::missing_web_images(s);
    let images = missing.len();
    let (title, detail) = if images == 0 {
        (
            t("Imported with changes").to_owned(),
            tn(notes.len(), "{0} issue to review", "{0} issues to review"),
        )
    } else {
        let detail = "Ink kept the links so you can load the images later.";
        (
            tn(images, "{0} web image skipped", "{0} web images skipped"),
            t(detail).to_owned(),
        )
    };
    s.say(title, detail);
    if let Some(notice) = &mut s.notice {
        notice.import = Some(ImportNotice {
            notes,
            images,
            ask: images > 0,
        });
    }
}

/// Says which fonts were saved in the design, and brings its import notes up to date.
pub fn fonts_added(s: &mut Ink, before: &[String], families: &[String]) {
    let document = s.owner.snapshot().document;
    let notes = ink_pen::fonts::update_notes(before, &document, families);
    if let Some(report) = &mut s.ext.interchange.report
        && report.notes == before
    {
        report.notes.clone_from(&notes);
    }
    let title = tn(
        families.len(),
        "{0} missing font added",
        "{0} missing fonts added",
    );
    let detail = families.join(", ");
    let Some(notice) = &mut s.notice else {
        return s.say(title, detail);
    };
    if let Some(import) = &mut notice.import {
        import.notes = notes;
        // Skipped images are still waiting for an answer.
        if import.images == 0 {
            (notice.title, notice.detail) = (title, detail);
        }
    }
}

fn view_changes(s: &mut Ink, _: &mut Tx) {
    if let Some(import) = s.notice.take().and_then(|notice| notice.import) {
        s.ext.interchange.report = Some(Report {
            title: tf("Imported {0}", &[&s.full().name]),
            notes: import.notes,
        });
        crate::extensions::open_interchange(s);
    }
}

pub fn notice(import: &ImportNotice, title: &str, detail: &str) -> El {
    let k = &*kit();
    let images = import.images > 0;
    let glyph = if images {
        &icons::IMAGE
    } else {
        &icons::IMPORT
    };
    let mut actions = row().gap(6.).items_center();
    if images {
        actions = actions.child(button(
            "review-images",
            "Review images",
            ButtonVariant::Contrast,
            |s, _| appearance::review_images(s),
        ));
    }
    actions = actions.child(button(
        "view-changes",
        "View changes",
        ButtonVariant::Neutral,
        view_changes,
    ));
    surface(row().key("notice"))
        .role("status")
        .items_start()
        .pl(16.)
        .pr(8.)
        .py(8.)
        .gap(8.)
        .child(icon(glyph, 16.).color(k.c.icon_muted))
        .child(
            col()
                .max_w(320.)
                .gap(4.)
                .child(
                    text(title)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    text(detail)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap_anywhere(),
                )
                .child(actions.mt(8.)),
        )
        .child(mini("dismiss".into(), &icons::CLOSE, "Dismiss", |s, _| {
            s.notice = None
        }))
}

type Imported = Result<(Document, Vec<String>), String>;

pub const ACTIONS: &[Action] = &[
    Action {
        id: "import-design",
        title: "Import Figma, SVG or Pen file",
        group: Group::File,
        keys: "",
        words: "open fig svg pen json interchange",
        ready: ready::always,
        run: open,
    },
    Action {
        id: "connect-figma",
        title: "Connect to Figma",
        group: Group::File,
        keys: "",
        words: "sync plugin import",
        ready: ready::always,
        run: figma_sync::connect,
    },
    Action {
        id: "place-svg",
        title: "Place SVG on this page",
        group: Group::File,
        keys: "",
        words: "import insert vector",
        ready: ready::document,
        run: place_svg,
    },
    Action {
        id: "paste-design",
        title: "Paste Figma layers or SVG",
        group: Group::Edit,
        keys: "",
        words: "clipboard import figma svg",
        ready: ready::document,
        run: paste,
    },
    Action {
        id: "save-pen",
        title: "Save a new Pen file",
        group: Group::File,
        keys: "",
        words: "export interchange copy",
        ready: ready::document,
        run: save_pen,
    },
];

fn dialog(title: &str, label: &str, kinds: &[&str], name: Option<String>) -> FileDialogOptions {
    FileDialogOptions {
        title: t(title).into(),
        file_name: name,
        filters: vec![(
            t(label).into(),
            kinds.iter().map(|kind| kind.to_string()).collect(),
        )],
        ..FileDialogOptions::default()
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or("Untitled".into(), |stem| {
        stem.to_string_lossy().into_owned()
    })
}

/// Whether a file is being read, converted or saved.
pub fn busy(s: &Ink) -> bool {
    !s.ext.interchange.busy.is_empty()
}

/// Says so when a file or design is being worked on already, so a second request does nothing.
fn is_taken(s: &mut Ink, subject: &str) -> bool {
    let state = &s.ext.interchange;
    let mut jobs = state.busy.values();
    let running = jobs.find(|job| job.subject.as_deref() == Some(subject));
    let detail = match running {
        Some(job) => job.label.clone(),
        None if state.figma.iter().any(|picker| picker.subject == subject) => {
            t("Choose its pages first").to_owned()
        }
        None => return false,
    };
    s.say(t("Already in progress"), detail);
    crate::extensions::open_interchange(s);
    true
}

fn run_job<T: Send + 'static>(
    s: &mut Ink,
    label: String,
    subject: Option<String>,
    work: impl FnOnce() -> T + Send + UnwindSafe + 'static,
    done: impl FnOnce(&mut Ink, T, &mut Tx) + Send + 'static,
) {
    let state = &mut s.ext.interchange;
    state.job += 1;
    let job = state.job;
    state.busy.insert(job, Job { label, subject });
    s.link.run(
        move || catch_unwind(work),
        move |s, result, tx| {
            let job = s.ext.interchange.busy.remove(&job);
            let label = job.map_or(String::new(), |job| job.label);
            match result {
                Ok(value) => done(s, value, tx),
                Err(_) => {
                    let error = t("The file converter stopped unexpectedly");
                    let task = label.trim_end_matches('…');
                    report(s, error.into(), &[task.to_owned()]);
                    s.fail(error, task);
                }
            }
        },
    );
}

/// Forgets a Pen copy that waits for approval, since it belongs to the tab that was in front.
pub fn switched(s: &mut Ink) {
    s.ext.interchange.export = None;
}

/// Whether a Figma file still needs a choice of pages, so the panel should stay open.
pub fn waiting(s: &Ink) -> bool {
    !s.ext.interchange.figma.is_empty()
}

pub fn report(s: &mut Ink, title: String, notes: &[String]) {
    s.ext.interchange.report = Some(Report {
        title,
        notes: notes.to_vec(),
    });
}

// Files

pub fn open(_: &mut Ink, tx: &mut Tx) {
    let options = dialog("Import", "Figma, SVG and Pen", OPENS, None);
    tx.open_file(options, |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => open_path(s, path),
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

/// Imports a file as a new design. A Figma file with several pages asks which ones first.
pub fn open_path(s: &mut Ink, path: PathBuf) {
    let name = stem(&path);
    let subject = files::source(&path);
    if extension(&path) != "fig" {
        let library = s.library.clone();
        // The notes travel with the design, and the panel keeps a copy to read at leisure.
        let kept = Arc::new(OnceLock::new());
        let notes = kept.clone();
        files::bring_in(
            s,
            name.clone(),
            Some(subject),
            tf("{0} couldn’t be opened", &[&name]),
            move || {
                let loaded = files::load(&library, &path)?;
                kept.set(loaded.notes.clone()).ok();
                Ok(files::Found::New(loaded))
            },
            move |s, tab| {
                let notes = notes.get().map_or(&[][..], Vec::as_slice);
                report(s, tf("Imported {0}", &[&name]), notes);
                typography::fetch_missing(s, tab, None, notes.to_vec());
            },
        );
        return;
    }
    if is_taken(s, &subject) {
        return;
    }
    run_job(
        s,
        tf("Reading {0}…", &[&name]),
        Some(subject.clone()),
        move || {
            let file = figma::File::open(&path)?;
            let pages = file.pages()?;
            Ok((file, pages))
        },
        move |s, result: Result<_, String>, _| {
            let (file, pages) = match result {
                Ok(found) => found,
                Err(error) => return s.fail(tf("{0} couldn’t be opened", &[&name]), error),
            };
            let picker = Picker {
                chosen: pages.iter().map(|page| page.index).collect(),
                name,
                subject,
                file: Arc::new(file),
                pages,
            };
            if picker.pages.len() > 1 {
                s.ext.interchange.figma.push_back(picker);
                crate::extensions::open_interchange(s);
            } else {
                import_pages(s, picker);
            }
        },
    );
}

/// Opens a finished import in its own tab and lists what changed.
/// Opens an import as a new design, and then goes on in its tab.
pub fn show(
    s: &mut Ink,
    name: &str,
    result: Imported,
    then: impl FnOnce(&mut Ink, u64) + Send + 'static,
) {
    match result {
        Ok((document, notes)) => {
            report(s, tf("Imported {0}", &[name]), &notes);
            files::add_document(s, document, notes.clone(), move |s, tab| {
                typography::fetch_missing(s, tab, None, notes);
                then(s, tab);
            });
        }
        Err(error) => s.fail(tf("{0} couldn’t be opened", &[name]), error),
    }
}

fn import_pages(s: &mut Ink, picker: Picker) {
    let Picker {
        name,
        subject,
        file,
        chosen,
        ..
    } = picker;
    let title = name.clone();
    run_job(
        s,
        tf("Importing {0}…", &[&name]),
        Some(subject),
        move || {
            let pages: Vec<usize> = chosen.into_iter().collect();
            file.import(&pages, &title)
        },
        move |s, result, _| show(s, &name, result, |_, _| {}),
    );
}

// Placing layers on the current page

/// Where converted layers go: the tab and page in front when the conversion began.
struct Target {
    tab: u64,
    page: String,
    center: ink_model::Point,
}

impl Target {
    fn new(s: &Ink) -> Self {
        Self {
            tab: s.tab_id,
            page: s.page_id.clone(),
            center: s.view.to_world(s.view.size.map(|side| side / 2.)),
        }
    }

    fn is_here(&self, s: &Ink) -> bool {
        s.tab_id == self.tab && s.page_id == self.page
    }

    /// Moves the layers so that together they are centered on the target.
    fn center(&self, document: &mut Document) {
        let scene = ink_scene::resolve(document);
        let bounds = scene.extent().unwrap_or(Rect {
            x: self.center.x,
            y: self.center.y,
            ..Rect::default()
        });
        let x = (self.center.x - bounds.x - bounds.width / 2.).round();
        let y = (self.center.y - bounds.y - bounds.height / 2.).round();
        for id in &document.roots {
            if let Some(node) = document.nodes.get_mut(id) {
                node.x += x;
                node.y += y;
            }
        }
    }
}

/// Converts off the UI thread, then hands the layers over if the target is still in front.
fn convert(
    s: &mut Ink,
    label: &str,
    work: impl FnOnce() -> Imported + Send + UnwindSafe + 'static,
    done: impl FnOnce(&mut Ink, Document, Vec<String>) + Send + 'static,
) {
    let target = Target::new(s);
    run_job(
        s,
        t(label).to_owned(),
        None,
        move || {
            let (mut document, notes) = work()?;
            target.center(&mut document);
            Ok((target, document, notes))
        },
        move |s, result: Result<_, String>, _| match result {
            Err(error) => s.fail(t("The layers couldn’t be converted"), error),
            Ok((target, _, _)) if !target.is_here(s) => s.say(
                t("Nothing was placed"),
                t("You switched to another page before the layers were ready"),
            ),
            Ok((_, document, notes)) => done(s, document, notes),
        },
    );
}

/// Adds converted layers to the current page as one undoable step.
fn insert(s: &mut Ink, document: Document, notes: Vec<String>) {
    let families = families(&document);
    let Document {
        roots,
        mut nodes,
        assets,
        ..
    } = document;
    let mut commands: Vec<Command> = assets
        .into_iter()
        .map(|(id, asset)| Command::PutAsset { id, asset })
        .collect();
    let mut stack: Vec<(String, Option<String>)> =
        roots.iter().rev().map(|id| (id.clone(), None)).collect();
    while let Some((id, parent)) = stack.pop() {
        let Some(mut node) = nodes.remove(&id) else {
            continue;
        };
        let children = std::mem::take(&mut node.children);
        stack.extend(children.into_iter().rev().map(|c| (c, Some(id.clone()))));
        commands.push(Command::Create {
            node,
            parent,
            index: None,
        });
    }
    if !s.apply("Place layers", commands) {
        return;
    }
    s.select(roots);
    placed(s, &notes, families);
}

fn families(document: &Document) -> BTreeSet<String> {
    // Instances can name fonts of their own.
    let expanded = document.expanded();
    let usage = expanded.as_ref().unwrap_or(document).font_usage();
    usage.into_keys().map(str::to_owned).collect()
}

fn placed(s: &mut Ink, notes: &[String], families: BTreeSet<String>) {
    report(s, t("Placed layers").into(), notes);
    if !notes.is_empty() {
        s.say(t("Placed with changes"), files::summary(notes));
    }
    let tab = s.tab_id;
    typography::fetch_missing(s, tab, Some(families), notes.to_vec());
}

pub fn place_svg(_: &mut Ink, tx: &mut Tx) {
    let options = dialog("Place SVG", "SVG image", &["svg"], None);
    tx.open_file(options, |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => convert(
            s,
            "Reading the SVG…",
            move || ink_pen::import(&path),
            insert,
        ),
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

// Clipboard

fn is_svg(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg") || text.starts_with("<?xml") && text.contains("<svg")
}

/// Pastes Figma layers or SVG markup, for the menu and the panel.
pub fn paste(_: &mut Ink, tx: &mut Tx) {
    tx.read_clipboard(|s: &mut Ink, content, tx| {
        if is_svg(content.text()) {
            return convert_svg(s, content.text().to_owned(), insert);
        }
        read_figma(tx, |s, found| match found {
            Some(html) => convert_figma(s, html, insert),
            None => s.say(
                t("Nothing to paste"),
                t("Copy layers in Figma or SVG markup first"),
            ),
        });
    });
}

/// Takes over a paste that may hold Figma layers or SVG markup.
///
/// When it returns true, `then` runs later: with Ink's own clipboard layers in the content's text,
/// or with the original content when it held neither.
pub fn take_paste(
    s: &mut Ink,
    content: &ClipboardContent,
    tx: &mut Tx,
    then: impl Fn(&mut Ink, &ClipboardContent) + Copy + Send + 'static,
) -> bool {
    let text = content.text();
    let deliver = move |s: &mut Ink, document: Document, notes: Vec<String>| {
        let families = families(&document);
        let clip = json!({
            "ink": 1,
            "roots": document.roots,
            "nodes": document.nodes,
            "assets": document.assets,
        });
        then(s, &ClipboardContent::new(clip.to_string()));
        placed(s, &notes, families);
    };
    if is_svg(text) {
        convert_svg(s, text.to_owned(), deliver);
        return true;
    }
    let has_html = content.html().is_some()
        || content
            .offered_types()
            .iter()
            .any(|kind| kind.starts_with("text/html"));
    if !has_html || text.trim_start().starts_with("{\"ink\"") {
        return false;
    }
    let (original, tab, page) = (content.clone(), s.tab_id, s.page_id.clone());
    read_figma(tx, move |s, found| match found {
        Some(html) => convert_figma(s, html, deliver),
        None if s.tab_id == tab && s.page_id == page => then(s, &original),
        None => {}
    });
    true
}

fn read_figma(tx: &mut Tx, done: impl FnOnce(&mut Ink, Option<String>) + 'static) {
    tx.read_clipboard_format(RAW_HTML, |s: &mut Ink, bytes, _| {
        let html = bytes
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .filter(|html| html.contains("(figma)"));
        done(s, html);
    });
}

fn convert_svg(
    s: &mut Ink,
    markup: String,
    done: impl FnOnce(&mut Ink, Document, Vec<String>) + Send + 'static,
) {
    let work = move || ink_pen::svg::import(&markup, "SVG", None);
    convert(s, "Converting the SVG…", work, done);
}

fn convert_figma(
    s: &mut Ink,
    html: String,
    done: impl FnOnce(&mut Ink, Document, Vec<String>) + Send + 'static,
) {
    let work = move || {
        figma::File::from_html(&html)?
            .ok_or("The copied Figma layers are damaged")?
            .layers("Figma layers")
    };
    convert(s, "Converting Figma layers…", work, done);
}

// Saving for Pen

/// Checks what a Pen file cannot hold, and asks first when there is anything.
pub fn save_pen(s: &mut Ink, _: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let (document, tab) = (s.full().clone(), s.tab_id);
    let subject = saving(tab);
    if is_taken(s, &subject) {
        return;
    }
    let name = s.file_name();
    let name = format!("{}.pen", name.strip_suffix(".ink").unwrap_or(&name));
    run_job(
        s,
        t("Checking the design…").into(),
        Some(subject),
        move || {
            let notes = ink_pen::preflight(&document);
            Export {
                tab,
                document,
                name,
                notes,
                refused: None,
            }
        },
        move |s, export, tx| {
            if s.tab_id != tab {
                return;
            }
            if export.notes.is_empty() {
                write_pen(export, tx);
            } else {
                s.ext.interchange.export = Some(export);
                crate::extensions::open_interchange(s);
            }
        },
    );
}

fn saving(tab: u64) -> String {
    format!("save/{tab}")
}

/// Adds the extension to any other name, so that `Player 1.2` keeps its number.
fn pen_path(path: PathBuf) -> PathBuf {
    if matches!(extension(&path).as_str(), "pen" | "json") {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".pen");
    name.into()
}

/// Asks for a new file and writes it. A name that is taken is never replaced: the copy waits in
/// the panel for another one.
fn write_pen(export: Export, tx: &mut Tx) {
    let options = dialog(
        "Save for Pen",
        "Pen design",
        &["pen"],
        Some(export.name.clone()),
    );
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => pen_path(path),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        let name = stem(&path);
        let subject = saving(export.tab);
        if is_taken(s, &subject) {
            return;
        }
        let document = export.document.clone();
        run_job(
            s,
            tf("Saving {0}…", &[&name]),
            Some(subject),
            move || {
                ink_pen::export(&document, &path).map_err(|error| {
                    let free = ink_pen::unused_name(&path);
                    let name = free.file_name().unwrap_or_default().to_string_lossy();
                    (error, name.into_owned())
                })
            },
            move |s, result, _| match result {
                Ok(notes) => {
                    report(s, tf("Saved {0} for Pen", &[&name]), &notes);
                    s.say(t("Saved for Pen"), files::summary(&notes));
                }
                Err((error, name)) => {
                    s.fail(t("The Pen file couldn’t be saved"), error.clone());
                    if s.tab_id == export.tab {
                        s.ext.interchange.export = Some(Export {
                            name,
                            refused: Some(error),
                            ..export
                        });
                        crate::extensions::open_interchange(s);
                    }
                }
            },
        );
    });
}

// Panel

pub fn note(message: &str) -> El {
    let k = &*kit();
    text(message)
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap_anywhere()
}

fn button(
    key: &'static str,
    label: &str,
    variant: ButtonVariant,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    Button::new(t(label))
        .variant(variant)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key)
}

fn list(notes: &[String]) -> Vec<El> {
    let mut out: Vec<El> = notes
        .iter()
        .take(LISTED)
        .map(|line| {
            if let Some((message, layers)) = line.split_once(": ") {
                note(&format!("{}: {layers}", t(message)))
            } else {
                note(t(line))
            }
        })
        .collect();
    if notes.len() > LISTED {
        out.push(note(&tn(
            notes.len() - LISTED,
            "And {0} more change",
            "And {0} more changes",
        )));
    }
    out
}

pub fn panel(s: &Ink) -> El {
    let state = &s.ext.interchange;
    let mut body = Vec::new();
    for busy in state.busy.values() {
        body.push(row().px(EDGE).py(8.).child(note(&busy.label)));
    }
    if let Some(picker) = state.figma.front() {
        body.push(pages(picker));
    }
    if let Some(export) = &state.export {
        let (mut lines, again) = match &export.refused {
            Some(error) => (vec![note(error)], "Choose another name…"),
            None => (
                vec![note(t("A Pen file can’t hold everything in this design:"))],
                "Save anyway…",
            ),
        };
        if export.refused.is_none() {
            lines.extend(list(&export.notes));
        }
        lines.push(
            row()
                .gap(8.)
                .child(button(
                    "pen-save",
                    again,
                    ButtonVariant::Contrast,
                    |s, tx| {
                        if let Some(export) = s.ext.interchange.export.take() {
                            write_pen(export, tx);
                        }
                    },
                ))
                .child(button(
                    "pen-cancel",
                    "Cancel",
                    ButtonVariant::Neutral,
                    |s, _| {
                        s.ext.interchange.export = None;
                    },
                )),
        );
        body.push(section("Save for Pen", vec![], lines));
    }
    let neutral = ButtonVariant::Neutral;
    let in_design = ready::document(s).is_ok();
    let mut import = vec![button("import-open", "Open Figma, SVG or Pen…", neutral, open).w_full()];
    if in_design {
        import.push(
            button(
                "import-place",
                "Place SVG on this page…",
                neutral,
                place_svg,
            )
            .w_full(),
        );
        import.push(button("import-paste", "Paste Figma layers or SVG", neutral, paste).w_full());
    }
    import.push(note(t("The original file is never changed.")));
    body.push(section("Import", vec![], import));
    body.push(figma_sync::panel(s));
    if in_design {
        body.extend(figma_sync::stays(s));
    }
    if in_design {
        let save = button("export-pen", "Save a new Pen file…", neutral, save_pen).w_full();
        body.push(section("Export", vec![], vec![save]));
    }
    if let Some(report) = &state.report {
        let mut lines = if report.notes.is_empty() {
            vec![note(t("Everything was kept"))]
        } else {
            list(&report.notes)
        };
        if in_design && misses_fonts(s) {
            let fonts = |s: &mut Ink, _: &mut Tx| crate::extensions::open_fonts(s);
            lines.push(button("import-fonts", "Replace missing fonts…", neutral, fonts).w_full());
        }
        let dismiss = mini(
            "report-close".into(),
            &icons::CLOSE,
            "Dismiss this list",
            |s, _| s.ext.interchange.report = None,
        );
        body.push(section(&report.title, vec![dismiss], lines));
    }
    col().key("interchange").w_full().pb(4.).children(body)
}

fn misses_fonts(s: &Ink) -> bool {
    let shown = s.committed();
    !Fonts::of(&shown.document)
        .missing(&shown.expanded)
        .is_empty()
}

fn pages(picker: &Picker) -> El {
    let k = &*kit();
    let mut lines = vec![note(&tf(
        "Choose the pages to import from {0}.",
        &[&picker.name],
    ))];
    lines.extend(picker.pages.iter().map(|page| {
        let index = page.index;
        Checkbox::new(picker.chosen.contains(&index))
            .label(page.name.clone())
            .description(tn(page.layers, "{0} layer", "{0} layers"))
            .line_height(16.)
            .on_toggle(move |s: &mut Ink| {
                if let Some(picker) = s.ext.interchange.figma.front_mut()
                    && !picker.chosen.remove(&index)
                {
                    picker.chosen.insert(index);
                }
            })
            .build(k)
            .key(format!("figma-page/{index}"))
            .items_start()
    }));
    let count = tn(picker.chosen.len(), "Import {0} page", "Import {0} pages");
    let import = Button::new(count)
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Regular)
        .disabled(picker.chosen.is_empty())
        .on_press(|s: &mut Ink, _: &mut Tx| {
            if let Some(picker) = s.ext.interchange.figma.pop_front() {
                import_pages(s, picker);
            }
        })
        .build(k)
        .key("figma-import")
        .h(CONTROL);
    let cancel = button("figma-cancel", "Cancel", ButtonVariant::Neutral, |s, _| {
        s.ext.interchange.figma.pop_front();
    });
    lines.push(row().gap(8.).child(import).child(cancel));
    section("Figma pages", vec![], lines)
}
