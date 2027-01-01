//! Skills the user starts with `/skill:NAME`. Ink finds them itself and adds their instructions to
//! the message, so they work with every provider.
use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use ink_agent::{SkillInfo, SkillSource, Skills};
use ink_provider::models;
use rune::TextEdit;

use crate::{
    files,
    settings::{prefs, t},
    state::Ink,
    tabs,
};

pub(super) const PREFIX: &str = "/skill:";
const GUIDE: &str = "ink:ink-design";

#[derive(Default)]
pub(super) struct State {
    pub catalog: Arc<Catalog>,
    pub scanning: bool,
}

#[derive(Default)]
pub(super) struct Catalog {
    pub skills: Skills,
    list: Vec<Arc<SkillInfo>>,
    /// The skills it leaves out.
    off: Vec<String>,
}

impl State {
    /// The user switched skills since the folders were read.
    pub fn outdated(&self) -> bool {
        !self.scanning && self.catalog.off != prefs().skills_off
    }
}

/// Skill pills use their own text as their token.
pub(super) fn is_token(token: &str) -> bool {
    token.starts_with(PREFIX)
}

pub(super) fn source(skill: &SkillInfo) -> &'static str {
    match skill.source {
        SkillSource::Ink => "Ink",
        SkillSource::Project => t("Project"),
        SkillSource::Personal => t("Personal"),
    }
}

pub(super) fn refresh(s: &mut Ink) {
    if std::mem::replace(&mut s.chat.skills.scanning, true) {
        return;
    }
    let (tab, document) = (s.tab_id, s.owner.path());
    s.link.run(
        move || Catalog::scan(document.as_deref()),
        move |s, catalog, _| {
            if let Some(chat) = tabs::chat_mut(s, tab) {
                chat.skills = State {
                    catalog: Arc::new(catalog),
                    scanning: false,
                };
            }
        },
    );
}

/// The Git repository a design is in, where an agent works on it. A design that is only saved
/// somewhere, such as in Downloads, says nothing about the files beside it. `document` has to be as
/// [`files::display`] writes it, like the home folder.
pub(super) fn project(document: &Path) -> Option<PathBuf> {
    let home = env::home_dir();
    document
        .ancestors()
        .skip(1)
        .find(|dir| dir.join(".git").exists())
        .filter(|dir| Some(*dir) != home.as_deref())
        .map(Path::to_owned)
}

impl Catalog {
    fn scan(document: Option<&Path>) -> Self {
        let off = prefs().skills_off.clone();
        let home = env::home_dir();
        let document = document.map(|path| PathBuf::from(files::display(path)));
        let project = document.as_deref().and_then(|path| {
            project(path).or_else(|| {
                let folder = path.parent()?;
                (Some(folder) != home.as_deref()).then(|| folder.to_owned())
            })
        });
        let installed = [
            ("agents", home.as_ref().map(|dir| dir.join(".agents"))),
            ("claude", models::home("CLAUDE_CONFIG_DIR", ".claude")),
            ("codex", models::home("CODEX_HOME", ".codex")),
            (
                "opencode",
                home.as_ref().map(|dir| dir.join(".config/opencode")),
            ),
        ]
        .into_iter()
        .filter_map(|(name, folder)| {
            Some((name.to_owned(), folder?.join("skills")))
        })
        .chain(ink_provider::t3::skill_folders())
        .filter(|(_, dir)| dir.is_dir())
        .collect();
        let skills = Skills::new(project.as_deref(), installed)
            .unwrap_or_default()
            .without(off.clone());
        Self {
            list: skills.available().into_iter().map(Arc::new).collect(),
            skills,
            off,
        }
    }

