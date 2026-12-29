//! Library files the user lets agents read, and the edits that load them into a document.
//!
//! Agents name a file by the id it got when the user allowed it. They never give or get a path, and
//! only the open document changes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ink_model::design::library::{self, Choices, LibraryAction, LibraryChange, LibraryPlan};
use ink_model::design::starters::{self, SCHEME};
use ink_model::{Batch, Change, Document, LibraryLink};
use ink_owner::Owner;
use ink_owner::links::{self, Found, Stamp};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::access::{Access, LibraryFile};
use crate::guard;
use crate::wire::Fault;

const MAX_LAYERS: usize = 20;
const MAX_NAMES: usize = 200;

/// Whose version of something stays where the document and its library differ.
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Document,
    Library,
}

type Sides = BTreeMap<String, Side>;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Review {
    library: Option<String>,
    file: Option<String>,
    choices: Sides,
    only: Vec<LibraryAction>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    base_revision: u64,
    request_id: String,
    #[serde(default)]
    label: String,
    action: Action,
    library: Option<String>,
    file: Option<String>,
    version: String,
    #[serde(default)]
    choices: Sides,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Link,
    Relink,
    Refresh,
}

fn folder(owner: &Owner) -> Option<PathBuf> {
    owner.path()?.parent().map(Path::to_path_buf)
}

/// The allowed file a link points at, if there is one.
fn allowed(files: &[LibraryFile], source: &str, folder: Option<&Path>) -> Option<LibraryFile> {
    if files.is_empty() || source.starts_with(SCHEME) {
        return None;
    }
    let path = links::resolve(&links::locate(source, folder).ok()?).ok()?;
    files.iter().find(|file| file.path == path).cloned()
}

/// Linked libraries, the files the user allowed and the starters.
pub fn list(owner: &Owner, access: &Access) -> Value {
    let document = owner.snapshot().document;
    let (files, folder) = (access.library_files(), folder(owner));
    let mut linked = BTreeMap::new();
    let libraries: Vec<_> = document
        .design
        .libraries
        .iter()
        .map(|(id, link)| {
            let file = allowed(&files, &link.source, folder.as_deref());
            let can = match &file {
                _ if link.source.starts_with(SCHEME) => "starter",
                Some(_) => "allowed",
                None => "not_allowed",
            };
            let file = file.map(|file| file.id);
            linked.extend(file.clone().map(|file| (file, id)));
            json!({
                "library": id,
                "name": link.name,
                "source": guard::source(&link.source),
                "refresh": can,
                "file": file,
                "page_id": link.page,
                "components": link.components.len(),
                "variables": link.variables.len(),
                "styles": link.styles.len(),
                "kept_after_removal": link.retired,
            })
        })
        .collect();
    let files: Vec<_> = files
        .iter()
        .map(|file| json!({ "file": file.id, "name": file.name, "library": linked.get(&file.id) }))
        .collect();
    let starters: Vec<_> = starters::ALL
        .iter()
        .map(|starter| json!({ "starter": starter.key, "name": starter.name, "summary": starter.summary }))
        .collect();
    json!({
        "document_id": document.id,
        "revision": document.revision,
        "libraries": libraries,
        "files": files,
        "starters": starters,
    })
}

/// A library read for one request.
struct Loaded {
    link: String,
    name: String,
    source: String,
    /// The allowed file it came from and how that looked before it was read. Starters have none.
    file: Option<(LibraryFile, Option<Stamp>)>,
    found: Found,
}

fn not_allowed(what: &str) -> Fault {
    Fault::new(
        "not_allowed",
        format!(
            "the user has not allowed agents to read {what}; ask them to add the file under Agent permissions in Ink, or with --allow-library for ink-host"
        ),
    )
}

