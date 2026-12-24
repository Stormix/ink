//! Skills that come with Ink and skills found in the harness's workspace.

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
const MAX_SKILLS: usize = 500;
const MAX_FILE: u64 = 256 * 1024;
const MAX_FILES: usize = 100;
const MAX_DEPTH: usize = 4;

pub struct Skills {
    workspace: Option<PathBuf>,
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
}

struct Found {
    /// `ink:NAME`, or the folder relative to the workspace.
    id: String,
    name: String,
    description: String,
    folder: PathBuf,
}

impl Skills {
    pub fn new(workspace: Option<&Path>) -> Result<Self> {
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
        Ok(Self { workspace })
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
        let mut skills: Vec<_> = ink_script::SKILLS
            .iter()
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
                "No workspace folder was given, so only Ink's own skills are listed. The user can add --workspace DIR to the ink-mcp command."
            );
        }
        Ok(result)
    }

    pub fn read(&self, params: Read) -> Result<Value, Fault> {
        let missing = || Fault::new("not_found", format!("there is no skill '{}'", params.skill));
        let file = params.file.as_deref().unwrap_or("SKILL.md");
        let missing_file = || Fault::new("not_found", format!("the skill has no file '{file}'"));
        if let Some(name) = params.skill.strip_prefix("ink:") {
            let skill = ink_script::SKILLS
                .iter()
                .find(|skill| skill.name == name)
                .ok_or_else(missing)?;
            let text = skill.file(file).ok_or_else(missing_file)?;
            return Ok(json!({
                "skill": params.skill,
                "from": "ink",
                "file": file,
                "text": text,
                "files": skill.files(),
            }));
        }
        let skills = self.scan();
        let skill = skills
            .iter()
            .find(|skill| skill.id == params.skill)
            .ok_or_else(missing)?;
        let path = inside(&skill.folder, file).ok_or_else(missing_file)?;
        let text = read_text(&path)?;
        let mut files = Vec::new();
        collect(&skill.folder, &skill.folder, 0, &mut files);
        files.sort();
        Ok(json!({
            "skill": skill.id,
            "from": "workspace",
            "file": file,
            "text": text,
            "files": files,
        }))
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
            let Ok(entries) = fs::read_dir(&root) else {
                continue;
            };
            let mut names: Vec<_> = entries
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect();
            names.sort();
            for name in names {
                if found.len() >= MAX_SKILLS {
                    return found;
                }
                let folder = inside(workspace, &format!("{place}/{name}"));
                let Some(folder) = folder.filter(|folder| folder.is_dir()) else {
                    continue;
                };
                let Some(text) = inside(&folder, "SKILL.md").and_then(|path| read_text(&path).ok())
                else {
                    continue;
                };
                let (title, description) = front_matter(&text);
                found.push(Found {
                    id: format!("{place}/{name}"),
                    name: title.unwrap_or(name),
                    description: description.unwrap_or_default(),
                    folder,
                });
            }
        }
        found
    }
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

/// The `name` and `description` of the YAML block at the top, including folded values.
fn front_matter(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return (None, None);
    }
    let (mut name, mut description) = (None, None);
    let mut current: Option<&mut Option<String>> = None;
    for line in lines {
        if line.trim_end() == "---" {
            break;
        }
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
    let clean = |value: Option<String>| {
        let value = value?;
        let value = value.trim();
        let bare = ['"', '\'']
            .into_iter()
            .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
            .unwrap_or(value);
        (!bare.is_empty()).then(|| bare.chars().take(1024).collect())
    };
    (clean(name), clean(description))
}
