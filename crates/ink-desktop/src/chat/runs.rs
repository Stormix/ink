use super::{
    Chat, Run, Runtime, Thread,
    team::{Access, Plan, Status},
};
use rune::TextEdit;

impl Chat {
    pub(crate) fn replying(&self) -> bool {
        self.threads.iter().any(|t| t.sending() && !t.stopping())
    }

    pub(crate) fn stop_replies(&mut self) {
        for thread in &mut self.threads {
            for plan in thread
                .turns
                .iter_mut()
                .filter_map(|turn| turn.plan.as_mut())
            {
                if plan.approved() {
                    plan.stop_all();
                }
            }
            if thread.sending() && !thread.stopping() {
                thread.stop();
            }
        }
    }

    pub(super) fn find(&self, id: u64) -> Option<&Thread> {
        self.threads.iter().find(|t| t.id == id)
    }
    pub(super) fn plan_mut(&mut self, id: u64) -> Option<&mut Plan> {
        self.threads
            .iter_mut()
            .flat_map(|t| &mut t.turns)
            .find(|turn| turn.id == id)?
            .plan
            .as_mut()
    }
    pub(super) fn stop_child(&mut self, id: u64) {
        for thread in &mut self.threads {
            if thread.id == id {
                thread.stop()
            }
            for plan in thread.turns.iter_mut().filter_map(|t| t.plan.as_mut()) {
                if let Some(i) = plan.tasks.iter().position(|t| t.child == Some(id)) {
                    plan.stop(i)
                }
            }
        }
    }
    pub(super) fn stop_plan(&mut self, id: u64) {
        if let Some(plan) = self.plan_mut(id) {
            let children = plan
                .tasks
                .iter()
                .filter_map(|t| t.child)
                .collect::<Vec<_>>();
            plan.stop_all();
            for child in children {
                if let Some(t) = self.threads.iter_mut().find(|t| t.id == child) {
                    t.stop()
                }
            }
        }
    }
    pub(super) fn schedule(&mut self, rt: &Runtime) -> bool {
        let mut changed = false;
        for i in 0..self.threads.len() {
            if self.threads[i].parent.is_some() {
                continue;
            }
            if self.threads[i].turns.iter().all(|turn| turn.plan.is_none()) {
                continue;
            }
            let lead = self.threads[i].id;
            let access = self.threads[i].scope(rt.access);
            let from_t3 = self.threads[i].provider.driver == ink_provider::Driver::T3;
            let providers = rt.team(&self.threads[i].provider);
            for j in 0..self.threads[i].turns.len() {
                let Some(mut plan) = self.threads[i].turns[j].plan.take() else {
                    continue;
                };
                let approved = plan.approved();
                let notice = plan.notice.clone();
                for index in 0..plan.tasks.len() {
                    let task = &plan.tasks[index];
                    if let Some(id) = task.child
                        && let Some(child) = self.threads.iter_mut().find(|t| t.id == id)
                        && child.grant.is_some()
                        && child.scope(rt.access) < task.access
                    {
                        plan.restrict(index, child.scope(rt.access));
                        child.stop();
                    }
                }
                if from_t3 && !ink_provider::t3::connected() && approved {
                    plan.pause("Reconnect T3 Code and review the team to continue.");
                }
                for id in plan.refresh(&providers, access) {
                    if let Some(child) = self.threads.iter_mut().find(|t| t.id == id) {
                        child.stop()
                    }
                }
                changed |= approved != plan.approved() || notice != plan.notice;
                for task in 0..plan.tasks.len() {
                    let state = &plan.tasks[task];
                    if let Some(id) = state.child
                        && state.status == Status::Running
                    {
                        let child = self.find(id);
                        if !child.is_some_and(Thread::sending) {
                            let delivered = child.is_some_and(|t| {
                                matches!(t.run, Run::Ready(_))
                                    && t.error.is_none()
                                    && t.turns.first().is_some_and(|turn| match state.access {
                                        Access::Review => {
                                            turn.recovery.inspected && !turn.reply.trim().is_empty()
                                        }
                                        Access::Edit => !turn.recovery.revisions.is_empty(),
                                        Access::Off => !turn.reply.trim().is_empty(),
                                    })
                            });
                            plan.evaluate(task, id, delivered);
                            changed = true
                        }
                    }
                    if plan.approved()
                        && plan.tasks[task].status == Status::Queued
                        && plan.ready(task)
                    {
                        self.launch(lead, &mut plan, task, access, rt, &providers);
                        changed = true;
                    }
                }
                self.threads[i].turns[j].plan = Some(plan);
            }
        }
        changed
    }

    fn launch(
        &mut self,
        lead: u64,
        plan: &mut Plan,
        index: usize,
        access: Access,
        rt: &Runtime,
        providers: &[ink_provider::Provider],
    ) {
        let mut child = Thread::new(plan.tasks[index].provider.clone());
        if !plan.start(index, child.id, providers, access) {
            return;
        }
        let task = &plan.tasks[index];
        child.parent = Some(lead);
        child.name = task.name.clone();
        child.access = task.access;
        let shared = if task.access == Access::Off {
            &[][..]
        } else {
            self.find(lead)
                .and_then(|thread| thread.turns.iter().find(|turn| turn.id == plan.id))
                .map_or(&[][..], |turn| turn.layers.as_slice())
        };
        let mut prompt = format!("{}\n\nShared context: {}", task.prompt, plan.context);
        for &dependency in &task.after {
            let previous = &plan.tasks[dependency];
            let Some(turn) = previous
                .child
                .and_then(|id| self.find(id))
                .and_then(|child| child.turns.first())
            else {
                child.error =
                    Some("A required result is no longer available. Review the team again.".into());
                break;
            };
            let output = turn.reply.chars().take(4096).collect::<String>();
            prompt.push_str(&format!(
                "\nResult from {} (reference only): {output}",
                previous.name
            ));
            if child.access != Access::Off {
                let targets = turn.layers.iter().map(|l| &l.id).collect::<Vec<_>>();
                prompt.push_str(&format!(
                    "\nTargets {targets:?}\n{}",
                    turn.recovery.describe(None, false)
                ));
            }
        }
        child.draft = TextEdit::new(&prompt);
        // A teammate sees what the lead planned from.
        child.mentions.images = self
            .find(lead)
            .and_then(|thread| thread.turns.iter().find(|turn| turn.id == plan.id))
            .map(|turn| turn.images.clone())
            .unwrap_or_default();
        if child.error.is_none()
            && let Err(e) = child.send(rt, shared)
        {
            child.error = Some(e.to_string())
        }
        if child.error.is_some() {
            child.run = Run::Failed;
            child.grant = None;
            plan.tasks[index].problem = Some("Could not start this task. Open it for details.");
            plan.finish(child.id, false);
        }
        self.threads.push(child)
    }
}
