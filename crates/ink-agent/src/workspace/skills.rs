//! Skills that come with Ink, skills in the harness's workspace and skills the user installed.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::wire::Fault;

/// Where harnesses keep project skills, relative to the workspace.
const PLACES: [&str; 5] = [
    ".agents/skills",
    ".claude/skills",
    ".codex/skills",
    ".github/skills",
    "skills",
];
/// The `ink-mcp` option that hides a skill that comes with Ink.
pub(super) const WITHOUT: &str = "--without-skill";
const MAX_SKILLS: usize = 500;
const MAX_FILE: u64 = 256 * 1024;
const MAX_FILES: usize = 100;
const MAX_DEPTH: usize = 4;

#[derive(Default)]
pub struct Skills {
    workspace: Option<PathBuf>,
    /// Folders of installed skills by the name that starts their IDs.
    installed: Vec<(String, PathBuf)>,
    /// Names of the skills that come with Ink and that the user turned off.
    off: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkillSource {
    Ink,
    Project,
    Personal,
}

/// A skill the user can start by name.
#[derive(Clone, Debug)]
pub struct SkillInfo {
    pub id: String,
    /// One word, unique in the list.
    pub name: String,
    pub description: String,
    pub source: SkillSource,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct List {
    query: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Read {
    skill: String,
    file: Option<String>,
    task: Option<String>,
}

struct Found {
    /// The folder relative to the workspace, or `PLACE:FOLDER` for an installed skill.
    id: String,
    name: String,
    description: String,
    /// Only other skills and agents start this one.
    hidden: bool,
    folder: PathBuf,
}

impl Found {
    fn read(id: String, folder: PathBuf) -> Option<Self> {
        let text = read_text(&inside(&folder, "SKILL.md")?).ok()?;
        let header = front_matter(&text);
        Some(Self {
            name: header.name.unwrap_or_else(|| folder_name(&id).into()),
            id,
            description: header.description.unwrap_or_default(),
            hidden: header.hidden,
            folder,
        })
    }

    /// Titles with spaces cannot be typed as one word, so those go by their folder.
    fn word(&self) -> &str {
        let word = |name: &str| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_:.".contains(c))
        };
        if word(&self.name) {
            &self.name
        } else {
            folder_name(&self.id)
        }
    }
}

fn folder_name(id: &str) -> &str {
    id.rsplit(['/', ':']).next().unwrap_or(id)
}

impl Skills {
    pub fn new(workspace: Option<&Path>, installed: Vec<(String, PathBuf)>) -> Result<Self> {
        let workspace = workspace
            .map(|path| {
                let found = path
                    .canonicalize()
                    .with_context(|| format!("workspace {} is not available", path.display()))?;
                ensure!(
                    found.is_dir(),
                    "workspace {} is not a folder",
                    path.display()
                );
                anyhow::Ok(found)
            })
            .transpose()?;
        for (name, folder) in &installed {
            ensure!(
                name != "ink" && !name.contains(['/', '\\', ':']),
                "choose another name for the skills in {}",
                folder.display()
            );
            ensure!(
                folder.is_dir(),
                "skills folder {} is not available",
                folder.display()
            );
        }
        Ok(Self {
            workspace,
            installed,
            off: Vec::new(),
        })
    }

    /// Hides skills that come with Ink, by name.
    pub fn without(mut self, names: Vec<String>) -> Self {
        self.off = names;
        self
    }

    fn included(&self) -> impl Iterator<Item = &'static ink_script::Skill> {
        ink_script::SKILLS
            .iter()
            .filter(|skill| !self.off.iter().any(|name| name == skill.name))
    }

    /// The `ink-mcp` options that give an adapter these skills. It refuses to start without a folder.
    pub fn args(&self) -> Vec<String> {
        let path = |dir: &Path| Some(dir.is_dir().then(|| dir.to_str())??.to_owned());
        let workspace = self
            .workspace
            .iter()
            .filter_map(|dir| Some(["--workspace".to_owned(), path(dir)?]));
        let installed = self.installed.iter().filter_map(|(name, dir)| {
            Some(["--skills".to_owned(), format!("{name}={}", path(dir)?)])
        });
        let off = self
            .off
            .iter()
            .map(|name| [WITHOUT.to_owned(), name.clone()]);
        workspace.chain(installed).chain(off).flatten().collect()
    }

