//! Explicit repository tooling. A document can never opt itself into writing code.

use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use anyhow::{Context, Result, bail, ensure};
use ink_model::{Batch, Variable, design::library};
use ink_owner::{
    Owner, links,
    token_sync::{self, Action, Conflicts},
};
use uuid::Uuid;

const LIBRARY: &str = "Ink UI.ink";

// Owner normalizes project paths on open. Keep filesystem work out of the row builder.
static SYNC_FOLDER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let path = std::env::var_os("INK_UI_SYNC_DIR").filter(|p| !p.is_empty())?;
    Path::new(&path).canonicalize().ok()
});

pub enum Token<'a> {
    Input,
    Computed(&'a str),
}

pub fn token<'a>(owner: &Owner, name: &'a str, variable: &'a Variable) -> Option<Token<'a>> {
    let folder = SYNC_FOLDER.as_ref()?;
    if owner.path()? != folder.join(LIBRARY) {
        return None;
    }
    let id = variable.origin.as_deref().unwrap_or(name);
    match id.split_once('/')?.0 {
        "input" => Some(Token::Input),
        "editor" | "menu" | "tabs" | "ink"
            if variable.description.starts_with("Computed from ") =>
        {
            Some(Token::Computed(id))
        }
        _ => None,
    }
}

pub fn input_for(id: &str, mode: &str) -> Option<String> {
    let (context, role) = id.split_once('/')?;
    if mode == "wet" {
        let input = match (context, role) {
            (_, "color/border_focus" | "color/border_active") | ("ink", "guide" | "tip") => "line",
            ("ink", "selection_fill" | "measure") => "edge",
            ("ink", "row") | (_, "color/layer_04" | "color/pressed") => "chosen",
            (_, "color/layer_03" | "color/border_strong") => "track",
            (_, "color/text_faint") => "dim",
            (_, "color/danger/fg" | "color/danger/icon" | "color/danger/border") => "error",
            ("menu", "color/hover") => "blue",
            ("menu", "metrics/popup_row/height") => "menu_row",
            ("menu", "metrics/menu/padding") => "menu_padding",
            ("ink", "field") => return Some("input/standard/dark/bar".into()),
            ("ink", "field_hover") => return Some("input/standard/dark/secondary".into()),
            (_, "color/layer_02" | "color/bg_button_neutral") => {
                return Some("input/standard/dark/edge".into());
            }
            (_, "type/body/size") | ("ink", "type/reading/size") => "type/reading/size",
            (_, "type/body_medium/size") | ("ink", "type/title/size" | "type/panel_title/size") => {
                "type/title/size"
            }
            ("ink", "type/display/size") => "type/display/size",
            _ => return input_for(id, "dark"),
        };
        return Some(format!("input/wet/{input}"));
    }
    let blume = mode == "blume";
    if matches!(mode, "dark" | "light") {
        let input = match (context, role) {
            (_, "color/bg_accent" | "color/bg_contrast") => "action",
            (_, "color/bg_base") => "panel",
            (_, "color/text_base") | ("ink", "on_row" | "paper" | "tip" | "live") => "main",
            (_, "color/text_muted") | ("ink", "frame_label") => "second",
            (_, "color/text_faint") => "dim",
            (_, "color/layer_01") => "bar",
            (_, "color/layer_02") => "chip",
            (_, "color/layer_03") => "track",
            (_, "color/border_base") => "line",
            ("ink", "selection" | "guide" | "measure" | "component") => "selection",
            (
                "ink",
                "canvas" | "field" | "row" | "glass" | "ask" | "cell" | "tick" | "field_hover"
                | "secondary_hover" | "secondary_pressed",
            ) => role,
            ("ink", "text_off") => "off",
            ("ink", "dot" | "hatch") => "grid",
            _ => "",
        };
        if !input.is_empty() {
            return Some(format!("input/standard/{mode}/{input}"));
        }
    }
    Some(match (context, role) {
        ("menu", "radius/md") => "input/menu/radius".into(),
        (_, "color/bg_accent") if blume => "input/dark/accent".into(),
        (_, "color/bg_accent") => format!("input/{mode}/accent"),
        (_, "color/bg_base") if blume => "input/dark/sidebar".into(),
        (_, "color/bg_base") => format!("input/{mode}/bg"),
        (_, "color/text_base") if blume => "input/dark/text".into(),
        (_, "color/text_base") => format!("input/{mode}/fg"),
        (_, role) if role.starts_with("radius/") || role.starts_with("type/") => {
            format!("input/{role}")
        }
        ("ink", "canvas") if blume => "input/dark/canvas".into(),
        ("ink", "selection" | "row" | "on_row") if blume => "input/dark/accent".into(),
        ("ink", "dot" | "field" | "frame_label" | "measure") if blume => return None,
        ("ink", role) => format!(
            "input/ink/{}/{role}",
            if mode == "light" { "light" } else { "dark" }
        ),
        _ => return None,
    })
}

