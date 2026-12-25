use ink_agent::{ChatCall, Proposal};
use ink_provider::{AgentRun, Event, Status, Step, ToolCall, Usage};
use rune::{Image, ImageCache};

pub(super) struct Change {
    pub proposal: Proposal,
    pub original: Image,
    pub proposed: Image,
    pub decision: Decision,
}
pub(super) enum Decision {
    Pending,
    Applied(u64),
    Declined,
    Failed(String),
}
impl Change {
    pub fn new(proposal: Proposal, images: &ImageCache) -> Self {
        Self {
            original: images.load(proposal.original.clone()),
            proposed: images.load(proposal.proposed.clone()),
            proposal,
            decision: Decision::Pending,
        }
    }
    pub fn decide(&mut self, apply: bool) {
        if !matches!(self.decision, Decision::Pending) {
            return;
        }
        let result = if apply {
            self.proposal.apply().map(Decision::Applied)
        } else {
            self.proposal.decline().map(|_| Decision::Declined)
        };
        self.decision = result.unwrap_or_else(|e| Decision::Failed(e.to_string()));
    }
}

#[derive(Default)]
pub(super) struct Activity {
    pub steps: Vec<Step>,
    pub agents: Vec<AgentRun>,
    pub usage: Option<Usage>,
    tools: Vec<ToolCall>,
    adapter: Vec<ToolCall>,
}
impl Activity {
    pub fn update(&mut self, event: Event) {
        match event {
            Event::Usage(u) => self.usage = Some(u),
            Event::Plan(p) => self.steps = p,
            Event::Agent(a) => {
                if let Some(row) = self.agents.iter_mut().find(|row| row.id == a.id) {
                    *row = a
                } else {
                    self.agents.push(a)
                }
            }
            Event::Tool(c) => {
                if let Some(row) = self.tools.iter_mut().find(|row| row.id == c.id) {
                    *row = c
                } else {
                    self.tools.push(c)
                }
            }
        }
    }
    pub fn record(&mut self, c: ChatCall) {
        if self.adapter.len() < 128 {
            self.adapter.push(ToolCall {
                id: format!("adapter-{}", self.adapter.len()),
                name: c.name,
                input: c.input,
                output: c.output,
                duration_ms: Some(c.duration_ms),
                status: if c.failed {
                    Status::Failed
                } else {
                    Status::Completed
                },
                ..Default::default()
            })
        }
    }
    pub fn calls(&self) -> Vec<&ToolCall> {
        // CLIs may assign their own call IDs. Match each report at most once.
        let mut rows: Vec<_> = self.tools.iter().collect();
        let mut paired = vec![false; rows.len()];
        for call in &self.adapter {
            let matched = self.tools.iter().enumerate().position(|(i, tool)| {
                let name = tool.name.rsplit(['.', ':', '/']).next().unwrap_or_default();
                !paired[i]
                    && (name == call.name || name.strip_prefix("mcp__ink__") == Some(&call.name))
            });
            if let Some(i) = matched {
                paired[i] = true
            } else {
                rows.push(call)
            }
        }
        rows
    }
    pub fn stop(&mut self) {
        for status in self
            .tools
            .iter_mut()
            .map(|t| &mut t.status)
            .chain(self.agents.iter_mut().map(|a| &mut a.status))
            .chain(self.steps.iter_mut().map(|s| &mut s.status))
        {
            if matches!(status, Status::Running | Status::Pending) {
                *status = Status::Stopped
            }
        }
    }
}