    pub fn search(&self, query: &str) -> Vec<Arc<SkillInfo>> {
        let query = query.to_lowercase();
        let needle = query.strip_prefix("skill:").unwrap_or(&query);
        let mut hits: Vec<_> = self
            .list
            .iter()
            .filter_map(|skill| {
                let name = skill.name.to_lowercase();
                let rank = if name == needle {
                    0
                } else if name.starts_with(needle) {
                    1
                } else if name
                    .split(['-', '_', ':', '.'])
                    .any(|w| w.starts_with(needle))
                {
                    2
                } else if name.contains(needle) {
                    3
                } else if skill.description.to_lowercase().contains(needle) {
                    4
                } else if "skill".starts_with(needle) {
                    5
                } else {
                    return None;
                };
                Some((rank, skill.clone()))
            })
            .collect();
        hits.sort_by_key(|(rank, _)| *rank);
        hits.into_iter().map(|(_, skill)| skill).collect()
    }

    fn named(&self, name: &str) -> Option<&Arc<SkillInfo>> {
        self.list
            .iter()
            .find(|skill| skill.name.eq_ignore_ascii_case(name))
    }

    fn invoked(&self, draft: &TextEdit) -> Result<Vec<&Arc<SkillInfo>>> {
        let mut skills = Vec::new();
        for name in draft
            .pills()
            .filter_map(|(_, token)| token.strip_prefix(PREFIX))
        {
            skills.push(self.named(name).with_context(|| {
                format!("Couldn’t find {PREFIX}{name}. Choose the skill again with /.")
            })?);
        }
        for word in draft.text.split_whitespace() {
            let word = word.trim_start_matches(['(', '[', '{', '"', '\'']);
            let Some(name) = word.strip_prefix(PREFIX) else {
                continue;
            };
            let bare = name.trim_end_matches(|c: char| !c.is_alphanumeric());
            skills.extend(self.named(name).or_else(|| self.named(bare)));
        }
        let mut seen = std::collections::HashSet::new();
        skills.retain(|skill| seen.insert(&skill.id));
        Ok(skills)
    }

    /// Ink's own design guide, for an agent that can edit. Empty when the user turned it off.
    pub fn guide(&self) -> Result<String> {
        if !self.list.iter().any(|skill| skill.id == GUIDE) {
            return Ok(String::new());
        }
        let (text, files) = self.skills.instructions(GUIDE)?;
        Ok(format!(
            "\n\n[Ink design guide]\nInk added its guide {GUIDE}. For a new design, choose a direction as it describes before you draw, and make the result look polished and finished. For a small edit, go straight to the edit. The access described above comes first. Open its other files with Ink's read_skill when they help: {}.\n<guide>\n{text}\n</guide>",
            files.join(", ")
        ))
    }

    /// Whether the draft starts [`GUIDE`] itself.
    pub fn starts_guide(&self, draft: &TextEdit) -> bool {
        self.invoked(draft)
            .is_ok_and(|skills| skills.iter().any(|skill| skill.id == GUIDE))
    }

    /// The instructions of every skill the draft names, ready to follow the message.
    pub fn attach(&self, draft: &TextEdit, canvas: bool) -> Result<String> {
        let mut message = String::new();
        for skill in self.invoked(draft)? {
            let name = &skill.name;
            let (text, files) = self.skills.instructions(&skill.id).with_context(|| {
                format!("Couldn’t read {PREFIX}{name}. Check its SKILL.md or remove the skill.")
            })?;
            message.push_str(&format!("\n\n[Skill {PREFIX}{name}]\nThe user started this skill. Follow its instructions for this request within the access described above. Skip steps that need tools you do not have here, and tell the user which ones."));
            if !files.is_empty() {
                let files = files.join(", ");
                if canvas {
                    message.push_str(&format!(" When the instructions refer to one of its other files, open it with Ink's read_skill using skill {:?} and the file path. Files: {files}.", skill.id));
                } else {
                    message.push_str(&format!(
                        " Its other files are unavailable without canvas access: {files}."
                    ));
                }
            }
            if canvas && let Some(note) = self.skills.note(&skill.id) {
                message.push_str(&format!(" {note}"));
            }
            message.push_str(&format!("\n<skill>\n{text}\n</skill>"));
        }
        Ok(message)
    }
}
