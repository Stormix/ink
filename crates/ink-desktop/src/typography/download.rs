//! Saves open fonts in a design that was just imported without them. See `docs/type.md`.

use std::{collections::BTreeSet, env, io, time::Duration};

use ink_model::Batch;
use ink_owner::Owner;
use ink_pen::fonts::{self, File, Font, Host};
use rune_update::{model::Checksum, transport::copy_verified};

use crate::{
    appearance::fetch,
    interchange,
    settings::{change, prefs, t},
    state::{HUMAN, Ink},
    tabs,
};

/// Edits by others can come first this many times.
const ATTEMPTS: usize = 3;

struct Web;

impl Host for Web {
    fn fetch(
        &self,
        url: &str,
        time: Duration,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let url = match mirror() {
            Some(mirror) => url.replacen(fonts::SOURCE, &mirror, 1),
            None => url.to_owned(),
        };
        // curl takes whole seconds, and 0 means no limit.
        fetch::file(&url, 0, time.max(Duration::from_secs(1)), take).map(|_| ())
    }

    fn matches(&self, bytes: &[u8], file: &File) -> bool {
        Checksum::from_hex_sha256(file.sha256).is_ok_and(|sum| {
            copy_verified(bytes, &mut io::sink(), file.size as u64, sum, |_, _| {}).is_ok()
        })
    }
}

/// A development build can take the files from an address other than `fonts::SOURCE`.
fn mirror() -> Option<String> {
    if cfg!(debug_assertions) {
        env::var("INK_FONT_SOURCE").ok()
    } else {
        None
    }
}

/// Trials and automated sessions stay off the web, as they do for updates.
fn allowed() -> bool {
    let trial = env::var_os("INK_DATA_DIR").is_some();
    prefs().download_fonts && (!trial || mirror().is_some())
}

pub fn toggle_downloads(s: &mut Ink) {
    change(|p| p.download_fonts = !p.download_fonts);
    let title = if prefs().download_fonts {
        "Imports download missing open fonts"
    } else {
        "Imports don’t download fonts"
    };
    s.say(t(title), "");
}

/// Downloads fonts the design in a tab lacks, if the catalog has them. `only` limits this to
/// families that were just placed, and `notes` are what the import had to say.
pub fn fetch_missing(s: &mut Ink, tab: u64, only: Option<BTreeSet<String>>, notes: Vec<String>) {
    if !allowed() {
        return;
    }
    let Some(document) = tabs::with(s, tab, |s| s.owner.snapshot().document) else {
        return;
    };
    s.link.run(
        move || fonts::download(&fonts::wanted(&document, only.as_ref()), &Web),
        move |s, found, _| {
            if found.is_empty() || !prefs().download_fonts {
                return;
            }
            let Some(owner) = tabs::with(s, tab, |s| s.owner.clone()) else {
                return;
            };
            s.link.run(
                move || install(&owner, &found),
                move |s, families, _| {
                    if !families.is_empty() {
                        tabs::with(s, tab, |s| interchange::fonts_added(s, &notes, &families));
                    }
                },
            );
        },
    );
}

/// Commits beside the window instead of through it, so a drag or typing goes on undisturbed.
fn install(owner: &Owner, found: &[Font]) -> Vec<String> {
    for _ in 0..ATTEMPTS {
        let document = owner.snapshot().document;
        let Some((commands, families)) = fonts::attach(&document, found) else {
            break;
        };
        let Some(page) = document.pages.first() else {
            break;
        };
        let batch = Batch {
            author: HUMAN.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
            base_revision: document.revision,
            label: "Add missing fonts".into(),
            commands,
        };
        match owner.apply_on(&page.id, batch) {
            Ok(_) => return families,
            Err(failure) if failure.conflicts.is_empty() => break,
            Err(_) => {}
        }
    }
    vec![]
}
