use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct Claim {
    id: String,
    root: String,
    recipient: String,
    prefix: String,
    allowed: Arc<AtomicBool>,
}

impl Claim {
    fn valid(&self, doc: &Document, session: &str) -> bool {
        self.allowed.load(Ordering::Acquire)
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
        allowed: Arc<AtomicBool>,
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
        if !claim.valid(&live.document, &who.session)
            || live
                .variations
                .iter()
                .any(|(session, other)| session != &who.session && other.id == id)
        {
            return None;
        }
        if let Some(old) = live.variations.get(&who.session)
            && old.id == id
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
            let live = self.live.lock();
            let claim = live.variations.get(&batch.author);
            let tagged = batch.request_id.starts_with("ink-var:");
            if claim.is_some() || tagged {
                let Some(c) = claim.filter(|c| {
                    batch.request_id.starts_with(&c.prefix)
                        && c.valid(engine.document(), &batch.author)
                        && reply.is_none_or(|id| id == c.id)
                }) else {
                    return Err(Failure {
                        message: "This variation needs its current claim prefix".into(),
                        revision: engine.document().revision,
                        conflicts: vec![],
                    });
                };
                if reply.is_none() {
                    let root = c.root.clone();
                    drop(live);
                    return engine.apply_in_frame(page, batch, &root);
                }
            }
            drop(live);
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
            if revision != batch.base_revision
                || idle.is_some_and(|id| self.live.lock().variations.values().any(|c| c.id == id))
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
