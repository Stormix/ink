//! Libraries linked from other design files, and the starters that come with Ink.

use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use ink_model::{
    Batch, Command, Document, LibraryLink, Theme,
    design::{
        library::{self, LibraryPlan},
        starters::{self, OVERVIEW, SCHEME},
    },
    set_design,
};
use ink_owner::{Owner, Place};
use ink_scene::deck::{Picture, Slide};
use rune::{El, FileDialogOptions, Pixels, SurfaceFit, Tx, col, el, row, text};
use rune_kit::Switch;
use serde_json::json;

use super::{Found, MORE, REFRESH, button, item, menu, note, remember, run, small};
use crate::{
    files, icons,
    settings::{t, tf, tn},
    state::{HUMAN, Ink},
    tabs,
    theme::{ink, kit},
    widgets::{mini, section},
};

const PREVIEW: [f32; 2] = [208., 156.];
const LARGEST: u64 = 256 * 1024 * 1024;

pub fn blocks(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    vec![linked(s, layer), starter_list(s)]
}

// Reading

/// Where a library is, given the folder of the design that links it.
fn locate(source: &str, folder: Option<&Path>) -> Result<PathBuf, String> {
    let path = Path::new(source.strip_prefix("//?/").unwrap_or(source));
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        folder
            .ok_or("Save this design first, so its libraries can be found")?
            .join(path)
    };
    // The panel checks links from opened designs automatically. Never probe UNC or device paths.
    if files::local_root(&path).is_none()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ink"))
    {
        return Err("Choose an .ink library on a local drive".into());
    }
    Ok(path)
}

fn read(source: &str, folder: Option<&Path>) -> Result<Document, String> {
    if let Some(key) = source.strip_prefix(SCHEME) {
        return starters::document(key).ok_or_else(|| format!("There is no starter {key}"));
    }
    let path = locate(source, folder)?;
    let Place::File(path) = Place::file(&path).map_err(|error| format!("{error:#}"))? else {
        return Err("Choose a saved design".into());
    };
    if files::local_root(&path).is_none() {
        return Err("Choose an .ink library on a local drive".into());
    }
    let metadata =
        std::fs::metadata(&path).map_err(|error| format!("{}: {error}", files::display(&path)))?;
    if !metadata.is_file() {
        return Err("Choose a regular .ink file".into());
    }
    if metadata.len() > LARGEST {
        return Err("The library is larger than 256 MiB".into());
    }
    let data =
        std::fs::read(&path).map_err(|error| format!("{}: {error}", files::display(&path)))?;
    serde_json::from_slice(&data).map_err(|error| format!("{}: {error}", files::display(&path)))
}

/// A path from the design's folder when both are on one drive, so the pair can move together.
fn relative(path: &Path, folder: Option<&Path>) -> String {
    folder
        .and_then(|folder| files::relative_link(folder, path))
        .unwrap_or_else(|| files::display(path).replace('\\', "/"))
}

fn folder(s: &Ink) -> Option<PathBuf> {
    s.owner.path()?.parent().map(Path::to_path_buf)
}

/// The state of each library's copies, which undo and other participants can change too.
pub(super) type Copies = BTreeMap<String, (String, String)>;

fn copies(doc: &Document) -> Copies {
    let links = doc.design.libraries.iter();
    links
        .map(|(id, link)| (id.clone(), (link.digest.clone(), link.source.clone())))
        .collect()
}

/// Notices when a linked file is saved, without reading it.
#[derive(Default)]
pub(super) struct Watch {
    due: Option<Instant>,
    /// The files as they were when they were last read.
    seen: Arc<Mutex<Vec<Option<(SystemTime, u64)>>>>,
    changed: Arc<AtomicBool>,
}

const LOOK_AGAIN: Duration = Duration::from_secs(3);