    /// Every skill the user can start, with one entry per name. A project's own skill replaces an
    /// installed one, and either replaces a guide that comes with Ink.
    pub fn available(&self) -> Vec<SkillInfo> {
        let project = self.scan().into_iter().map(|f| (SkillSource::Project, f));
        let personal = self
            .scan_installed()
            .into_iter()
            .map(|f| (SkillSource::Personal, f));
        let mut names = HashSet::new();
        let mut skills: Vec<_> = project
            .chain(personal)
            .filter(|(_, found)| !found.hidden)
            .map(|(source, found)| SkillInfo {
                name: found.word().to_owned(),
                id: found.id,
                description: found.description,
                source,
            })
            .chain(self.included().map(|skill| SkillInfo {
                id: format!("ink:{}", skill.name),
                name: skill.name.into(),
                description: skill.description.into(),
                source: SkillSource::Ink,
            }))
            .filter(|skill| names.insert(skill.name.to_lowercase()))
            .collect();
        skills.sort_by_cached_key(|skill| (skill.source, skill.name.to_lowercase()));
        skills
    }

    /// The instructions of a skill without their header, and the names of its other files.
    pub fn instructions(&self, id: &str) -> Result<(String, Vec<String>)> {
        let page = self
            .open(id, "SKILL.md")
            .map_err(|fault| anyhow::anyhow!(fault.message))?;
        let files = page.files.into_iter().filter(|f| f != "SKILL.md").collect();
        Ok((split(&page.text).1.trim().to_owned(), files))
    }

    /// How to follow a skill that comes with Ink but was written for something else.
    pub fn note(&self, id: &str) -> Option<&'static str> {
        bundled(id)?.note
    }

    pub fn list(&self, params: List) -> Result<Value, Fault> {
        let query = params.query.unwrap_or_default().to_lowercase();
        let matches = |name: &str, description: &str| {
            query.split_whitespace().all(|word| {
                format!("{name} {description}")
                    .to_lowercase()
                    .contains(word)
            })
        };
        let mut skills: Vec<_> = self
            .included()
            .filter(|skill| matches(skill.name, skill.description))
            .map(|skill| {
                json!({
                    "id": format!("ink:{}", skill.name),
                    "name": skill.name,
                    "description": skill.description,
                    "from": "ink",
                })
            })
            .collect();
        let found = self.scan();
        let truncated = found.len() >= MAX_SKILLS;
        skills.extend(
            found
                .iter()
                .filter(|skill| matches(&skill.name, &skill.description))
                .map(|skill| {
                    json!({
                        "id": skill.id,
                        "name": skill.name,
                        "description": skill.description,
                        "from": "workspace",
                    })
                }),
        );
        let mut result = json!({ "skills": skills, "truncated": truncated });
        if self.workspace.is_none() {
            result["hint"] = json!(
                "No workspace folder was given, so only the skills that come with Ink are listed. The user can add --workspace DIR to the ink-mcp command."
            );
        }
        Ok(result)
    }

    pub fn read(&self, params: Read) -> Result<Value, Fault> {
        let file = params.file.as_deref().unwrap_or("SKILL.md");
        let page = self.open(&params.skill, file)?;
        let mut result = json!({
            "skill": params.skill,
            "from": page.from,
            "file": file,
            "text": page.text,
            "files": page.files,
        });
        if let Some(note) = self.note(&params.skill) {
            result["note"] = json!(note);
        }
        let tasks = bundled(&params.skill).map_or(&[][..], ink_script::Skill::tasks);
        let names: Vec<_> = tasks.iter().map(|(name, _)| *name).collect();
        if !names.is_empty() {
            result["tasks"] = json!(names);
        }
        if let Some(task) = &params.task {
            let files = tasks.iter().find(|(name, _)| name == task);
            let (_, files) = files.filter(|_| params.file.is_none()).ok_or_else(|| {
                Fault::invalid(if names.is_empty() {
                    "this skill has no tasks; open its files with file".to_owned()
                } else {
                    format!("give a task without file, one of: {}", names.join(", "))
                })
            })?;
            let guides = files.iter().map(|file| {
                let text = bundled(&params.skill).and_then(|skill| skill.file(file));
                json!({ "file": file, "text": text })
            });
            result["guides"] = guides.collect();
        }
        Ok(result)
    }

    fn open(&self, id: &str, file: &str) -> Result<Page, Fault> {
        let missing = || Fault::new("not_found", format!("there is no skill '{id}'"));
        let missing_file = || Fault::new("not_found", format!("the skill has no file '{file}'"));
        if id.starts_with("ink:") {
            let skill = bundled(id).ok_or_else(missing)?;
            if !self.included().any(|known| known.name == skill.name) {
                return Err(Fault::new(
                    "turned_off",
                    "The user turned this skill off in Settings → Agents. Work without it.",
                ));
            }
            let text = skill.file(file).ok_or_else(missing_file)?;
            return Ok(Page {
                from: "ink",
                text: text.into(),
                files: skill.files().into_iter().map(Into::into).collect(),
            });
        }
        let (from, folder) = match id.split_once(':') {
            Some((place, name)) => {
                let (_, root) = self
                    .installed
                    .iter()
                    .find(|(known, _)| known == place)
                    .ok_or_else(missing)?;
                ("installed", installed(root, name).ok_or_else(missing)?)
            }
            None => {
                let found = self.scan().into_iter().find(|skill| skill.id == id);
                ("workspace", found.ok_or_else(missing)?.folder)
            }
        };
        let path = inside(&folder, file).ok_or_else(missing_file)?;
        let text = read_text(&path)?;
        let mut files = Vec::new();
        collect(&folder, &folder, 0, &mut files);
        files.sort();
        Ok(Page { from, text, files })
    }

