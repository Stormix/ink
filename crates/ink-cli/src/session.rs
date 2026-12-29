use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use ink_agent::Connection;
use ink_owner::Owner;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub enum Target {
    File(PathBuf),
    Open {
        group: String,
        document: Option<String>,
    },
}

pub struct Session {
    // Dropped first, so the client leaves before its server stops.
    connection: Connection,
    /// The file opened by this program. A document open elsewhere belongs to its own program.
    local: Option<Local>,
    pub document: String,
    name: String,
    pub page: String,
    page_name: String,
    /// Script variables that live between lines.
    pub globals: Map<String, Value>,
}

struct Local {
    _server: ink_agent::Server,
    owner: Owner,
    path: PathBuf,
}

impl Session {
    pub fn start(target: Target, name: &str, page: Option<&str>) -> Result<Self> {
        let (connection, local, document) = match target {
            Target::File(path) => {
                let owner = Owner::open(&path).with_context(|| {
                    format!(
                        "could not open {}. If it is open in Ink, run ink-cli without a file",
                        path.display()
                    )
                })?;
                let group = format!("cli-{}", &Uuid::new_v4().simple().to_string()[..24]);
                let server = ink_agent::serve(owner.clone(), &group)?;
                let document = owner.snapshot().document.id.clone();
                let connection = Connection::open(&group, name)?;
                let local = Local {
                    _server: server,
                    owner,
                    path,
                };
                (connection, Some(local), Some(document))
            }
            Target::Open { group, document } => (Connection::open(&group, name)?, None, document),
        };
        let mut session = Self {
            connection,
            local,
            document: String::new(),
            name: String::new(),
            page: String::new(),
            page_name: String::new(),
            globals: Map::new(),
        };
        session.choose(document.as_deref(), page)?;
        Ok(session)
    }

    pub fn documents(&self) -> Result<Vec<Value>> {
        self.connection.documents()
    }

    /// Switches to a document by id or name. Never guesses between several.
    pub fn choose(&mut self, wanted: Option<&str>, page: Option<&str>) -> Result<()> {
        let documents = self.documents()?;
        let field = |document: &Value, key: &str| document[key].as_str().map(str::to_owned);
        let mut matches: Vec<_> = documents
            .iter()
            .filter(|document| {
                wanted.is_none_or(|wanted| {
                    ["document_id", "name", "file"]
                        .iter()
                        .any(|key| document[*key].as_str() == Some(wanted))
                })
            })
            .collect();
        let found = match matches.len() {
            1 => matches.remove(0),
            0 if wanted.is_some() => bail!("No open document matches {}", wanted.unwrap_or("")),
            0 => bail!("No document is open. Open one in Ink, or run ink-cli with a file"),
            _ => bail!(
                "Several documents match. Choose one by id:\n{}",
                matches
                    .iter()
                    .map(|document| list_document(document))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        };
        if found["ambiguous"] == true {
            bail!("Two open files have this document id. Close one of them and try again");
        }
        let pages = Self::page_list(found);
        let selected = match page {
            Some(wanted) => Self::select_page(&pages, wanted)?,
            None => pages
                .into_iter()
                .next()
                .context("the document has no pages")?,
        };
        self.document = field(found, "document_id").context("the document has no id")?;
        self.name = field(found, "name").unwrap_or_default();
        self.globals.clear();
        (self.page, self.page_name) = selected;
        Ok(())
    }

    /// Ids and names in order.
    pub fn pages(&self) -> Result<Vec<(String, String)>> {
        let info = self.call("get_document", json!({}))?;
        Ok(Self::page_list(&info))
    }

    fn page_list(info: &Value) -> Vec<(String, String)> {
        let text = |page: &Value, key: &str| page[key].as_str().unwrap_or_default().to_owned();
        info["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|page| {
                let id = match text(page, "id") {
                    id if id.is_empty() => text(page, "page_id"),
                    id => id,
                };
                (id, text(page, "name"))
            })
            .collect()
    }

    pub fn turn_to(&mut self, wanted: &str) -> Result<()> {
        (self.page, self.page_name) = Self::select_page(&self.pages()?, wanted)?;
        Ok(())
    }

    fn select_page(pages: &[(String, String)], wanted: &str) -> Result<(String, String)> {
        pages
            .iter()
            .find(|(id, _)| id == wanted)
            .cloned()
            .or_else(|| {
                let mut named = pages.iter().filter(|(_, name)| name == wanted);
                named.next().filter(|_| named.next().is_none()).cloned()
            })
            .ok_or_else(|| anyhow!("There is no single page {wanted}. Use .pages to list them"))
    }

    /// Calls a tool on the current document.
    pub fn call(&self, tool: &str, mut arguments: Value) -> Result<Value> {
        arguments["document_id"] = json!(self.document);
        self.connection.call(tool, arguments).map_err(|error| {
            let message = error["message"].as_str().unwrap_or("The request failed");
            let conflicts: Vec<_> = error["conflicts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|conflict| {
                    format!(
                        "\n  {} {} is now {}",
                        conflict["id"].as_str().unwrap_or_default(),
                        conflict["field"].as_str().unwrap_or_default(),
                        conflict["current"]
                    )
                })
                .collect();
            anyhow!("{message}{}", conflicts.concat())
        })
    }

    pub fn save(&self, upgrade: bool) -> Result<String> {
        if let Some(local) = &self.local {
            if let Some(revision) = local.owner.status().upgrade {
                if !upgrade {
                    bail!(
                        "Custom columns need Ink v2. Older versions of Ink cannot open this file after you run .save --upgrade."
                    );
                }
                local.owner.save_as_v2(revision)?;
            } else {
                local.owner.save()?;
            }
            return Ok(format!("Saved {}", local.path.display()));
        }
        let saved = self.call("save_document", json!({}))?;
        Ok(format!(
            "Saved {}",
            saved["file"].as_str().unwrap_or("the document")
        ))
    }

    pub fn unsaved(&self) -> bool {
        self.local.as_ref().is_some_and(|local| local.owner.dirty())
    }

    pub fn warn_unsaved(&self) {
        if self.unsaved() {
            eprintln!("The changes were not saved. Use .save before leaving to keep them.");
        }
    }

    pub fn describe(&self) -> Result<String> {
        let place = match &self.local {
            Some(local) => format!("{} (private to this shell)", local.path.display()),
            None => "open in another program, edits appear there live".into(),
        };
        Ok(format!("{} · {}\n{place}", self.name, self.page_name))
    }

    pub fn prompt(&self) -> String {
        let mark = if self.unsaved() { "*" } else { "" };
        format!("{}{mark} / {} > ", self.name, self.page_name)
    }
}

pub fn list_document(document: &Value) -> String {
    let text = |key: &str| document[key].as_str().unwrap_or("-").to_owned();
    format!(
        "{}  {}  {}",
        text("document_id"),
        text("name"),
        text("file")
    )
}

/// Writes a new file. An existing one is only replaced when asked.
pub fn write_file(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if replace {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let mut file = options.open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            anyhow!("{} already exists. Add --force to replace it", path.display())
        } else {
            anyhow!("could not write {}: {error}", path.display())
        }
    })?;
    file.write_all(bytes)
        .with_context(|| format!("could not write {}", path.display()))
}
