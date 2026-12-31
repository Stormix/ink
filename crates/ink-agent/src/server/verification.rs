//! Per-connection evidence. Rendering an image does not establish that somebody looked at it.
use super::*;
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub struct Verification {
    pub document_id: String,
    pub revision: u64,
    pub checked_at: u64,
    pub root: String,
    pub label: String,
    pub layout_issues: Option<usize>,
    pub tests_failed: usize,
    pub lint_findings: Option<usize>,
    pub skipped: usize,
    pub captured: Option<u64>,
    pub reviewed: bool,
    pub stale: bool,
}

fn root<'a>(snapshot: &'a Snapshot, mut id: &'a str) -> Option<&'a str> {
    while let Some(parent) = snapshot.scene.get(id)?.parent.as_deref() {
        id = parent;
    }
    Some(id)
}

impl Verification {
    pub fn current(&self, snapshot: &Snapshot) -> bool {
        if self.document_id != snapshot.document.id
            || self.stale
            || !snapshot.document.nodes.contains_key(&self.root)
        {
            return false;
        }
        let mut next = self.checked_at;
        for change in snapshot
            .changes
            .iter()
            .filter(|c| c.revision > self.checked_at)
        {
            if change.revision != next + 1 {
                return false;
            }
            // Undo and missing history cannot prove that shared styles were untouched.
            if snapshot
                .history
                .iter()
                .find(|e| e.revision == change.revision)
                .is_none_or(|e| e.shared_appearance)
            {
                return false;
            }
            if change.affected.is_empty() && !change.author.ends_with("-direction") {
                return false;
            }
            for key in &change.affected {
                let Some(frame) = root(snapshot, key) else {
                    return false;
                };
                if frame == self.root
                    || snapshot
                        .document
                        .nodes
                        .get(frame)
                        .is_none_or(|n| n.component)
                    || snapshot
                        .document
                        .nodes
                        .get(key)
                        .is_some_and(|n| n.component)
                {
                    return false;
                }
            }
            next = change.revision;
        }
        next == snapshot.document.revision
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    node_id: String,
    revision: u64,
}

impl Member {
    fn checks(&self) -> MutexGuard<'_, Vec<Verification>> {
        self.verification
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn reviewed(&self, review: Review) -> Result<Value, Fault> {
        let snapshot = self.owner().snapshot();
        let mut checks = self.checks();
        let item = checks
            .iter_mut()
            .find(|c| {
                c.root == review.node_id
                    && c.captured == Some(review.revision)
                    && c.current(&snapshot)
            })
            .ok_or_else(|| {
                Fault::new(
                    "conflict",
                    "Capture this frame again before reporting a review.",
                )
            })?;
        item.reviewed = true;
        Ok(json!({"verification":[item]}))
    }

    pub(super) fn track(&self, method: &str, value: &mut Value) {
        if !value.is_object()
            || value["proposal"].is_object()
            || value["proposal_version"].is_string()
        {
            return;
        }
        let change = &value["change"];
        let revision = change["revision"].as_u64();
        if revision.is_none() && !matches!(method, "document" | "lint" | "capture") {
            return;
        }
        let snapshot = self.owner().snapshot();
        let mut checks = self.checks();
        if let Some(revision) = revision {
            let Some(entry) = snapshot.changes.iter().find(|c| {
                c.revision == revision
                    && c.author == self.session
                    && change["request_id"] == c.request_id
            }) else {
                return;
            };
            for id in &entry.affected {
                let Some(key) = root(&snapshot, id) else {
                    continue;
                };
                if checks
                    .iter()
                    .any(|c| c.root == key && c.revision >= revision)
                {
                    continue;
                }
                checks.retain(|c| c.root != key);
                if checks.len() >= 40 {
                    checks.remove(0);
                }
                checks.push(Verification {
                    document_id: snapshot.document.id.clone(),
                    checked_at: revision,
                    revision,
                    root: key.into(),
                    label: entry.label.chars().take(100).collect(),
                    layout_issues: value["layout_issues"].as_array().map(Vec::len),
                    tests_failed: value["tests_failed"].as_array().map_or(0, Vec::len),
                    ..Default::default()
                });
            }
        }
        let at = value["revision"].as_u64();
        let mut report = Vec::new();
        for check in checks.iter_mut() {
            if revision.is_some_and(|r| r != check.revision) {
                continue;
            }
            if at.is_some_and(|v| v < check.revision) || snapshot.document.revision < check.revision
            {
                continue;
            }
            let now = at == Some(snapshot.document.revision);
            let covers = |picture: &Value| {
                picture["png"].is_string()
                    && (picture["node_id"] == check.root
                        || (picture["node_id"].is_null()
                            && snapshot
                                .document
                                .nodes
                                .get(&check.root)
                                .is_some_and(|n| picture["page_id"] == n.page_id)))
            };
            let captured = now
                && method == "capture"
                && (covers(value)
                    || value["captures"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(covers)));
            let linted = now
                && method == "lint"
                && value["roots"]
                    .as_array()
                    .is_some_and(|a| a.is_empty() || a.iter().any(|r| r == &check.root));
            if !check.current(&snapshot) {
                check.stale = true;
                check.captured = None;
                check.reviewed = false;
                if (captured || linted) && snapshot.document.nodes.contains_key(&check.root) {
                    check.checked_at = snapshot.document.revision;
                    check.stale = false;
                    check.layout_issues = None;
                    check.tests_failed = 0;
                    check.lint_findings = None;
                    check.skipped = 0;
                }
            }
            if !check.stale {
                if captured {
                    check.captured = at;
                    if let Some(count) = value["layout_issues"]["count"].as_u64() {
                        check.layout_issues = Some(count as usize);
                    }
                }
                if linted {
                    check.lint_findings = value["findings"].as_array().map(|items| {
                        items
                            .iter()
                            .filter(|item| {
                                item["id"].as_str().and_then(|id| root(&snapshot, id))
                                    == Some(check.root.as_str())
                            })
                            .count()
                    });
                    check.skipped = value["coverage"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|c| !c["skipped"].is_null())
                        .count();
                }
            }
            if method == "document"
                && let Some(id) = value["root"].as_str()
                && id != check.root
            {
                continue;
            }
            report.push(check.clone());
        }
        if !report.is_empty() {
            value["verification"] = json!(report);
        }
    }
}