/// Reads the library a request is about.
fn load(
    owner: &Owner,
    access: &Access,
    document: &Document,
    library: Option<&str>,
    file: Option<&str>,
) -> Result<Loaded, Fault> {
    let folder = folder(owner);
    let link = match library {
        Some(id) => Some(document.design.libraries.get(id).ok_or_else(|| {
            let known: Vec<_> = document.design.libraries.keys().collect();
            Fault::new(
                "not_found",
                format!("there is no library '{id}'; this document has {known:?}"),
            )
        })?),
        None => None,
    };
    let starter = link.and_then(|link| link.source.strip_prefix(SCHEME));
    let file = match (file, link) {
        (Some(_), _) if starter.is_some() => {
            return Err(Fault::invalid(
                "a starter comes with Ink, so it cannot be pointed at a file",
            ));
        }
        (Some(file), _) => access.library_file(file).ok_or_else(|| {
            not_allowed(&format!("'{file}', which is not an id from list_libraries"))
        })?,
        (None, Some(link)) => match starter {
            Some(key) => {
                let found = links::starter(key)
                    .ok_or_else(|| Fault::new("not_found", format!("there is no starter {key}")))?;
                return Ok(Loaded {
                    link: library.unwrap_or_default().into(),
                    name: link.name.clone(),
                    source: link.source.clone(),
                    file: None,
                    found,
                });
            }
            None => allowed(&access.library_files(), &link.source, folder.as_deref())
                .ok_or_else(|| not_allowed(&format!("the file of library '{}'", link.name)))?,
        },
        (None, None) => return Err(Fault::invalid("give library, file or both")),
    };

    let (stamp, found) = read(&file)?;
    // The user may have changed their mind while it was read.
    if access.library_file(&file.id).is_none() {
        return Err(not_allowed(&format!("'{}' any more", file.name)));
    }
    let mut source = links::source(&file.path, folder.as_deref());
    let mut name = link.map_or_else(|| stem(&file.path), |link| link.name.clone());
    let id = library::link_for(document, library, &name, &source, &found.document)
        .map_err(|error| Fault::new("rejected", error))?;
    if let Some(known) = document.design.libraries.get(&id) {
        name.clone_from(&known.name);
        // The same file can be written in more than one way, which is not a change.
        if points_at(known, &file, folder.as_deref()) {
            source.clone_from(&known.source);
        }
    }
    Ok(Loaded {
        link: id,
        name,
        source,
        file: Some((file, stamp)),
        found,
    })
}

fn points_at(link: &LibraryLink, file: &LibraryFile, folder: Option<&Path>) -> bool {
    allowed(std::slice::from_ref(file), &link.source, folder).is_some()
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn read(file: &LibraryFile) -> Result<(Option<Stamp>, Found), Fault> {
    let unavailable = || {
        Fault::new(
            "unavailable",
            format!(
                "'{}' has moved, is damaged or is no longer available; ask the user to check the file",
                file.name
            ),
        )
    };
    // A file swapped for a link since it was allowed is not the file the user chose.
    if file.path.canonicalize().ok().as_ref() != Some(&file.path) {
        return Err(unavailable());
    }
    let stamp = links::stamp(&file.path);
    let found = links::read_file(&file.path).map_err(|error| {
        // The details include where the file is, which agents must not see.
        eprintln!("ink-agent: could not read a library: {error}");
        unavailable()
    })?;
    Ok((stamp, found))
}

impl Loaded {
    fn plan(&self, document: &Document, choices: &Choices) -> Result<LibraryPlan, Fault> {
        library::plan_with(
            document,
            &self.link,
            &self.name,
            &self.source,
            &self.found.document,
            choices,
        )
        .map_err(|error| Fault::new("rejected", error))
    }
}

fn choices(sides: &Sides) -> Choices {
    let of = |side: Side| -> BTreeSet<String> {
        let chosen = sides.iter().filter(|(_, own)| **own == side);
        chosen.map(|(id, _)| id.clone()).collect()
    };
    Choices {
        keep: of(Side::Document),
        restore: of(Side::Library),
    }
}

/// Refuses choices about anything that does not have two versions.
fn check_choices(review: &[LibraryChange], sides: &Sides) -> Result<(), Fault> {
    let open = |id: &&String| {
        !review.iter().any(|change| {
            change.id == **id
                && matches!(
                    change.action,
                    LibraryAction::Conflict | LibraryAction::Edited
                )
        })
    };
    let unknown: Vec<_> = sides.keys().filter(open).collect();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(Fault::invalid(format!(
        "there is nothing to choose for {unknown:?}; choices are for the ids of conflict and edited changes in review_library"
    )))
}

fn undecided<'a>(review: &'a [LibraryChange], sides: &Sides) -> Vec<&'a String> {
    review
        .iter()
        .filter(|change| {
            change.action == LibraryAction::Conflict && !sides.contains_key(&change.id)
        })
        .map(|change| &change.id)
        .collect()
}

