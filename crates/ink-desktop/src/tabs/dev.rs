//! The watcher replaces the process, so only durable library references travel between builds.

use std::collections::HashSet;

use anyhow::Result;
use ink_model::{Camera, Document};
use ink_owner::{Library, Owner, Reopen, explain};
use serde::{Deserialize, Serialize};

use crate::{
    brand,
    files::{self, Found, Loaded},
    onboarding,
    state::Ink,
    tabs_home,
};

#[derive(Serialize, Deserialize)]
struct Workspace {
    home: bool,
    active: Option<usize>,
    tabs: Vec<(Reopen, View)>,
}

#[derive(Serialize, Deserialize)]
struct View {
    name: String,
    page: String,
    camera: Camera,
    selection: Vec<String>,
    #[serde(default)]
    expanded_layers: HashSet<String>,
}

pub fn start(s: &mut Ink) {
    let Ok(library) = s.library.clone() else {
        return tabs_home::refresh(s);
    };
    s.tabs.dev_session = true;
    match library.read_session::<Workspace>() {
        Ok(Some(workspace)) => workspace.open(s, library),
        Ok(None) => match library.create(ink_owner::demo()) {
            Ok(owner) => {
                onboarding::show_player(s, owner);
            }
            Err(error) => s.fail("Couldn’t open Player", explain(&error)),
        },
        Err(error) => s.fail("Couldn’t read the dev session", format!("{error:#}")),
    }
    if super::is_opening(s) {
        s.ext.brand.launch = brand::Launch::Opening;
    } else {
        tabs_home::refresh(s);
    }
}

impl Workspace {
    fn open(self, s: &mut Ink, library: Library) {
        if self.tabs.is_empty() {
            return;
        }
        let mut active = None;
        for (index, (source, mut view)) in self.tabs.into_iter().enumerate() {
            let library = library.clone();
            files::bring_in(
                s,
                view.name.clone(),
                None,
                format!("Couldn’t reopen {}", view.name),
                move || {
                    let owner = match source {
                        Reopen::Stored(place) => library.open(&place),
                        Reopen::Recovery(id) => library.restore(&id).map(|work| work.owner),
                        Reopen::Blank => library.create(Document::default()),
                    }
                    .map_err(|error| explain(&error))?;
                    Ok(Found::New(Loaded {
                        owner,
                        notes: vec![],
                    }))
                },
                move |s, id| {
                    super::with(s, id, |s| {
                        if s.show_page(&view.page) {
                            s.restore_camera(view.camera);
                            s.expanded_layers = view.expanded_layers;
                            view.selection.retain(|id| s.committed().node(id).is_some());
                            s.select(view.selection);
                        }
                    });
                },
            );
            if self.active == Some(index) {
                active = Some(s.tabs.last);
            }
        }
        s.tabs.restoring = Some(Restoring {
            home: self.home,
            active,
            last: s.tabs.last,
        });
    }
}

pub(super) struct Restoring {
    home: bool,
    active: Option<u64>,
    last: u64,
}

impl Restoring {
    pub(super) fn finish(self, s: &mut Ink) {
        // A newer open request takes precedence over the saved tab.
        if self.last == s.tabs.last {
            if let Some(id) = self.active {
                super::activate(s, id);
            }
            s.at_home = self.home || super::is_empty(s);
        }
        tabs_home::refresh(s);
    }
}

pub(super) fn busy(s: &Ink) -> bool {
    super::is_opening(s)
        || crate::interchange::busy(s)
        || s.tabs.list.iter().any(|tab| {
            tab.closing
                || tab
                    .waiting
                    .as_ref()
                    .map_or(s.saving, |waiting| waiting.saving)
        })
}

pub fn poll(s: &mut Ink) {
    if s.tabs.quit_when_idle && !busy(s) {
        s.tabs.quit_when_idle = false;
        super::quit(s);
    }
}

pub(super) struct Pending {
    library: Library,
    home: bool,
    active: Option<usize>,
    views: Vec<View>,
}

pub(super) fn capture(s: &mut Ink) -> Pending {
    let mut views = Vec::new();
    for id in s.tabs.ids() {
        views.extend(super::with(s, id, |s| View {
            name: super::title(s, id).to_owned(),
            page: s.page_id.clone(),
            camera: s.view.camera,
            selection: s.selection.clone(),
            expanded_layers: s.expanded_layers.clone(),
        }));
    }
    Pending {
        library: s.library.clone().expect("dev sessions require a library"),
        home: s.at_home,
        active: s.tabs.at(s.tab_id),
        views,
    }
}

impl Pending {
    pub(super) fn save(self, owners: Vec<(u64, Owner)>) -> Result<Vec<(u64, Option<u64>)>> {
        let mut released = Vec::new();
        let mut tabs = Vec::new();
        for ((id, owner), view) in owners.into_iter().zip(self.views) {
            let revision = owner.revision();
            tabs.push((owner.close_for_restart()?, view));
            released.push((id, Some(revision)));
        }
        self.library.write_session(&Workspace {
            home: self.home,
            active: self.active,
            tabs,
        })?;
        Ok(released)
    }
}
