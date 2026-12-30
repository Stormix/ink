use super::*;
use std::sync::{
    Weak,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

/// Identifies one open design without keeping it open or granting any access.
pub struct OwnerIdentity(Weak<Mutex<Live>>);

impl OwnerIdentity {
    pub fn matches(&self, owner: &Owner) -> bool {
        self.0.ptr_eq(&Arc::downgrade(&owner.live))
    }

    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

/// One generation of a session's edit rights. A request keeps its original generation
/// while it waits on the engine, a script worker, or a designer's approval.
#[derive(Clone)]
pub struct EditPermit(Arc<Generation>);

pub(super) struct Generation {
    id: uuid::Uuid,
    owner: Weak<Mutex<Live>>,
    session: String,
    revoked: AtomicBool,
    assignment: Option<(String, String)>,
    deadline: Option<Instant>,
    now: fn() -> Instant,
}

#[derive(Clone)]
pub(super) enum Authority {
    Local,
    Review,
    Edit {
        permit: EditPermit,
        prefix: Option<String>,
    },
}

impl EditPermit {
    pub fn generation(&self) -> uuid::Uuid {
        self.0.id
    }

    pub fn belongs_to(&self, owner: &Owner) -> bool {
        self.0.owner.ptr_eq(&Arc::downgrade(&owner.live))
    }

    pub fn session(&self) -> &str {
        &self.0.session
    }

    pub fn variation(&self) -> Option<&str> {
        self.0.assignment.as_ref().map(|(id, _)| id.as_str())
    }

    pub fn remaining(&self) -> Option<Duration> {
        self.0
            .deadline
            .map(|end| end.saturating_duration_since((self.0.now)()))
    }

    pub fn valid(&self) -> bool {
        if self.remaining().is_some_and(|time| time.is_zero()) {
            self.revoke();
        }
        !self.0.revoked.load(Ordering::Acquire) && self.0.owner.strong_count() > 0
    }

    pub fn revoke(&self) {
        self.0.revoked.store(true, Ordering::Release);
    }

    pub fn same_generation(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Generation {
    fn matches(&self, doc: &Document) -> bool {
        self.assignment.as_ref().is_none_or(|(id, root)| {
            doc.roots.contains(root)
                && doc.comments.iter().any(|c| {
                    &c.id == id
                        && c.request_to.as_ref() == Some(&self.session)
                        && c.offered_to(&self.session)
                        && c.variation.is_some()
                        && c.node_id.as_ref() == Some(root)
                })
        })
    }
}

impl Live {
    pub(super) fn invalidate_permits(&mut self, doc: &Document, reloaded: bool) {
        self.permits.retain(|weak| {
            let Some(generation) = weak.upgrade() else {
                return false;
            };
            if reloaded || !generation.matches(doc) {
                generation.revoked.store(true, Ordering::Release);
                return false;
            }
            !generation.revoked.load(Ordering::Acquire)
        });
    }
}

impl Owner {
    pub fn identity(&self) -> OwnerIdentity {
        OwnerIdentity(Arc::downgrade(&self.live))
    }

    pub fn issue_permit(
        &self,
        session: &str,
        variation: Option<&str>,
        deadline: Option<Instant>,
        now: fn() -> Instant,
    ) -> Option<EditPermit> {
        let mut live = self.live.lock();
        let assignment = match variation {
            Some(id) => {
                let comment = live.document.comments.iter().find(|c| c.id == id)?;
                Some((id.to_owned(), comment.node_id.clone()?))
            }
            None => None,
        };
        let generation = Arc::new(Generation {
            id: uuid::Uuid::new_v4(),
            session: session.into(),
            owner: Arc::downgrade(&self.live),
            revoked: AtomicBool::new(false),
            assignment,
            deadline,
            now,
        });
        if !generation.matches(&live.document) {
            return None;
        }
        live.permits.retain(|weak| weak.strong_count() > 0);
        live.permits.push(Arc::downgrade(&generation));
        Some(EditPermit(generation))
    }

    pub fn for_request(&self, permit: Option<EditPermit>) -> Self {
        let authority = match permit {
            Some(permit) if permit.belongs_to(self) => Authority::Edit {
                prefix: self.variation_prefix(permit.session()),
                permit,
            },
            _ => Authority::Review,
        };
        Self {
            authority,
            ..self.clone()
        }
    }

    pub fn edit_permit(&self) -> Option<&EditPermit> {
        match &self.authority {
            Authority::Edit { permit, .. } if permit.valid() => Some(permit),
            _ => None,
        }
    }

    pub fn request_prefix(&self) -> Option<&str> {
        match &self.authority {
            Authority::Edit { prefix, .. } => prefix.as_deref(),
            _ => None,
        }
    }

    /// The scope a pinned agent can address in a snapshot. Mutations check it again at commit.
    pub fn request_edit_root(&self, doc: &Document) -> Result<Option<String>, Failure> {
        let session = match &self.authority {
            Authority::Edit { permit, .. } => permit.session(),
            _ => "",
        };
        self.edit_root(doc, session, self.request_prefix().unwrap_or_default())
    }

    pub(super) fn check_save(&self) -> Result<()> {
        if let Authority::Local = self.authority {
            return Ok(());
        }
        let permit = self.edit_permit().context("Edit access ended")?;
        ensure!(
            permit.variation().is_none()
                && self.request_prefix().is_none()
                && self.variation_prefix(permit.session()).is_none(),
            "Saving requires document access"
        );
        Ok(())
    }

    pub(super) fn edit_root(
        &self,
        doc: &Document,
        author: &str,
        request_id: &str,
    ) -> Result<Option<String>, Failure> {
        let denied = || Failure {
            message:
                "Edit access changed. Check the current document and variation request prefix."
                    .into(),
            revision: doc.revision,
            conflicts: vec![],
        };
        let live = self.live.lock();
        let claim = live
            .variations
            .get(author)
            .filter(|claim| claim.valid(doc, author));
        let permit = match &self.authority {
            Authority::Local => None,
            Authority::Review => return Err(denied()),
            Authority::Edit { permit, prefix } => {
                if prefix.as_deref() != claim.map(|c| c.prefix.as_str()) {
                    return Err(denied());
                }
                if !permit.valid()
                    || (permit.session() != author
                        && !(permit.variation().is_none()
                            && author.strip_suffix("-direction") == Some(permit.session())))
                {
                    return Err(denied());
                }
                Some(permit)
            }
        };
        match claim {
            Some(claim)
                if request_id.starts_with(&claim.prefix)
                    && permit.is_none_or(|p| p.same_generation(&claim.allowed)) =>
            {
                Ok(Some(claim.root.clone()))
            }
            None if !request_id.starts_with("ink-var:")
                && permit.is_none_or(|p| p.variation().is_none()) =>
            {
                Ok(None)
            }
            _ => Err(denied()),
        }
    }
}
