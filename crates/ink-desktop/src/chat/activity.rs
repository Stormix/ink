use ink_agent::ChatCall;
use ink_provider::{AgentRun, Event, Status, ToolCall, Usage};

#[derive(Default)]
pub(super) struct Activity {
    pub usage: Option<Usage>,
    rows: Vec<Row>,
    adapter_count: usize,
}

#[derive(PartialEq)]
enum Source {
    Provider,
    Adapter,
    Both,
}

#[derive(Default)]
pub(super) struct Timing {
    pub started: Option<std::time::Instant>,
    pub ended: Option<std::time::Instant>,
}

impl Timing {
    fn observe(&mut self, status: Status) {
        match status {
            Status::Running if self.ended.is_none() => {
                self.started.get_or_insert_with(std::time::Instant::now);
            }
            Status::Completed | Status::Failed | Status::Stopped => {
                self.ended.get_or_insert_with(std::time::Instant::now);
            }
            Status::Pending | Status::Running => {}
        }
    }
}

pub(super) struct Row {
    pub timing: Timing,
    pub offset: usize,
    pub event: Event,
    source: Source,
}

impl Row {
    pub fn agent(&self) -> Option<&AgentRun> {
        match &self.event {
            Event::Agent(agent) => Some(agent),
            _ => None,
        }
    }

    pub fn tool(&self) -> Option<&ToolCall> {
        match &self.event {
            Event::Tool(tool) => Some(tool),
            _ => None,
        }
    }
}

impl Activity {
    pub fn last_tool(&self) -> Option<&str> {
        let call = self.rows.iter().rev().find_map(Row::tool)?;
        let name = call.name.rsplit(['.', ':', '/']).next()?;
        Some(name.strip_prefix("mcp__ink__").unwrap_or(name))
    }

    pub fn update(&mut self, offset: usize, mut event: Event) {
        if let Event::Usage(u) = event {
            self.usage = Some(u);
            return;
        }
        let existing = self
            .rows
            .iter_mut()
            .find(|row| row.source != Source::Adapter && row.event.same_row(&event));
        if let Some(row) = existing {
            if let Event::Tool(call) = &mut event {
                row.timing.observe(call.status);
                call.duration_ms = call.duration_ms.or_else(|| row.tool()?.duration_ms);
            }
            row.event = event;
        } else if let Event::Tool(call) = event {
            self.call(offset, call, Source::Provider);
        } else {
            self.rows.push(Row {
                offset,
                event,
                timing: Timing::default(),
                source: Source::Provider,
            });
        }
    }

    pub fn record(&mut self, offset: usize, c: ChatCall) {
        if self.adapter_count >= 128 {
            return;
        }
        self.adapter_count += 1;
        self.call(
            offset,
            ToolCall {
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
            },
            Source::Adapter,
        );
    }

    fn call(&mut self, offset: usize, mut call: ToolCall, source: Source) {
        // CLIs may assign their own call IDs. Pair each adapter report only once.
        let other = if source == Source::Adapter {
            Source::Provider
        } else {
            Source::Adapter
        };
        let matching = self.rows.iter_mut().find(|row| {
            row.source == other
                && row.tool().is_some_and(|prior| {
                    let (tool, adapter) = if source == Source::Adapter {
                        (prior, &call)
                    } else {
                        (&call, prior)
                    };
                    let name = tool.name.rsplit(['.', ':', '/']).next().unwrap_or_default();
                    name == adapter.name || name.strip_prefix("mcp__ink__") == Some(&adapter.name)
                })
        });
        if let Some(row) = matching {
            row.source = Source::Both;
            row.timing.observe(call.status);
            if source == Source::Provider {
                call.duration_ms = call.duration_ms.or_else(|| row.tool()?.duration_ms);
                row.event = Event::Tool(call);
            } else if let Event::Tool(tool) = &mut row.event {
                tool.duration_ms = tool.duration_ms.or(call.duration_ms);
            }
        } else {
            let mut timing = Timing::default();
            timing.observe(call.status);
            self.rows.push(Row {
                offset,
                timing,
                event: Event::Tool(call),
                source,
            });
        }
    }

    pub fn groups(&self) -> impl Iterator<Item = &[Row]> {
        self.rows.chunk_by(|a, b| {
            a.offset == b.offset
                && std::mem::discriminant(&a.event) == std::mem::discriminant(&b.event)
        })
    }

    pub fn agents(&self) -> impl Iterator<Item = &AgentRun> {
        self.rows.iter().filter_map(Row::agent)
    }

    pub fn stop(&mut self) {
        let stop = |status: &mut Status| {
            if matches!(status, Status::Running | Status::Pending) {
                *status = Status::Stopped;
            }
        };
        for row in &mut self.rows {
            match &mut row.event {
                Event::Tool(call) => {
                    stop(&mut call.status);
                    row.timing.observe(call.status);
                }
                Event::Agent(agent) => stop(&mut agent.status),
                Event::Plan(steps) => steps.iter_mut().for_each(|step| stop(&mut step.status)),
                Event::Usage(_) | Event::Steered => {}
            }
        }
    }
}
