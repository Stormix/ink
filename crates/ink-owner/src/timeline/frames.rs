use super::*;
use ink_engine::FrameEdit;

#[derive(Clone)]
pub enum FrameVersion {
    Edit(Arc<Event>),
    Checkpoint(NamedCheckpoint),
}

impl FrameVersion {
    pub fn time(&self) -> u64 {
        match self {
            Self::Edit(e) => e.time_ms,
            Self::Checkpoint(c) => c.created,
        }
    }
    pub fn revision(&self) -> u64 {
        match self {
            Self::Edit(e) => e.revision,
            Self::Checkpoint(c) => c.revision,
        }
    }
}

pub struct FramePreview {
    head: Arc<Document>,
    lineage: u64,
    id: String,
    snapshot: Snapshot,
    version: FrameVersion,
}

impl FramePreview {
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
    pub fn stamp(&self) -> (u64, u64) {
        (self.head.revision, self.lineage)
    }
}

impl Owner {
    pub fn frame_versions(&self, id: &str, library: Option<&Library>) -> Result<Vec<FrameVersion>> {
        let log = self.activity()?;
        let reader = self.engine.lock().history_reader();
        let events: Vec<_> = log
            .events
            .iter()
            .filter(|e| e.lineage == log.lineage)
            .collect();
        let steps: Vec<_> = events.iter().map(|e| step(e)).collect();
        let revisions = reader.frame_revisions(&steps, id);
        let mut versions: Vec<_> = events
            .into_iter()
            .rev()
            .filter(|e| revisions.binary_search_by(|r| e.revision.cmp(r)).is_ok())
            .map(|e| FrameVersion::Edit(e.clone()))
            .collect();
        if let (Some(library), Some(place)) = (library, self.status().place) {
            let doc = self.snapshot().document;
            for entry in library.checkpoints()? {
                if entry.belongs_to(&doc.id, &place)
                    && library.read_checkpoint(&entry.id).is_ok_and(|(_, d)| {
                        d.nodes
                            .get(id)
                            .is_some_and(|n| n.kind == ink_model::Kind::Frame)
                    })
                {
                    versions.push(FrameVersion::Checkpoint(entry));
                }
            }
        }
        versions.sort_by_key(|v| std::cmp::Reverse(v.time()));
        Ok(versions)
    }

    pub fn preview_frame(
        &self,
        id: &str,
        version: &FrameVersion,
        library: Option<&Library>,
    ) -> Result<FramePreview> {
        let (head, lineage) = self.activity_stamp().context("History is private")?;
        let current = self.snapshot().document;
        ensure!(
            current
                .nodes
                .get(id)
                .is_some_and(|n| n.kind == ink_model::Kind::Frame),
            "Select a current frame."
        );
        let snapshot = match version {
            FrameVersion::Edit(e) => {
                self.preview_history(e)
                    .context("This edit is no longer available.")?
                    .snapshot
            }
            FrameVersion::Checkpoint(c) => {
                let (entry, doc) = library
                    .context("Library unavailable")?
                    .read_checkpoint(&c.id)?;
                ensure!(
                    entry == *c
                        && self
                            .status()
                            .place
                            .is_some_and(|p| entry.belongs_to(&current.id, &p)),
                    "This checkpoint belongs to another design."
                );
                snapshot(Arc::new(doc))
            }
        };
        ensure!(
            current.revision == head && self.activity_stamp() == Some((head, lineage)),
            "The design changed. Reopen frame history."
        );
        ensure!(
            snapshot.document.nodes.contains_key(id),
            "The frame isn’t in this version."
        );
        Ok(FramePreview {
            head: current,
            lineage,
            id: id.into(),
            snapshot,
            version: version.clone(),
        })
    }

    pub fn apply_frame_preview(
        &self,
        preview: &FramePreview,
        copy: bool,
        request: &str,
    ) -> Result<String> {
        ensure!(
            matches!(self.authority, Authority::Local),
            "Only the designer can restore frames."
        );
        let id = &preview.id;
        let at = if copy {
            let live = self.snapshot();
            let rect = live.scene.get(id).context("The frame is missing.")?.bounds;
            let old = preview
                .snapshot
                .scene
                .get(id)
                .context("The earlier frame is missing.")?
                .bounds;
            let mut x = rect.x + rect.width + 32.;
            let page = preview.head.page_of(id);
            let mut occupied: Vec<_> = live
                .scene
                .items
                .iter()
                .filter(|i| i.parent.is_none() && Some(i.node.page_id.as_str()) == page)
                .map(|i| i.bounds)
                .collect();
            occupied.sort_by(|a, b| a.x.total_cmp(&b.x));
            for b in occupied {
                if b.y < rect.y + old.height
                    && rect.y < b.y + b.height
                    && b.x < x + old.width
                    && x < b.x + b.width
                {
                    x = b.x + b.width + 32.;
                }
            }
            Some((x, rect.y))
        } else {
            None
        };
        let edit = FrameEdit::prepare(preview.head.clone(), &preview.snapshot.document, id, at)
            .map_err(anyhow::Error::msg)?;
        self.commit(|engine| {
            let log = &self.live.lock().activity;
            if log.lineage != preview.lineage
                || matches!(&preview.version, FrameVersion::Edit(e) if log.since(e).is_none())
            {
                return Err(Failure {
                    revision: engine.document().revision,
                    message: "History changed. Reopen frame history.".into(),
                    conflicts: vec![],
                });
            }
            engine.apply_frame(&edit, request)
        })
        .map_err(|e| anyhow::anyhow!(e.message))?;
        Ok(edit.target)
    }
}
