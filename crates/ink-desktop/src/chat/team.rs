//! A lead proposes work. Only Ink assigns plan and child IDs and grants access.
use ink_provider::Provider;
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Access {
    #[default]
    Off,
    Review,
    Propose,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Queued,
    Running,
    Blocked,
    Failed,
    Stopped,
    Completed,
}

pub(super) struct Task {
    pub name: String,
    pub prompt: String,
    pub provider: Provider,
    pub access: Access,
    pub after: Vec<usize>,
    pub status: Status,
    pub child: Option<u64>,
    requested: Access,
    pub reviewing: Option<String>,
    pub reviewed: Vec<(String, u64)>,
    pub problem: Option<&'static str>,
}

impl Task {
    pub fn reports(&self) -> impl Iterator<Item = u64> + '_ {
        self.reviewed.iter().map(|(_, child)| *child).chain(
            self.child
                .filter(|id| !self.reviewed.iter().any(|(_, done)| done == id)),
        )
    }

    pub fn next_review<'a>(&self, versions: &'a [String]) -> Option<&'a String> {
        versions
            .iter()
            .find(|key| !self.reviewed.iter().any(|(done, _)| done == *key))
    }
}

pub(super) struct Plan {
    pub id: u64,
    pub context: String,
    pub tasks: Vec<Task>,
    pub notice: Option<String>,
    scope: Access,
    approved: bool,
    missing: bool,
}

pub(super) struct Progress {
    pub done: usize,
    pub status: Status,
    pub active: bool,
}

impl Plan {
    pub fn progress(&self) -> Progress {
        use Status::*;
        let has = |status| self.tasks.iter().any(|task| task.status == status);
        let status = [Failed, Running, Queued, Stopped, Blocked]
            .into_iter()
            .find(|&status| has(status))
            .unwrap_or(Completed);
        Progress {
            done: self
                .tasks
                .iter()
                .filter(|task| task.status == Completed)
                .count(),
            status,
            active: has(Running) || has(Queued) || has(Blocked),
        }
    }

    pub fn pause(&mut self, reason: &str) {
        self.approved = false;
        self.notice = Some(reason.into());
    }

    pub fn restrict(&mut self, index: usize, level: Access) {
        let task = &mut self.tasks[index];
        task.requested = task.requested.min(level);
        task.access = level;
        if task.status == Status::Running {
            task.status = Status::Queued;
        }
        let notice = format!("Canvas access changed for {}.", task.name);
        self.pause(&notice);
    }

    pub fn can_approve(&self) -> bool {
        !self.approved && !self.missing
    }

    pub fn approved(&self) -> bool {
        self.approved
    }

    pub fn approve(&mut self, id: u64) -> bool {
        if self.id != id || !self.can_approve() {
            return false;
        }
        self.approved = true;
        self.notice = None;
        true
    }

    /// Return the conversations whose current attempts must be cancelled by the tab.
    pub fn refresh(&mut self, providers: &[Provider], access: Access) -> Vec<u64> {
        let mut stop = Vec::new();
        if self.tasks.iter().all(|t| t.status == Status::Completed) {
            return stop;
        }
        let mut changes = Vec::new();
        let mut missing = false;
        if self.scope != access {
            self.scope = access;
            changes.push("Canvas access changed.".to_owned());
        }
        for task in &mut self.tasks {
            if task.status == Status::Completed {
                continue;
            }
            let provider = providers.iter().find(|p| p.id == task.provider.id);
            let next = task.requested.min(access);
            if provider == Some(&task.provider) && next == task.access {
                continue;
            }
            task.access = next;
            match provider {
                None => {
                    missing = true;
                    changes.push(format!("{} is unavailable.", task.provider.name));
                }
                Some(p) if p != &task.provider => {
                    changes.push(format!("Provider settings changed for {}.", task.name));
                    task.provider = p.clone();
                }
                Some(_) => {}
            }
            if task.status == Status::Running {
                stop.extend(task.child);
                task.status = Status::Queued;
            }
        }
        if self.missing && !missing {
            changes.push("Providers are available again.".to_owned());
        }
        self.missing = missing;
        if !changes.is_empty() {
            self.notice = Some(changes.join(" "));
            self.approved = false;
        }
        stop
    }