/// Looks at the libraries again when their files or the copies here changed. The first look waits
/// until someone opens a panel that shows them.
pub(super) fn keep_checking(s: &mut Ink) {
    let state = &s.ext.design;
    let Some((tab, seen)) = &state.checked else {
        return;
    };
    if *tab != s.tab_id || state.busy {
        return;
    }
    let revision = s.revision();
    let stale = state.compared != revision && *seen != copies(s.full());
    s.ext.design.compared = revision;
    if stale || s.ext.design.watch.changed.swap(false, Ordering::Relaxed) {
        return check(s);
    }
    let now = Instant::now();
    if s.ext.design.watch.due.is_some_and(|due| now < due) {
        return;
    }
    s.ext.design.watch.due = Some(now + LOOK_AGAIN);
    let paths = paths(s);
    if paths.is_empty() {
        return;
    }
    let watch = &s.ext.design.watch;
    let (seen, changed) = (watch.seen.clone(), watch.changed.clone());
    std::thread::spawn(move || {
        let now = stamps(&paths);
        if let Ok(seen) = seen.lock()
            && *seen != now
        {
            changed.store(true, Ordering::Relaxed);
        }
    });
}

/// The linked files. Starters never change.
fn paths(s: &Ink) -> Vec<PathBuf> {
    let folder = folder(s);
    let links = s.full().design.libraries.values();
    links
        .filter(|link| !link.source.starts_with(SCHEME))
        .filter_map(|link| locate(&link.source, folder.as_deref()).ok())
        .collect()
}

fn stamps(paths: &[PathBuf]) -> Vec<Option<(SystemTime, u64)>> {
    let stamp = |path: &PathBuf| {
        let metadata = std::fs::metadata(path).ok()?;
        Some((metadata.modified().ok()?, metadata.len()))
    };
    paths.iter().map(stamp).collect()
}

/// Rewrites relative links when the design is saved in another folder.
pub(super) fn follow_folder(s: &mut Ink) {
    let Some(now) = folder(s) else { return };
    let tab = s.tab_id;
    let before = match s.ext.design.folders.get(&tab) {
        Some(before) if *before == now => return,
        before => before.cloned(),
    };
    s.ext.design.folders.insert(tab, now.clone());
    let Some(before) = before else { return };
    let mut links = serde_json::Map::new();
    for (id, link) in &s.full().design.libraries {
        let moves = !link.source.starts_with(SCHEME) && Path::new(&link.source).is_relative();
        if let Some(path) = locate(&link.source, Some(&before)).ok().filter(|_| moves) {
            let source = relative(&plain(&path), Some(&now));
            links.insert(
                id.clone(),
                json!(LibraryLink {
                    source,
                    ..link.clone()
                }),
            );
        }
    }
    if !links.is_empty() {
        let change = json!({ "libraries": links });
        run(s, "Update library links", |_| {
            Ok(vec![Command::DocumentScope, set_design(change)])
        });
    }
}

/// A path without its `..` parts, which `relative` compares by name.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// Looks for changes in every linked library without applying them.
pub fn check(s: &mut Ink) {
    let (doc, folder, tab) = (s.full().clone(), folder(s), s.tab_id);
    s.ext.design.checked = Some((tab, copies(&doc)));
    s.ext.design.compared = s.revision();
    if doc.design.libraries.is_empty() || s.ext.design.busy {
        return;
    }
    s.ext.design.busy = true;
    let (paths, seen) = (paths(s), s.ext.design.watch.seen.clone());
    s.link.run(
        move || {
            // Before reading, so a save in between is noticed later.
            if let Ok(mut seen) = seen.lock() {
                *seen = stamps(&paths);
            }
            doc.design
                .libraries
                .iter()
                .map(|(id, link)| {
                    let plan = read(&link.source, folder.as_deref())
                        .and_then(|from| library::plan(&doc, id, &link.name, &link.source, &from));
                    let found = match plan {
                        Ok(plan) if plan.is_empty() => Found::Same,
                        Ok(plan) => Found::Changed(parts(&plan), plan.lost),
                        Err(error) => Found::Failed(error),
                    };
                    (id.clone(), found)
                })
                .collect()
        },
        move |s, found, _| {
            if s.ext.design.tab == tab {
                s.ext.design.libraries = found;
                s.ext.design.busy = false;
            }
        },
    );
}

// Linking and refreshing