    fn scan_installed(&self) -> Vec<Found> {
        self.installed
            .iter()
            .flat_map(|(place, root)| {
                names(root).into_iter().filter_map(move |name| {
                    Found::read(format!("{place}:{name}"), installed(root, &name)?)
                })
            })
            .take(MAX_SKILLS)
            .collect()
    }

    fn scan(&self) -> Vec<Found> {
        let Some(workspace) = &self.workspace else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for place in PLACES {
            // A link that leaves the workspace leads to something the user did not share.
            let Some(root) = inside(workspace, place) else {
                continue;
            };
            for name in names(&root) {
                if found.len() >= MAX_SKILLS {
                    return found;
                }
                let folder = inside(workspace, &format!("{place}/{name}"));
                let Some(folder) = folder.filter(|folder| folder.is_dir()) else {
                    continue;
                };
                found.extend(Found::read(format!("{place}/{name}"), folder));
            }
        }
        found
    }
}

fn bundled(id: &str) -> Option<&'static ink_script::Skill> {
    let name = id.strip_prefix("ink:")?;
    ink_script::SKILLS.iter().find(|skill| skill.name == name)
}

struct Page {
    from: &'static str,
    text: String,
    files: Vec<String>,
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// Resolves an installed skill. People link skills from one harness to another, so unlike a
/// workspace skill it can lead outside `root`.
fn installed(root: &Path, name: &str) -> Option<PathBuf> {
    if name.starts_with('.') || name.contains(['/', '\\', ':']) {
        return None;
    }
    let folder = root.join(name).canonicalize().ok()?;
    folder.join("SKILL.md").is_file().then_some(folder)
}

/// Resolves a relative path that has to stay inside `root`, which is already resolved.
fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    // Colons name drives and alternate streams.
    if relative.contains(':') || Path::new(relative).has_root() {
        return None;
    }
    let path = root.join(relative).canonicalize().ok()?;
    path.starts_with(root).then_some(path)
}

fn read_text(path: &Path) -> Result<String, Fault> {
    let unreadable = || Fault::new("unreadable", "the file could not be read as text");
    let meta = fs::metadata(path).map_err(|_| unreadable())?;
    if !meta.is_file() {
        return Err(unreadable());
    }
    if meta.len() > MAX_FILE {
        return Err(Fault::new("too_large", "the file is larger than 256 KiB"));
    }
    let bytes = fs::read(path).map_err(|_| unreadable())?;
    let text = String::from_utf8(bytes).map_err(|_| unreadable())?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

fn collect(root: &Path, folder: &Path, depth: usize, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= MAX_FILES {
            return;
        }
        // Links are left out here, and `inside` checks them when they are read.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && depth < MAX_DEPTH {
            collect(root, &path, depth + 1, files);
        } else if kind.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// The YAML block at the top and the text after it. A block that never ends is still text.
fn split(text: &str) -> (&str, &str) {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return ("", text);
    };
    let mut at = first.len();
    for line in lines {
        if line.trim_end() == "---" {
            return (&text[first.len()..at], &text[at + line.len()..]);
        }
        at += line.len();
    }
    (&text[first.len()..], text)
}

#[derive(Default)]
struct Header {
    name: Option<String>,
    description: Option<String>,
    hidden: bool,
}

/// The YAML block at the top, including folded values.
fn front_matter(text: &str) -> Header {
    let (mut name, mut description, mut invocable) = (None, None, None);
    let mut current: Option<&mut Option<String>> = None;
    for line in split(text).0.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some(Some(value)) = current.as_deref_mut() {
                if !value.is_empty() {
                    value.push(' ');
                }
                value.push_str(line.trim());
            }
            continue;
        }
        current = None;
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let field = match key.trim() {
            "name" => &mut name,
            "description" => &mut description,
            "user-invocable" => &mut invocable,
            _ => continue,
        };
        let value = value.trim();
        *field = Some(if value.starts_with(['>', '|']) {
            String::new()
        } else {
            value.to_owned()
        });
        current = Some(field);
    }
    let clean = |value: Option<String>| -> Option<String> {
        let value = value?;
        let value = value.trim();
        let bare = ['"', '\'']
            .into_iter()
            .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
            .unwrap_or(value);
        (!bare.is_empty()).then(|| bare.chars().take(1024).collect())
    };
    Header {
        name: clean(name),
        description: clean(description),
        hidden: clean(invocable).is_some_and(|value| {
            matches!(value.to_lowercase().as_str(), "false" | "no" | "off" | "n")
        }),
    }
}