    pub fn start(
        &mut self,
        index: usize,
        child: u64,
        providers: &[Provider],
        access: Access,
    ) -> bool {
        if !self.approved
            || self.scope != access
            || self.tasks.iter().any(|t| {
                t.child == Some(child)
                    || (t.status != Status::Completed && !providers.contains(&t.provider))
            })
        {
            return false;
        }
        let Some(task) = self.tasks.get_mut(index) else {
            return false;
        };
        if task.status != Status::Queued || task.access > access {
            return false;
        }
        task.problem = None;
        task.reviewing = None;
        task.status = Status::Running;
        task.child = Some(child);
        true
    }

    pub fn evaluate(&mut self, index: usize, child: u64, delivered: bool, versions: &[String]) {
        let task = &mut self.tasks[index];
        if task.status != Status::Running || task.child != Some(child) {
            return;
        }
        let mut valid = delivered;
        if let Some(key) = task.reviewing.take() {
            task.reviewed.retain(|(done, _)| versions.contains(done));
            if !versions.contains(&key) {
                valid = false;
                task.problem = Some("The preview changed or expired. Review the current version.");
            } else if valid {
                task.reviewed.push((key, child));
                if task.next_review(versions).is_some() {
                    task.status = Status::Queued;
                    return;
                }
            }
        }
        if !valid && task.problem.is_none() {
            task.problem = Some("No result to verify. Open the task or retry it.");
        }
        self.finish(child, valid);
    }

    pub fn finish(&mut self, child: u64, success: bool) {
        let Some(task) = self
            .tasks
            .iter_mut()
            .find(|task| task.child == Some(child) && task.status == Status::Running)
        else {
            return;
        };
        task.status = if success {
            Status::Completed
        } else {
            Status::Failed
        };
        if success {
            for index in 0..self.tasks.len() {
                if self.tasks[index].status == Status::Blocked && self.ready(index) {
                    self.tasks[index].status = Status::Queued;
                }
            }
        }
    }

    pub fn ready(&self, index: usize) -> bool {
        self.tasks[index]
            .after
            .iter()
            .all(|&i| self.tasks[i].status == Status::Completed)
    }

    pub fn stop(&mut self, index: usize) {
        if let Some(task) = self.tasks.get_mut(index)
            && matches!(
                task.status,
                Status::Running | Status::Queued | Status::Blocked
            )
        {
            task.status = Status::Stopped;
        }
    }

    pub fn stop_all(&mut self) {
        for i in 0..self.tasks.len() {
            self.stop(i);
        }
    }

