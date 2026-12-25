//! Installed icon families contain only names and normalized paths, never source locations.
use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use ink_paths::icons::{Catalog, Families};

use crate::{Library, storage};

const MAX_BYTES: usize = 64 * 1024 * 1024;

pub struct Store(PathBuf);

impl Store {
    pub fn local() -> Result<Self> {
        Ok(Self::at(&Library::default_root()?))
    }

    pub fn at(root: &Path) -> Self {
        Self(root.join("icons.json"))
    }

    fn read(&self) -> Result<Families> {
        let file = match fs::File::open(&self.0) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Families::new()),
            Err(error) => return Err(error.into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= MAX_BYTES,
            "The icon collection exceeds 64 MB"
        );
        serde_json::from_slice(&bytes).context("The saved icon collection could not be read")
    }

    pub fn load(&self) -> Result<Catalog> {
        Ok(Catalog::new(self.read()?))
    }

    /// Check for a name conflict again under the lock since another window may have imported it.
    pub fn save(
        &self,
        name: &str,
        paths: BTreeMap<String, String>,
        replace: bool,
    ) -> Result<Catalog> {
        ensure!(!paths.is_empty(), "This folder contains no usable icons");
        self.update(|sets| {
            ensure!(
                replace || !sets.contains_key(name),
                "An icon family named {name} already exists"
            );
            sets.insert(name.to_owned(), paths);
            Ok(())
        })
    }

    pub fn remove(&self, name: &str) -> Result<Catalog> {
        self.update(|sets| {
            sets.remove(name);
            Ok(())
        })
    }

    fn update(&self, change: impl FnOnce(&mut Families) -> Result<()>) -> Result<Catalog> {
        fs::create_dir_all(self.0.parent().unwrap())?;
        let _lock = storage::lock(&self.0.with_extension("lock"))?
            .context("Another window is updating your icons. Try again")?;
        let mut sets = self.read()?;
        change(&mut sets)?;
        let bytes = serde_json::to_vec(&sets)?;
        ensure!(
            bytes.len() <= MAX_BYTES,
            "The icon collection would exceed 64 MB"
        );
        storage::write_own(&self.0, &bytes)?;
        Ok(Catalog::new(sets))
    }
}

pub fn catalog() -> Catalog {
    Store::local()
        .and_then(|store| store.load())
        .unwrap_or_default()
}
