use super::*;

pub(super) struct Claim {
    id: String,
    pub(super) root: String,
    recipient: String,
    pub(super) prefix: String,
    pub(super) allowed: EditPermit,
}

impl Claim {
    pub(super) fn valid(&self, doc: &Document, session: &str) -> bool {
        self.allowed.valid()
            && self.allowed.session() == session
            && self.allowed.variation().is_none_or(|id| id == self.id)
            && doc.roots.contains(&self.root)
            && doc.comments.iter().any(|c| {
                c.id == self.id
                    && c.offered_to(session)
                    && c.variation.is_some()
                    && c.node_id.as_ref() == Some(&self.root)
                    && c.request_to.as_ref() == Some(&self.recipient)
            })
    }
}

impl Live {
    pub(super) fn expire_variations(&mut self) {
        if self.variations.values().any(|claim| !claim.allowed.valid()) {
            let doc = self.document.clone();
            self.invalidate_variations(&doc, false);
        }
    }

    pub(super) fn invalidate_variations(&mut self, doc: &Document, reloaded: bool) {
        self.variations.retain(|session, claim| {
            if !reloaded && claim.valid(doc, session) {
                return true;
            }
            if let Some(p) = self.clients.get_mut(session) {
                p.request = None;
                self.presence_version += 1;
            }
            false
        });
    }

    pub(super) fn sync_variation(&mut self, p: &mut Presence) {
        if self
            .variations
            .get(&p.session)
            .is_some_and(|c| Some(&c.id) != p.request.as_ref())
        {
            self.variations.remove(&p.session);
        }
        // A cursor update can arrive after a stop, even after undo restored the pin.
        if let Some(id) = &p.request
            && !self.variations.contains_key(&p.session)
            && self
                .document
                .comments
                .iter()
                .any(|c| c.id == *id && c.variation.is_some())
        {
            p.request = None;
        }
    }
}

impl Owner {
    pub fn claim_variation(
        &self,
        who: &Presence,
        id: &str,
        prefix: String,
        allowed: EditPermit,
    ) -> Option<String> {
        // Serialize a claim with the designer's check for work in progress on discard.
        let _engine = self.engine.lock();
        let mut live = self.live.lock();
        let c = live.document.comments.iter().find(|c| c.id == id)?;
        let claim = Claim {
            id: id.into(),
            root: c.node_id.clone()?,
            recipient: c.request_to.clone()?,
            prefix,
            allowed,
        };
        if !claim.allowed.belongs_to(self)
            || !claim.valid(&live.document, &who.session)
            || live.variations.iter().any(|(session, other)| {
                session != &who.session && other.id == id && other.valid(&live.document, session)
            })
        {
            return None;
        }
        if let Some(old) = live.variations.get(&who.session)
            && old.id == id
            && old.allowed.same_generation(&claim.allowed)
            && old.valid(&live.document, &who.session)
        {
            return Some(old.prefix.clone());
        }
        live.clients.get_mut(&who.session)?.request = Some(id.into());
        live.presence_version += 1;
        let prefix = claim.prefix.clone();
        live.variations.insert(who.session.clone(), claim);
        Some(prefix)
    }

    pub fn variation_prefix(&self, session: &str) -> Option<String> {
        let live = self.live.lock();
        live.variations
            .get(session)
            .filter(|c| c.valid(&live.document, session))
            .map(|c| c.prefix.clone())
    }

    pub fn apply_reply(&self, page: &str, batch: Batch, comment: &str) -> Result<Change, Failure> {
        self.apply_agent_batch(page, batch, Some(comment))
            .map(|(change, _)| change)
    }

    pub(super) fn apply_agent_batch(
        &self,
        page: &str,
        batch: Batch,
        reply: Option<&str>,
    ) -> Result<(Change, Option<SceneChange>), Failure> {
        self.commit_with_scenes(|engine| {
            if let Some(root) =
                self.edit_root(engine.document(), &batch.author, &batch.request_id)?
            {
                let Some(id) = reply else {
                    return engine.apply_in_frame(page, batch, &root);
                };
                if !matches!(batch.commands.as_slice(), [Command::SetDocument { patch }]
                    if patch.len() == 1 && patch.contains_key("comments"))
                    || !self
                        .live
                        .lock()
                        .variations
                        .get(&batch.author)
                        .is_some_and(|c| {
                            c.id == id
                                && batch.request_id.starts_with(&c.prefix)
                                && c.valid(engine.document(), &batch.author)
                        })
                {
                    return Err(Failure {
                        message: "This variation needs its current claim prefix".into(),
                        revision: engine.document().revision,
                        conflicts: vec![],
                    });
                }
            }
            engine.apply_on(page, batch)
        })
    }

    /// The position of a new set and the confirmation for discard refer to one exact revision.
    pub fn apply_current(
        &self,
        page: &str,
        batch: Batch,
        idle: Option<&str>,
    ) -> Result<Change, Failure> {
        self.commit(|engine| {
            let revision = engine.document().revision;
            if self
                .edit_root(engine.document(), &batch.author, &batch.request_id)?
                .is_some()
                || revision != batch.base_revision
                || idle.is_some_and(|id| {
                    let mut live = self.live.lock();
                    live.expire_variations();
                    live.variations.values().any(|c| c.id == id)
                })
            {
                return Err(Failure {
                    message: "The design or assignment changed. Review it and try again.".into(),
                    revision,
                    conflicts: vec![],
                });
            }
            engine.apply_on(page, batch)
        })
    }
}