pub fn link_library(s: &mut Ink, tx: &mut Tx) {
    let tab = s.tab_id;
    let options = FileDialogOptions {
        title: t("Link a design as a library").into(),
        filters: vec![(t("Ink designs").into(), vec!["ink".into()])],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, move |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            tabs::with(s, tab, |s| {
                let source = relative(&path, folder(s).as_deref());
                fetch(s, vec![(None, name, source)]);
            });
        }
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

/// Points a link at the file's new place, for a library that was moved or renamed.
fn find_again(s: &mut Ink, id: String, tx: &mut Tx) {
    let tab = s.tab_id;
    let options = FileDialogOptions {
        title: t("Find the library").into(),
        filters: vec![(t("Ink designs").into(), vec!["ink".into()])],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, move |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => {
            tabs::with(s, tab, |s| {
                let source = relative(&path, folder(s).as_deref());
                let Some(link) = s.full().design.libraries.get(&id) else {
                    return;
                };
                let name = link.name.clone();
                fetch(s, vec![(Some(id), name, source)]);
            });
        }
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

fn link_starter(s: &mut Ink, starter: starters::Starter) {
    let source = format!("{SCHEME}{}", starter.key);
    fetch(s, vec![(None, starter.name.into(), source)]);
}

pub fn refresh_libraries(s: &mut Ink, _: &mut Tx) {
    let links = &s.full().design.libraries;
    let all = links
        .iter()
        .map(|(id, link)| (Some(id.clone()), link.name.clone(), link.source.clone()))
        .collect::<Vec<_>>();
    if all.is_empty() {
        return s.say(t("This design has no linked libraries"), "");
    }
    fetch(s, all);
}

fn refresh(s: &mut Ink, id: &str) {
    if let Some(link) = s.full().design.libraries.get(id) {
        let wanted = (Some(id.to_owned()), link.name.clone(), link.source.clone());
        fetch(s, vec![wanted]);
    }
}

/// Reads libraries off the UI thread and applies them to the tab that asked.
fn fetch(s: &mut Ink, wanted: Vec<(Option<String>, String, String)>) {
    let (folder, tab) = (folder(s), s.tab_id);
    s.link.run(
        move || {
            wanted
                .into_iter()
                .map(|(id, name, source)| {
                    let document = read(&source, folder.as_deref());
                    (id, name, source, document)
                })
                .collect::<Vec<_>>()
        },
        move |s, read, _| {
            tabs::with(s, tab, |s| {
                let (mut told, mut lost, mut failed) = (vec![], vec![], vec![]);
                let linked = read.iter().all(|(id, ..)| id.is_none());
                for (id, name, source, document) in read {
                    let plan = document
                        .and_then(|document| take(s, id.as_deref(), &name, &source, &document));
                    match plan {
                        Ok(plan) => {
                            told.push(summary(&name, &plan, id.is_none()));
                            lost.extend(plan.lost);
                        }
                        Err(error) => {
                            if let Some(id) = id.filter(|_| !tabs::is_background(s)) {
                                let found = Found::Failed(error.clone());
                                s.ext.design.libraries.insert(id, found);
                            }
                            failed.push((name, error));
                        }
                    }
                }
                // The others are still loaded when one is missing.
                if let Some((name, error)) = failed.into_iter().next() {
                    let title = tf("{0} couldn’t be loaded", &[&name]);
                    return s.fail(title, [vec![error], told].concat().join(" · "));
                }
                if !lost.is_empty() {
                    told.push(tf("Changes were lost on {0}", &[&some(&lost)]));
                }
                let title = if linked {
                    t("Library linked")
                } else {
                    t("Libraries are up to date")
                };
                s.say(title, told.join(" · "));
            });
        },
    );
}

/// The first few names, and how many more there are.
fn some(names: &[String]) -> String {
    let shown = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    match names.len() {
        0..=3 => shown,
        all => tf("{0} and {1} more", &[&shown, &(all - 3).to_string()]),
    }
}

fn summary(name: &str, plan: &LibraryPlan, new: bool) -> String {
    if plan.is_empty() {
        return tf("{0}: no changes", &[name]);
    }
    if new {
        let added = tn(plan.added.len(), "{0} component", "{0} components");
        return tf("{0}: {1} added", &[name, &added]);
    }
    format!("{name}: {}", parts(plan))
}

/// What a refresh does, in a few words.
fn parts(plan: &LibraryPlan) -> String {
    let mut parts = vec![];
    for (list, words) in [
        (&plan.added, "{0} added"),
        (&plan.updated, "{0} changed"),
        (&plan.removed, "{0} removed"),
        (&plan.retired, "{0} kept because you use them"),
    ] {
        if !list.is_empty() {
            parts.push(tf(words, &[&list.len().to_string()]));
        }
    }
    if parts.is_empty() {
        parts.push(t("variables and themes changed").into());
    }
    parts.join(", ")
}

fn take(
    s: &mut Ink,
    id: Option<&str>,
    name: &str,
    source: &str,
    from: &Document,
) -> Result<LibraryPlan, String> {
    if !s.finish_drafts() {
        return Err(t("Finish the edit in progress first").into());
    }
    let doc: Arc<Document> = s.full().clone();
    // Linking the same design again refreshes it instead of adding a second copy.
    let known = doc
        .design
        .libraries
        .iter()
        .find(|(_, link)| link.document == from.id)
        .map(|(id, _)| id.clone());
    let old = id.and_then(|id| doc.design.libraries.get(id));
    if let Some(old) = old.filter(|old| old.document != from.id && old.source != source) {
        // Another file with none of the same components would replace the library, not move it.
        let shared = |id: &String| from.nodes.get(id).is_some_and(|node| node.component);
        if !old.components.is_empty() && !old.components.values().any(shared) {
            return Err(t("That design has none of this library’s components").into());
        }
    }
    let label = if old.is_some() || known.is_some() {
        "Refresh {0}"
    } else {
        "Link {0}"
    };
    let id = id
        .map(str::to_owned)
        .or(known)
        .unwrap_or_else(|| library::link_id(&doc, name));
    let plan = library::plan(&doc, &id, name, source, from)?;
    if !plan.is_empty() {
        // New components land on the library's page, which may not be the one on screen.
        let page = if doc.has_page(&plan.page) {
            plan.page.clone()
        } else {
            s.page_id.clone()
        };
        let batch = Batch {
            author: HUMAN.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            base_revision: doc.revision,
            label: tf(label, &[name]),
            commands: plan.commands.clone(),
        };
        s.owner
            .apply_on(&page, batch)
            .map_err(|failure| failure.message)?;
    }
    // The panel shows the tab in front, which may be another one by now.
    if !tabs::is_background(s) {
        let now = copies(&s.owner.snapshot().document);
        let state = &mut s.ext.design;
        state.libraries.insert(id, Found::Same);
        if let Some((_, seen)) = &mut state.checked {
            *seen = now;
        }
    }
    Ok(plan)
}

/// Opens the design a component came from and shows the original.
pub fn open_source(s: &mut Ink, component: &str) {
    let full = s.full().clone();
    let Some((_, link)) = full.library_of(component) else {
        return;
    };
    let Some(original) = link.components.get(component).cloned() else {
        return;
    };
    let (from, selected) = (s.tab_id, s.single().map(str::to_owned));
    let arrive = move |s: &mut Ink| {
        if !s.reveal_layer(&original) {
            s.fail(t("The original component is no longer there"), "");
        } else if let Some(id) = selected {
            remember(s, from, id);
        }
    };
    if let Some(key) = link.source.strip_prefix(SCHEME) {
        return open_starter(s, key, &link.name, arrive);
    }
    let place = locate(&link.source, folder(s).as_deref())
        .and_then(|path| Place::file(&path).map_err(|error| format!("{error:#}")));
    match place {
        Ok(place) => {
            let open = tabs::places(s).into_iter().find(|(_, open)| *open == place);
            if let Some((tab, _)) = open {
                if tabs::activate(s, tab) {
                    arrive(s);
                }
            } else {
                files::open_place(s, place, move |s, tab| {
                    if s.tab_id == tab {
                        arrive(s);
                    }
                });
            }
        }
        Err(error) => s.fail(t("The library couldn’t be opened"), error),
    }
}

/// Only arrange the editable copy. The starter used to compare library revisions stays unchanged.
fn arrange_starter(document: &mut Document) {
    let scene = ink_scene::resolve(document);
    let Some(overview) = scene.get(OVERVIEW) else {
        return;
    };
    let gap = 48.;
    let top = overview.bounds.y;
    let mut x = overview.reach.x + overview.reach.width + gap;
    let mut y = top;
    let mut column_width = 0_f32;
    for id in &document.roots {
        let Some(node) = document.nodes.get_mut(id).filter(|n| n.component) else {
            continue;
        };
        let Some(item) = scene.get(id) else { continue };
        let bounds = item.reach;
        if y > top && y + bounds.height > top + overview.bounds.height.max(480.) {
            x += column_width + gap;
            y = top;
            column_width = 0.;
        }
        node.x += x - bounds.x;
        node.y += y - bounds.y;
        y += bounds.height + gap;
        column_width = column_width.max(bounds.width);
    }
}

/// Shows a starter's own design, in the tab that has it or as a new draft.
fn open_starter(
    s: &mut Ink,
    key: &str,
    name: &str,
    arrive: impl FnOnce(&mut Ink) + Send + 'static,
) {
    let Some(mut document) = starters::document(key) else {
        return s.fail(t("The library couldn’t be opened"), name);
    };
    for (tab, _) in tabs::places(s) {
        if tabs::with(s, tab, |s| s.full().id == document.id) == Some(true) {
            if tabs::activate(s, tab) {
                arrive(s);
            }
            return;
        }
    }
    let shelf = s.library.clone();
    files::bring_in(
        s,
        document.name.clone(),
        Some(format!("{SCHEME}{key}")),
        t("The library couldn’t be opened").to_owned(),
        move || {
            arrange_starter(&mut document);
            let owner = match shelf {
                Ok(library) => library.create(document),
                Err(_) => Owner::new(document),
            };
            let owner = owner.map_err(|error| format!("{error:#}"))?;
            let notes = vec![];
            Ok(files::Found::New(files::Loaded { owner, notes }))
        },
        move |s, tab| {
            if s.tab_id == tab {
                arrive(s);
            }
        },
    );
}

fn open_file(s: &mut Ink, link: &LibraryLink) {
    match locate(&link.source, folder(s).as_deref()) {
        Ok(path) => files::open_path(s, path),
        Err(error) => s.fail(t("The library couldn’t be opened"), error),
    }
}

// View

fn linked(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let links = &s.full().design.libraries;
    let mut trailing = vec![];
    if !links.is_empty() {
        trailing.push(mini(
            "refresh-libraries".into(),
            &REFRESH,
            t("Refresh every library"),
            refresh_libraries,
        ));
    }
    trailing.push(mini(
        "link-library".into(),
        &icons::PLUS,
        t("Link a design as a library"),
        link_library,
    ));
    let mut body = vec![];
    if links.is_empty() {
        body.push(note(t(
            "Link another Ink design to use its components and variables here.",
        )));
        body.push(button("link-first", t("Link library…"), link_library));
    }
    for (id, link) in links {
        let (status, color) = match s.ext.design.libraries.get(id) {
            Some(Found::Changed(what, _)) => (tf("To load: {0}", &[what]), ink().live),
            Some(Found::Failed(error)) => (error.clone(), k.c.text_base),
            _ => (
                tn(link.components.len(), "{0} component", "{0} components"),
                k.c.text_muted,
            ),
        };
        let more = library_menu(s, layer, id, link);
        let fresh = id.clone();
        body.push(
            row()
                .key(format!("library/{id}"))
                .gap(4.)
                .items_center()
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .child(
                            text(link.name.as_str())
                                .font(k.ty.ui)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .child(text(status).font(k.ty.small).color(color).wrap()),
                )
                .child(mini(
                    format!("refresh/{id}"),
                    &REFRESH,
                    t("Refresh"),
                    move |s, _| refresh(s, &fresh),
                ))
                .child(more),
        );
        if let Some(Found::Changed(_, lost)) = s.ext.design.libraries.get(id)
            && !lost.is_empty()
        {
            body.push(note(tf(
                "Refreshing can’t keep your changes on {0}",
                &[&some(lost)],
            )));
        }
    }
    let issues = s.full().design_issues();
    if !issues.is_empty() {
        body.push(note(tn(
            issues.len(),
            "{0} link needs attention",
            "{0} links need attention",
        )));
        for issue in issues.into_iter().take(8) {
            let id = issue.id;
            let there = s.full().nodes.contains_key(&id);
            let name = s.full().nodes.get(&id).map_or(&id, |node| &node.name);
            let message = format!("{name} · {}", issue.message);
            let line = row()
                .key(format!("issue/{id}/{}", issue.message))
                .gap(6.)
                .items_center()
                .child(note(message).grow(1.).min_w(0.));
            body.push(if there {
                line.child(mini(
                    format!("issue-go/{id}"),
                    &super::SOURCE,
                    t("Show layer"),
                    move |s, _| {
                        s.reveal_layer(&id);
                    },
                ))
            } else {
                line
            });
        }
    }
    section("Libraries", trailing, body)
}

fn library_menu(s: &Ink, layer: &mut Vec<El>, id: &str, link: &LibraryLink) -> El {
    menu(
        s,
        layer,
        format!("library-menu/{id}"),
        t("Library options"),
        small(&MORE, t("Library options")),
        |mut menu| {
            let page = link.page.clone();
            menu = menu.item(item(t("Show its components"), move |s, _| {
                s.show_page(&page);
            }));
            if !link.source.starts_with(SCHEME) {
                let link = link.clone();
                menu = menu.item(item(t("Open the library"), move |s, _| {
                    open_file(s, &link);
                }));
                let id = id.to_owned();
                menu = menu.item(item(t("Find the file again…"), move |s, tx| {
                    find_again(s, id.clone(), tx);
                }));
            }
            let id = id.to_owned();
            menu.separator().item(
                item(t("Unlink, and keep the components"), move |s, _| {
                    if run(s, "Unlink library", |doc| library::unlink(doc, &id)) {
                        s.ext.design.libraries.remove(&id);
                    }
                })
                .danger(true),
            )
        },
    )
}

fn starter_list(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.design;
    let toggle = Switch::new(state.dark)
        .label(t("Dark"))
        .on_toggle(|s: &mut Ink| s.ext.design.dark = !s.ext.design.dark)
        .build(k);
    let cards = starters::ALL.into_iter().map(|starter| {
        let source = format!("{SCHEME}{}", starter.key);
        let added = s
            .full()
            .design
            .libraries
            .values()
            .any(|link| link.source == source);
        let picture = el()
            .w_full()
            .h(PREVIEW[1])
            .radius(k.radius.sm)
            .fill(ink().field);
        let picture = match state.previews.get(&(starter.key, state.dark)) {
            Some(pixels) => picture.pixels_fit(pixels, SurfaceFit::Fit),
            None => picture,
        };
        let action = if added {
            note(t("Added to this design"))
        } else {
            button(
                &format!("add-starter/{}", starter.key),
                t("Add to this design"),
                move |s, _| link_starter(s, starter),
            )
        };
        col()
            .key(format!("starter/{}", starter.key))
            .gap(6.)
            .pb(8.)
            .child(picture)
            .child(text(starter.name).font(k.ty.ui_medium).color(k.c.text_base))
            .child(note(t(starter.summary)))
            .child(action)
    });
    section("Starters", vec![toggle], cards.collect())
}

/// Draws every starter in light and dark, once.
pub fn draw_previews(s: &mut Ink, display: f32) {
    if std::mem::replace(&mut s.ext.design.drawn, true) {
        return;
    }
    s.link.run(
        move || {
            starters::ALL
                .iter()
                .flat_map(|starter| [(starter.key, false), (starter.key, true)])
                .filter_map(|(key, dark)| Some(((key, dark), draw(key, dark, display)?)))
                .collect::<Vec<_>>()
        },
        |s, pictures, _| {
            for (key, picture) in pictures {
                let pixels = Pixels::from_shared(picture.width, picture.height, picture.rgba);
                s.ext.design.previews.insert(key, pixels);
            }
        },
    );
}

fn draw(key: &str, dark: bool, display: f32) -> Option<Picture> {
    let mode = if dark { "dark" } else { "light" };
    let theme = Theme::from([("mode".into(), mode.into())]);
    let document = starters::overview(key, &theme)?;
    let scene = ink_scene::resolve(&document);
    let slide = Slide::new(&scene, OVERVIEW).ok()?;
    let scale = (PREVIEW[0] / slide.width).min(PREVIEW[1] / slide.height) * display;
    slide.picture(&document, scale).ok()
}