/// What loading a library would do. Changes nothing.
pub fn review(owner: &Owner, access: &Access, params: &Review) -> Result<Value, Fault> {
    let document = owner.snapshot().document;
    let loaded = load(
        owner,
        access,
        &document,
        params.library.as_deref(),
        params.file.as_deref(),
    )?;
    let known = document.design.libraries.get(&loaded.link);
    let plan = loaded.plan(&document, &choices(&params.choices))?;
    check_choices(&plan.review, &params.choices)?;

    let mut counts: BTreeMap<LibraryAction, usize> = BTreeMap::new();
    for change in &plan.review {
        *counts.entry(change.action).or_default() += 1;
    }
    let counts: Map<String, Value> = counts
        .into_iter()
        .map(|(action, count)| {
            (
                json!(action).as_str().unwrap_or_default().to_owned(),
                json!(count),
            )
        })
        .collect();
    let limit = params.limit.unwrap_or(100).clamp(1, 1000);
    let wanted: Vec<_> = plan
        .review
        .iter()
        .filter(|change| params.only.is_empty() || params.only.contains(&change.action))
        .collect();
    let mut result = json!({
        "document_id": document.id,
        "revision": document.revision,
        "library": loaded.link,
        "name": loaded.name,
        "linked": known.is_some(),
        "version": loaded.found.version,
        "up_to_date": plan.is_empty(),
        "counts": counts,
        "needs_choice": undecided(&plan.review, &params.choices),
        "changes": wanted.iter().take(limit).map(|change| describe(change)).collect::<Vec<_>>(),
        "truncated": wanted.len() > limit,
        "overrides_lost_on": plan.lost,
    });
    if let Some((file, _)) = &loaded.file {
        result["file"] = json!(file.id);
        if let Some(known) = known {
            result["same_file"] = json!(points_at(known, file, folder(owner).as_deref()));
        }
    }
    if known.is_none() {
        let system = &loaded.found.document.design;
        result["adds"] = json!({
            "components": some(plan.added.iter()),
            "variables": some(system.variables.keys()),
            "styles": some(system.styles.keys()),
            "themes": system.themes,
        });
    }
    Ok(result)
}

fn some<'a>(names: impl ExactSizeIterator<Item = &'a String>) -> Value {
    json!({ "count": names.len(), "names": names.take(MAX_NAMES).collect::<Vec<_>>() })
}

fn describe(change: &LibraryChange) -> Value {
    let mut shown = json!(change);
    if change.layers.len() > MAX_LAYERS {
        shown["layers"] = json!(&change.layers[..MAX_LAYERS]);
        shown["layer_count"] = json!(change.layers.len());
    }
    shown
}

/// Links, relinks or refreshes a library as one undo step.
pub fn update(
    owner: &Owner,
    access: &Access,
    session: &str,
    params: Update,
) -> Result<(Change, Map<String, Value>), Fault> {
    let (library, file) = (params.library.as_deref(), params.file.as_deref());
    match (params.action, library, file) {
        (Action::Link, None, Some(_))
        | (Action::Relink, Some(_), Some(_))
        | (Action::Refresh, Some(_), None) => {}
        _ => {
            return Err(Fault::invalid(
                "link takes file, refresh takes library, and relink takes both",
            ));
        }
    }
    let document = owner.snapshot().document;
    let loaded = load(owner, access, &document, library, file)?;
    if loaded.found.version != params.version {
        return Err(Fault::new(
            "library_changed",
            "the library is not the version you reviewed; call review_library again and decide on what it shows",
        ));
    }
    if params.action == Action::Link
        && let Some(known) = document.design.libraries.get(&loaded.link)
    {
        return Err(Fault::new(
            "already_linked",
            format!(
                "this design is already linked as library '{}' ({}); refresh that, or relink it to use this file",
                loaded.link, known.name
            ),
        ));
    }
    let plan = loaded.plan(&document, &choices(&params.choices))?;
    check_choices(&plan.review, &params.choices)?;
    let open = undecided(&plan.review, &params.choices);
    if !open.is_empty() {
        return Err(Fault {
            details: Some(Box::new(json!({ "needs_choice": open }))),
            ..Fault::new(
                "needs_choice",
                "these changed both here and in the library; give each one in choices as document or library",
            )
        });
    }
    if plan.is_empty() {
        return Err(Fault::new("rejected", "this library is up to date"));
    }

    // Reading a large library takes a while, and the user or the file can change meanwhile.
    crate::access::check_document(owner)?;
    if let Some((file, stamp)) = &loaded.file {
        if access.library_file(&file.id).is_none() {
            return Err(not_allowed(&format!("'{}' any more", file.name)));
        }
        if links::stamp(&file.path) != *stamp {
            return Err(Fault::new(
                "library_changed",
                "the library was saved just now; call review_library again",
            ));
        }
    }
    let label = if params.label.is_empty() {
        let verb = match params.action {
            Action::Link => "Link",
            Action::Relink => "Relink",
            Action::Refresh => "Refresh",
        };
        format!("{verb} {}", loaded.name)
    } else {
        params.label
    };
    // Worked out on the newest document but committed on the caller's revision, so anything that
    // changed since the review is reported as a conflict.
    let change = owner.apply_on(
        &plan.page,
        Batch {
            author: session.into(),
            request_id: params.request_id,
            base_revision: params.base_revision,
            label,
            commands: plan.commands,
        },
    )?;
    let mut report = Map::new();
    report.insert(
        "library".into(),
        json!({
            "id": loaded.link,
            "page_id": plan.page,
            "added": plan.added,
            "updated": plan.updated,
            "removed": plan.removed,
            "kept_after_removal": plan.retired,
        }),
    );
    if !plan.lost.is_empty() {
        report.insert("overrides_lost_on".into(), json!(plan.lost));
    }
    Ok((change, report))
}