#[derive(Debug)]
pub struct SyncFailed;

impl std::fmt::Display for SyncFailed {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Ink saved your design. Design token sync needs attention")
    }
}

fn sync(folder: &Path, action: Action<'_>) -> Result<()> {
    let changes = token_sync::run(
        action,
        &folder.join("ink-ui.tokens.json"),
        &folder.join("ink-ui.sync.json"),
        crate::theme::design_variables,
    )?;
    for change in &changes {
        println!("{change}");
    }
    println!("{} sync changes", changes.len());
    Ok(())
}

fn opted_in(owner: &Owner) -> Result<Option<PathBuf>> {
    if let Some(folder) = SYNC_FOLDER.as_ref()
        && let Some(path) = owner.path()
        && path.file_name().is_some_and(|name| name == LIBRARY)
        && !path.is_symlink()
        && path.canonicalize()? == folder.join(LIBRARY)
    {
        return Ok(Some(folder.clone()));
    }
    Ok(None)
}

pub fn save(owner: &Owner, upgrade: Option<u64>) -> Result<()> {
    if let Some(revision) = upgrade {
        owner.save_as_v2(revision)?;
    } else {
        owner.save()?;
    }
    if let Some(folder) = opted_in(owner)? {
        sync(&folder, Action::Sync(owner)).context(SyncFailed)?;
    }
    Ok(())
}

pub fn resolve(owner: &Owner, conflicts: &Conflicts, keep_ink: &BTreeSet<String>) -> Result<()> {
    let folder = opted_in(owner)?.context("Open the opted-in Ink UI library again")?;
    ensure!(
        !owner.dirty(),
        "Save your Ink changes and review the new conflicts"
    );
    sync(&folder, Action::Resolve(owner, conflicts, keep_ink))
}

pub fn command(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let action = args.next().context("Expected check, sync, init or link")?;
    let dir = args.next().context("Expected the design folder")?;
    let folder = Path::new(&dir).canonicalize()?;
    let path = folder.join(LIBRARY);
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Expected a local {}",
        path.display()
    );
    if action == "link" {
        let target = args.next().context("Choose a feature document")?;
        ensure!(args.next().is_none(), "Expected one feature document");
        return link(&path, Path::new(&target));
    }
    ensure!(args.next().is_none(), "Unexpected extra arguments");
    match action.to_str() {
        Some("check") => {
            let from = links::read_file(&path).map_err(anyhow::Error::msg)?;
            from.document.validate().map_err(anyhow::Error::msg)?;
            sync(&folder, Action::Check(&from.document))
        }
        Some("sync") => sync(&folder, Action::Sync(&Owner::open(&path)?)),
        Some("init") => sync(&folder, Action::Initialize(&Owner::open(&path)?)),
        _ => bail!("Expected check, sync, init or link"),
    }
}

fn link(path: &Path, target: &Path) -> Result<()> {
    let library = links::read_file(path).map_err(anyhow::Error::msg)?;
    let owner = Owner::open(target)?;
    let snapshot = owner.snapshot();
    let doc = &snapshot.document;
    let source = links::relative_link(
        &target
            .canonicalize()?
            .parent()
            .context("Missing design folder")?,
        path,
    )
    .context("Keep both documents on the same drive")?;
    let id = doc
        .design
        .libraries
        .iter()
        .find(|(_, l)| l.document == library.document.id)
        .map_or("ui", |(key, _)| key.as_str());
    ensure!(
        doc.design
            .libraries
            .get(id)
            .is_none_or(|l| l.document == library.document.id),
        "A different UI library is already linked"
    );
    let plan =
        library::plan(doc, id, "Ink UI", &source, &library.document).map_err(anyhow::Error::msg)?;
    if plan.is_empty() {
        println!("Ink UI is up to date");
        return Ok(());
    }
    ensure!(
        plan.lost.is_empty()
            && !plan
                .review
                .iter()
                .any(|entry| entry.action == library::LibraryAction::Conflict),
        "Review conflicting changes or lost overrides in Ink before refreshing"
    );
    let page = if doc.has_page(&plan.page) {
        &plan.page
    } else {
        &doc.pages[0].id
    };
    owner.apply_on(
        page,
        Batch {
            author: "design-sync".into(),
            request_id: Uuid::new_v4().to_string(),
            base_revision: doc.revision,
            label: "Link Ink UI".into(),
            commands: plan.commands,
        },
    )?;
    ensure!(
        links::read_file(path).map_err(anyhow::Error::msg)?.version == library.version,
        "Ink UI changed while linking. Retry"
    );
    owner.save()?;
    println!("Linked {source} as {id}");
    Ok(())
}