    pub fn retry(&mut self, index: usize) -> bool {
        if !self.approved
            || !self
                .tasks
                .get(index)
                .is_some_and(|t| matches!(t.status, Status::Failed | Status::Stopped))
        {
            return false;
        }
        self.tasks[index].status = if self.ready(index) {
            Status::Queued
        } else {
            Status::Blocked
        };
        true
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    context: String,
    tasks: Vec<Assignment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    name: String,
    prompt: String,
    provider: String,
    access: Access,
    #[serde(default)]
    after: Vec<String>,
    #[serde(default)]
    reviews: Option<Reviews>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reviews {
    components: String,
    accessibility: String,
}

const FENCE: &str = "```ink-team";
const MAX_TASKS: usize = 8;

pub(super) fn instructions(providers: &[Provider], access: Access) -> String {
    let available: Vec<_> = providers
        .iter()
        .map(|p| json!({"id": p.id, "name": p.name, "model": p.model}))
        .collect();
    let allowed = match access {
        Access::Off => "off (no canvas tools)",
        Access::Review => "off, review (inspection)",
        Access::Propose => "off, review (inspection), propose (stage edits for approval)",
        Access::Edit => {
            "off, review (inspection), propose (stage edits for approval), edit (change the canvas at once)"
        }
    };
    format!(
        r#"Plan only. Do not start agents or edit the design. Briefly explain the plan, then end with a single JSON block in this format:
{FENCE}
{{"context":"Design context shared with the whole team","tasks":[{{"name":"Agent name","provider":"provider ID","access":"off","prompt":"Specific task","after":[]}}]}}
```
For design followed by component and accessibility checks, add "reviews":{{"components":"provider ID","accessibility":"provider ID"}} to a propose task. Ink expands both review-only steps before approval. Review each preview separately, inspect it with Ink and report findings even if no changes are needed.
Use 1–{MAX_TASKS} uniquely named agents including reviews. Each after list names earlier agents whose results this task needs. Independent tasks run concurrently. Make any final verification depend on the agent making the change. It checks that agent's preview, or the canvas after a direct edit. Give agents that edit at the same time separate frames. Use minimum access. Allowed values are {allowed}. Use only these configured providers: {}"#,
        serde_json::Value::Array(available)
    )
}

fn split(reply: &str) -> Option<(&str, &str)> {
    let (text, rest) = reply.split_once(FENCE)?;
    (text.is_empty() || text.ends_with('\n')).then_some((text.trim_end(), rest))
}

pub(super) fn visible_reply(reply: &str) -> &str {
    split(reply).map_or(reply, |(text, _)| text)
}

pub(super) fn parse(
    reply: &str,
    plan_id: u64,
    providers: &[Provider],
    access: Access,
) -> Result<Option<Plan>, String> {
    let Some((_, rest)) = split(reply) else {
        return Ok(None);
    };
    let body = rest
        .trim_end()
        .strip_suffix("\n```")
        .ok_or("The team plan is incomplete.")?;
    let proposal: Proposal =
        serde_json::from_str(body).map_err(|_| "The provider returned an invalid team plan.")?;
    if proposal.tasks.is_empty() || proposal.tasks.len() > MAX_TASKS {
        return Err(format!("A team needs 1–{MAX_TASKS} tasks."));
    }
    if proposal.context.trim().is_empty() || proposal.context.len() > 4096 {
        return Err("Ask for a short description of the shared design context.".into());
    }
    // Resolving against the prefix also excludes self-dependencies and cycles.
    let mut tasks: Vec<Task> = Vec::new();
    let mut expanded = Vec::new();
    for mut spec in proposal.tasks {
        let reviews = spec.reviews.take();
        let name = spec.name.trim().to_owned();
        if reviews.is_some() && (spec.access != Access::Propose || access < Access::Propose) {
            return Err("Design reviews need permission to propose edits.".into());
        }
        expanded.push(spec);
        if let Some(reviews) = reviews {
            let components = format!("{name} components");
            for (title, provider, prompt, after) in [
                (
                    components.clone(),
                    reviews.components,
                    "Inspect the proposal for component reuse, detached instances and inconsistent overrides. Report findings or confirm no changes are needed.",
                    vec![name.clone()],
                ),
                (
                    format!("{name} accessibility"),
                    reviews.accessibility,
                    "Inspect the proposal for contrast, readability, focus order and target size. State what you could not verify.",
                    vec![name, components],
                ),
            ] {
                expanded.push(Assignment {
                    name: title,
                    prompt: prompt.into(),
                    provider,
                    access: Access::Review,
                    after,
                    reviews: None,
                });
            }
        }
    }
    if expanded.len() > MAX_TASKS {
        return Err(format!("Use at most {MAX_TASKS} tasks including reviews."));
    }
    for spec in expanded {
        let name = spec.name.trim();
        if name.is_empty()
            || name.len() > 64
            || name.chars().any(char::is_control)
            || tasks.iter().any(|t| t.name.eq_ignore_ascii_case(name))
        {
            return Err("Each team member needs a short, unique name.".into());
        }
        if spec.prompt.trim().is_empty() || spec.prompt.len() > 4096 {
            return Err(format!("{name} needs a short task description."));
        }
        let provider = providers
            .iter()
            .find(|p| p.id == spec.provider)
            .ok_or_else(|| format!("{name} needs a configured provider."))?;
        let mut after = Vec::new();
        for dependency in spec.after {
            let index = tasks
                .iter()
                .position(|t| t.name == dependency)
                .ok_or_else(|| format!("{name} can only depend on earlier team members."))?;
            if !after.contains(&index) {
                after.push(index);
            }
        }
        tasks.push(Task {
            name: name.into(),
            prompt: spec.prompt,
            provider: provider.clone(),
            access: spec.access.min(access),
            requested: spec.access,
            status: if after.is_empty() {
                Status::Queued
            } else {
                Status::Blocked
            },
            after,
            child: None,
            reviewed: vec![],
            reviewing: None,
            problem: None,
        });
    }
    Ok(Some(Plan {
        id: plan_id,
        context: proposal.context,
        tasks,
        scope: access,
        notice: None,
        approved: false,
        missing: false,
    }))
}
