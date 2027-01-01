//! Receipts for the editable handoff. Never persist a grant, program or image.
use ink_agent::{ChatCall, Verification};
use ink_owner::Snapshot;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Hash, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Recovery {
    pub checks: Vec<Verification>,
    pub revisions: Vec<u64>,
    pub uncertain: bool,
    pub text_only: bool,
    pub inspected: bool,
    pub interrupted: bool,
    pub lineage: Option<u64>,
    follow_up: Option<String>,
}

impl Recovery {
    pub fn new(text_only: bool, interrupted: bool) -> Self {
        Self {
            text_only,
            interrupted,
            ..Default::default()
        }
    }

    pub fn record(&mut self, call: &ChatCall) {
        if !call.failed
            && matches!(
                call.name.as_str(),
                "get_state" | "inspect" | "capture" | "lint" | "get_node"
            )
        {
            self.inspected = true;
        }
        if call.output == "outcome_unknown" {
            self.uncertain = true;
        }
        if matches!(call.name.as_str(), "capture" | "comment" | "lint") {
            if call.failed {
                self.follow_up = Some(call.name.clone());
            } else if self.follow_up.as_deref() == Some(&call.name) {
                self.follow_up = None;
            }
        }
        for item in &call.verification {
            if matches!(call.name.as_str(), "execute" | "apply" | "undo" | "redo") {
                self.confirm(item.revision);
            }
            if !self.revisions.contains(&item.revision) {
                continue;
            }
            self.checks.retain(|c| c.root != item.root);
            if self.checks.len() >= 40 {
                self.checks.remove(0);
            }
            self.checks.push(item.clone());
        }
    }

    pub fn confirm(&mut self, revision: u64) {
        if !self.revisions.contains(&revision) {
            if self.revisions.len() >= 40 {
                self.revisions.remove(0);
            }
            self.revisions.push(revision);
        }
    }

    pub fn restore(&mut self, lineage: Option<u64>) {
        if !self.revisions.is_empty() && (lineage.is_none() || self.lineage != lineage) {
            self.uncertain = true;
            for check in &mut self.checks {
                check.stale = true;
            }
        }
    }

    pub fn needs_review(&self) -> bool {
        self.uncertain || self.interrupted || !self.revisions.is_empty()
    }

    pub fn describe(&self, snapshot: Option<&Snapshot>, handoff: bool) -> String {
        let mut lines = Vec::new();
        if self.uncertain || self.interrupted {
            lines.push("The connection ended before Ink could confirm every step. Inspect the design before retrying.".into());
        }
        for rev in self.revisions.iter().rev().take(8) {
            if snapshot.is_some_and(|s| s.history.iter().any(|e| e.revision == *rev && e.undone)) {
                lines.push(format!(
                    "Revision {rev} was undone. Inspect before reapplying."
                ));
                continue;
            }
            let mut found = false;
            for check in self.checks.iter().filter(|c| c.revision == *rev) {
                found = true;
                let mut status = Vec::new();
                if check.stale || snapshot.is_some_and(|s| !check.current(s)) {
                    status.push("Design changed. Check again".into());
                } else {
                    if let Some(n) = check.layout_issues {
                        status.push(format!("Layout issues {n}"));
                    }
                    if check.tests_failed > 0 {
                        status.push(format!("Failed tests {}", check.tests_failed));
                    }
                    status.push(match check.lint_findings {
                        None => "Lint pending".into(),
                        Some(n) => format!("Lint findings {n}"),
                    });
                    if check.skipped > 0 {
                        status.push(format!("Skipped checks {}", check.skipped));
                    }
                    status.push(
                        if self.text_only {
                            "Visual review unavailable"
                        } else if check.reviewed {
                            "Agent reported visual review"
                        } else if check.captured.is_some() {
                            "Captured, review pending"
                        } else {
                            "Capture pending"
                        }
                        .into(),
                    );
                }
                let checks = status.join(" · ");
                lines.push(if handoff {
                    format!(
                        "Applied at revision {rev}\n{}\n{checks}\nFrame {}",
                        check.label, check.root
                    )
                } else {
                    format!("{} · r{rev} · {checks}", check.label)
                });
            }
            if !found {
                let state =
                    if snapshot.is_some_and(|s| !s.history.iter().any(|e| e.revision == *rev)) {
                        "Inspect the current design"
                    } else {
                        "Check the result"
                    };
                lines.push(format!("Applied at revision {rev} · {state}"));
            }
        }
        if let Some(step) = &self.follow_up
            && !self.revisions.is_empty()
            && !snapshot.is_some_and(|s| {
                s.history
                    .iter()
                    .any(|e| self.revisions.contains(&e.revision) && e.undone)
            })
        {
            lines.push(format!(
                "Retry only the failed {step} step. Keep the applied edits."
            ));
        }
        lines.join("\n")
    }
}
