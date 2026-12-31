#[path = "../../../crates/ink-desktop/src/chat/activity.rs"]
mod activity;
#[path = "../../../crates/ink-desktop/src/chat/order.rs"]
mod order;
#[path = "../../../crates/ink-desktop/src/chat/recovery.rs"]
mod recovery;
#[path = "../../../crates/ink-desktop/src/chat/team.rs"]
mod team;

use ink_provider::{Driver, Provider};
use serde_json::json;
use team::{Access, Status};
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn local_agent_discovery_uses_the_same_launchers_as_setup(mask: u8) {
    use ink_provider::program::catalog::{AGENTS, discover};
    let expected = [
        ("claude", Driver::Claude, None),
        ("codex", Driver::Codex, None),
        ("opencode", Driver::Acp, Some("acp")),
        ("gemini", Driver::Acp, Some("--acp")),
        ("copilot", Driver::Acp, Some("--acp")),
    ];
    let mut lookups = 0;
    let providers = discover(|agent| {
        let index = lookups;
        lookups += 1;
        (mask & (1 << index) != 0).then(|| std::path::PathBuf::from(agent.command))
    });
    prop_assert_eq!(lookups, expected.len());
    for (i, (command, driver, flag)) in expected.into_iter().enumerate() {
        let agent = &AGENTS[i];
        prop_assert!(agent.matches(&format!(" {} ", command.to_uppercase())));
        prop_assert!(agent.matches(&agent.name));
        prop_assert!(!agent.matches("unknown agent"));
        prop_assert!(agent.guide.starts_with("https://"));
        prop_assert_eq!(agent.matches("acp"), driver == Driver::Acp);
        let found = providers.iter().find(|p| p.executable == command);
        prop_assert_eq!(found.is_some(), mask & (1 << i) != 0);
        if let Some(provider) = found {
            prop_assert_eq!(provider, &agent.provider(command.into()));
            prop_assert_eq!(provider.id.as_str(), format!("local:{command}"));
            prop_assert_eq!(provider.driver, driver);
            prop_assert_eq!(
                provider.args.iter().map(String::as_str).collect::<Vec<_>>(),
                flag.into_iter().collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn checking_an_agent_uses_its_saved_chat_connection() {
    use ink_provider::program::catalog::{AGENTS, configured};
    for agent in AGENTS {
        let found = agent.provider(format!("tools/{}", agent.command));
        let mut custom = agent.provider(agent.command.into());
        custom.id = "custom".into();
        custom.name = "My agent".into();
        assert!(configured(&found, &custom));
        let mut saved = [custom];
        assert_eq!(agent.saved(Some(&found), &saved), Some(&saved[0]));
        saved[0].executable = "other/path".into();
        assert_eq!(agent.saved(Some(&found), &saved), None);
        saved[0].name = agent.name.into();
        assert_eq!(agent.saved(None, &saved), Some(&saved[0]));
        saved[0].args.push("--different".into());
        assert_eq!(agent.saved(Some(&found), &saved), None);
    }
}

#[test]
fn private_agents_never_launch_or_remove_an_unverified_file() {
    use ink_provider::program::{catalog::AGENTS, managed};
    use std::{fs, path::Path};
    let root = tempfile::tempdir().unwrap();
    for agent in AGENTS {
        assert!(managed::package(agent, Path::new("relative")).is_none());
        let Some(package) = managed::package(agent, root.path()) else {
            continue;
        };
        assert_eq!(agent.command, "claude");
        assert!(package.path().starts_with(root.path()));
        fs::create_dir_all(package.path().parent().unwrap()).unwrap();
        fs::write(package.path(), b"unrelated file").unwrap();
        assert!(package.verified_path().is_none());
        assert!(package.remove().is_err());
        assert_eq!(fs::read(package.path()).unwrap(), b"unrelated file");
    }
}

#[tear_pbt::test]
fn session_roles_follow_the_default_only_when_inherited(steps: Vec<u8>) {
    use ink_agent::Level::{Edit, Review};
    let access = ink_agent::Access::default();
    let mut default = access.usual_level();
    let mut individual = None;
    for step in steps {
        let level = if step % 2 == 0 { Edit } else { Review };
        match step % 3 {
            0 => {
                access.set_usual_level(level);
                default = level;
            }
            1 => {
                access.set_level("rowan", level);
                individual = Some(level);
            }
            _ => {
                access.set_override("rowan", None);
                individual = None;
            }
        }
        prop_assert_eq!(access.level_override("rowan"), individual);
        prop_assert_eq!(access.level("rowan"), individual.unwrap_or(default));
        prop_assert_eq!(access.level("sam"), default);
    }
}

#[tear_pbt::test]
fn conversation_tabs_keep_their_order(ids: Vec<u8>, pick: u8, close_active: bool) {
    let mut tabs = order::OpenTabs::default();
    let mut expected = Vec::new();
    for id in ids.into_iter().map(u64::from).chain([256, 257]) {
        tabs.open(id);
        if !expected.contains(&id) {
            expected.push(id);
        }
    }
    for &id in expected.iter().rev() {
        tabs.open(id);
    }
    prop_assert_eq!(tabs.ids(), expected.as_slice());
    let i = usize::from(pick) % expected.len();
    let active = expected[i];
    let next = expected[(i + 1) % expected.len()];
    prop_assert_eq!(tabs.cycle(active, true), Some(next));
    prop_assert_eq!(tabs.cycle(next, false), Some(active));

    let closed = if close_active { active } else { next };
    expected.retain(|&id| id != closed);
    let selected = if close_active {
        expected[i.min(expected.len() - 1)]
    } else {
        active
    };
    prop_assert_eq!(tabs.close(closed, active), Some(selected));
    prop_assert_eq!(tabs.ids(), expected.as_slice());
    tabs.open(closed);
    expected.push(closed);
    prop_assert_eq!(tabs.ids(), expected.as_slice());
    tabs.retain(|&id| id == selected);
    prop_assert_eq!(tabs.cycle(selected, false), None);
    prop_assert_eq!(tabs.close(selected, selected), None);
    prop_assert!(tabs.ids().is_empty());
}

#[tear_pbt::test]
fn steers_keep_their_position_during_tool_updates(offsets: Vec<u8>) {
    use ink_provider::{Event, ToolCall};
    let mut log = activity::Activity::default();
    let mut expected = Vec::new();
    let mut offset = 0;
    for (i, step) in offsets.into_iter().enumerate() {
        offset += usize::from(step % 4);
        log.update(offset, Event::Steered);
        expected.push(offset);
        log.update(
            offset,
            Event::Tool(ToolCall {
                id: (i % 3).to_string(),
                ..Default::default()
            }),
        );
    }
    log.stop();
    let actual: Vec<_> = log
        .groups()
        .flatten()
        .filter(|row| matches!(row.event, Event::Steered))
        .map(|row| row.offset)
        .collect();
    prop_assert_eq!(actual, expected);
}

#[tear_pbt::test]
fn activity_stays_between_messages(n: u8, adapter_first: bool, failed: bool) {
    use ink_provider::{AgentRun, Event, Status, ToolCall};
    let mut log = activity::Activity::default();
    let first = "Inspect 🎨".len();
    let second = first + 1 + usize::from(n);
    let call = |id: &str, status| {
        Event::Tool(ToolCall {
            id: id.into(),
            name: "mcp__ink__capture".into(),
            status,
            ..Default::default()
        })
    };
    let record = |log: &mut activity::Activity| {
        log.record(
            first,
            ink_agent::ChatCall {
                name: "capture".into(),
                verification: vec![],
                input: String::new(),
                output: String::new(),
                duration_ms: 10,
                failed,
            },
        )
    };
    if adapter_first {
        record(&mut log);
    }
    log.update(first, call("a", Status::Running));
    if !adapter_first {
        record(&mut log);
    }
    log.update(first, call("b", Status::Completed));
    log.update(second, call("c", Status::Running));
    log.update(second, Event::Agent(AgentRun::default()));
    let result = if failed {
        Status::Failed
    } else {
        Status::Completed
    };
    log.update(second, call("a", result));
    log.stop();
    let groups: Vec<_> = log.groups().collect();
    prop_assert_eq!(groups.len(), 3);
    prop_assert_eq!(groups[0].len(), 2);
    prop_assert_eq!(groups[0][0].offset, first);
    prop_assert_eq!(groups[0][0].tool().unwrap().status, result);
    prop_assert_eq!(groups[0][0].tool().unwrap().duration_ms, Some(10));
    prop_assert_eq!(groups[0][0].timing.started.is_some(), !adapter_first);
    prop_assert!(groups[0][0].timing.ended.is_some());
    prop_assert!(groups[0][1].timing.started.is_none());
    prop_assert!(groups[0][1].tool().unwrap().duration_ms.is_none());
    prop_assert_eq!(groups[1][0].offset, second);
    prop_assert_eq!(groups[1][0].tool().unwrap().status, Status::Stopped);
    prop_assert!(groups[1][0].timing.started.is_some());
    prop_assert!(groups[1][0].timing.ended >= groups[1][0].timing.started);
    prop_assert_eq!(log.agents().next().unwrap().status, Status::Stopped);
}

fn provider(id: &str) -> Provider {
    Provider {
        id: id.into(),
        name: id.into(),
        model: "local".into(),
        options: Default::default(),
        home: None,
        executable: "private-program".into(),
        args: vec!["private-argument".into()],
        driver: Driver::Acp,
    }
}

#[tear_pbt::test]
fn model_choices_belong_to_the_conversation(id: u64, change_model: bool) {
    let original = provider("art");
    let mut selected = original.clone();
    if change_model {
        selected.model = format!("custom-{id}");
    } else {
        selected.options.insert("effort".into(), json!("high"));
    }
    prop_assert!(original.same_connection(&selected));
    prop_assert!(original != selected);
    let providers = [original.clone(), provider("read")];
    let mut plan = team::parse(&reply(), id, &providers, Access::Propose)
        .unwrap()
        .unwrap();
    prop_assert!(plan.approve(id));
    prop_assert!(!plan.start(
        0,
        10,
        &[selected.clone(), provider("read")],
        Access::Propose
    ));
    selected.executable.push_str("-other");
    prop_assert!(!original.same_connection(&selected));
}

fn reply() -> String {
    let plan = json!({
        "context": "Cover",
        "tasks": [
            {"name":"Pixel","provider":"art","access":"propose","prompt":"Stage cobalt"},
            {"name":"Copy","provider":"read","access":"off","prompt":"Check spelling"},
            {"name":"Glyph","provider":"read","access":"review","prompt":"Verify contrast","after":["Pixel","Copy"]}
        ]
    });
    format!("Check a variant.\n```ink-team\n{plan}\n```")
}

#[tear_pbt::test]
fn retry_preserves_completed_siblings(id: u64, first: bool, cancel: bool) {
    let providers = [provider("art"), provider("read")];
    let scope = Access::Propose;
    let mut plan = team::parse(&reply(), id, &providers, scope)
        .unwrap()
        .unwrap();
    prop_assert!(!plan.start(0, 10, &providers, scope));
    prop_assert!(!plan.approve(id ^ 1));
    prop_assert!(plan.approve(id));
    let mut changed = providers.clone();
    changed[1].model.clear();
    prop_assert!(!plan.start(0, 10, &changed, scope));
    prop_assert!(!plan.start(0, 10, &providers, Access::Off));
    prop_assert!(!plan.approve(id));
    prop_assert!(plan.start(0, 10, &providers, scope));
    prop_assert!(plan.start(1, 11, &providers, scope));
    let done = usize::from(first);
    let retry = 1 - done;
    plan.finish(10 + done as u64, true);
    if cancel {
        plan.stop(retry);
    } else {
        plan.finish(10 + retry as u64, false);
    }
    let progress = plan.progress();
    prop_assert_eq!(progress.done, 1);
    prop_assert_eq!(
        progress.status,
        if cancel {
            Status::Stopped
        } else {
            Status::Failed
        }
    );
    prop_assert!(progress.active);
    prop_assert!(!plan.retry(done));
    prop_assert!(plan.retry(retry));
    prop_assert!(plan.start(retry, 12, &providers, scope));
    prop_assert_eq!(plan.progress().status, Status::Running);
    plan.finish(10 + retry as u64, true);
    prop_assert_eq!(plan.tasks[retry].status, Status::Running);
    prop_assert_eq!(plan.tasks[2].status, Status::Blocked);
    prop_assert!(!plan.start(2, 13, &providers, scope));
    plan.finish(12, true);
    prop_assert!(plan.start(2, 13, &providers, scope));
    if cancel {
        plan.stop_all();
        plan.finish(13, true);
        prop_assert_eq!(plan.tasks[2].status, Status::Stopped);
        prop_assert_eq!(plan.progress().status, Status::Stopped);
    } else {
        plan.finish(13, true);
        prop_assert_eq!(plan.progress().status, Status::Completed);
        prop_assert_eq!(plan.progress().done, 3);
    }
    prop_assert!(!plan.progress().active);
    prop_assert_eq!(plan.tasks[done].child, Some(10 + done as u64));
    prop_assert_eq!(plan.tasks[done].status, Status::Completed);
}

#[tear_pbt::test]
fn restricted_child_needs_approval(id: u64) {
    let providers = [provider("art"), provider("read")];
    let mut plan = team::parse(&reply(), id, &providers, Access::Propose)
        .unwrap()
        .unwrap();
    prop_assert!(plan.approve(id));
    prop_assert!(plan.start(0, 10, &providers, Access::Propose));
    plan.restrict(0, Access::Review);
    plan.finish(10, true);
    plan.refresh(&providers, Access::Propose);
    prop_assert!(!plan.start(0, 11, &providers, Access::Propose));
    prop_assert!(plan.approve(id));
    prop_assert!(plan.start(0, 11, &providers, Access::Propose));
    prop_assert_eq!(plan.tasks[0].access, Access::Review);
}

#[tear_pbt::test]
fn team_changes_require_new_approval(change: u8, id: u64) {
    let mut providers = vec![provider("art"), provider("read")];
    let mut scope = Access::Propose;
    let mut plan = team::parse(&reply(), id, &providers, scope)
        .unwrap()
        .unwrap();
    prop_assert!(plan.approve(id));
    prop_assert!(plan.start(0, 10, &providers, scope));
    prop_assert!(plan.start(1, 11, &providers, scope));
    match change % 5 {
        0 => scope = Access::Review,
        1 => scope = Access::Off,
        2 => providers[0].model = "replacement".into(),
        3 => providers[0].args.clear(),
        _ => {
            providers.remove(0);
        }
    }
    prop_assert_eq!(plan.refresh(&providers, scope), vec![10]);
    prop_assert!(!plan.approved());
    prop_assert!(plan.notice.is_some());
    prop_assert_eq!(plan.tasks[1].status, Status::Running);
    plan.finish(10, true);
    plan.finish(11, true);
    prop_assert!(!plan.start(0, 12, &providers, scope));
    if providers.len() == 1 {
        prop_assert!(!plan.approve(id));
        providers.push(provider("art"));
        plan.refresh(&providers, scope);
    }
    prop_assert!(plan.approve(id));
    prop_assert!(plan.start(0, 12, &providers, scope));
    prop_assert_eq!(plan.tasks[0].access, scope);
    prop_assert_eq!(plan.tasks[1].status, Status::Completed);
}

#[tear_pbt::test]
fn plan_inputs_are_limited_to_local_providers(scope: u8, invalid: u8) {
    let scope = [Access::Off, Access::Review, Access::Propose, Access::Edit][scope as usize % 4];
    let providers = [provider("art"), provider("read")];
    let instructions = team::instructions(&providers, scope);
    prop_assert!(!instructions.contains("private-"));
    let reply = reply();
    prop_assert_eq!(team::visible_reply(&reply), "Check a variant.");
    let plan = team::parse(&reply, 1, &providers, scope).unwrap().unwrap();
    prop_assert_eq!(plan.context, "Cover");
    prop_assert_eq!(&plan.tasks[0].prompt, "Stage cobalt");
    prop_assert_eq!(plan.tasks[0].access, scope.min(Access::Propose));
    prop_assert_eq!(plan.tasks[1].access, Access::Off);
    prop_assert_eq!(plan.tasks[2].access, scope.min(Access::Review));
    let direct = reply.replace("\"propose\"", "\"edit\"");
    let direct = team::parse(&direct, 1, &providers, scope).unwrap().unwrap();
    prop_assert_eq!(direct.tasks[0].access, scope);
    let malformed = match invalid % 5 {
        0 => reply.replace("\"art\"", "\"unknown\""),
        1 => reply.replace("\"Glyph\"", "\"Copy\""),
        2 => reply.replace("[\"Pixel\",\"Copy\"]", "[\"Glyph\"]"),
        3 => reply.replace("\"propose\"", "\"owner\""),
        _ => reply.replace("\"context\"", "\"approved\":true,\"context\""),
    };
    prop_assert!(team::parse(&malformed, 1, &providers, scope).is_err());
}

#[tear_pbt::test]
fn separate_review_grants(id: u64, replace: bool) {
    let providers = [provider("art"), provider("read")];
    let request = json!({"context":"Pricing","tasks":[{"name":"Cards","provider":"art","access":"propose","prompt":"Three alternatives","reviews":{"components":"read","accessibility":"art"}}]});
    let reply = format!("Plan\n```ink-team\n{request}\n```");
    let mut plan = team::parse(&reply, id, &providers, Access::Propose)
        .unwrap()
        .unwrap();
    prop_assert_eq!(plan.tasks.len(), 3);
    prop_assert!(
        plan.tasks[1..]
            .iter()
            .all(|task| task.access == Access::Review)
    );
    prop_assert!(plan.approve(id));
    prop_assert!(plan.start(0, 1, &providers, Access::Propose));
    plan.finish(1, true);
    let mut versions = vec!["A@1".to_string(), "B@1".into(), "C@1".into()];
    for (child, index) in [(2, 0), (3, 1)] {
        prop_assert!(plan.start(1, child, &providers, Access::Propose));
        let next = plan.tasks[1].next_review(&versions).cloned();
        prop_assert_eq!(next.as_ref(), Some(&versions[index]));
        plan.tasks[1].reviewing = next;
        if index == 1 {
            if replace {
                versions[1] = "B@2".into();
            } else {
                versions.remove(1);
            }
        }
        plan.evaluate(1, child, true, &versions);
    }
    prop_assert_eq!(plan.tasks[1].status, Status::Failed);
    prop_assert!(plan.retry(1));
    for n in 1..versions.len() {
        let child = 4 + n as u64;
        prop_assert!(plan.start(1, child, &providers, Access::Propose));
        let next = plan.tasks[1].next_review(&versions).cloned();
        prop_assert_eq!(next.as_ref(), Some(&versions[n]));
        plan.tasks[1].reviewing = next;
        plan.evaluate(1, child, true, &versions);
    }
    prop_assert_eq!(plan.tasks[1].reviewed.len(), versions.len());
    prop_assert_eq!(plan.tasks[1].reports().count(), versions.len());
    prop_assert_eq!(plan.tasks[2].status, Status::Queued);
}

#[tear_pbt::test]
fn recovery_keeps_receipts_without_tool_inputs(rev: u32, text_only: bool) {
    let mut state = recovery::Recovery::new(text_only, true);
    let mut call = ink_agent::ChatCall {
        name: "execute".into(),
        input: "private-program".into(),
        output: "Completed".into(),
        duration_ms: 1,
        failed: false,
        verification: vec![ink_agent::Verification {
            root: "pricing".into(),
            revision: rev.into(),
            label: "Shorten CTA".into(),
            ..Default::default()
        }],
    };
    state.record(&call);
    state.record(&call);
    call.name = "capture".into();
    call.failed = true;
    call.verification.clear();
    state.record(&call);
    let bytes = serde_json::to_string(&state).unwrap();
    prop_assert!(!bytes.contains("private-program"));
    let mut saved: recovery::Recovery = serde_json::from_str(&bytes).unwrap();
    prop_assert_eq!(saved.revisions.len(), 1);
    let summary = saved.describe(None, true);
    prop_assert!(
        summary.contains("Inspect")
            && summary.contains("Shorten CTA")
            && summary.contains("failed capture")
    );
    prop_assert_eq!(summary.contains("unavailable"), text_only);
    prop_assert!(saved.needs_review());
    saved.restore(Some(9));
    prop_assert!(saved.uncertain && saved.checks[0].stale);
    let old: recovery::Recovery = serde_json::from_value(json!({})).unwrap();
    prop_assert!(!old.needs_review());
}

#[path = "../../../crates/ink-provider/src/t3/actions.rs"]
mod actions;

#[tear_pbt::test]
fn t3_action_replays_the_inspected_base(base: u32, explicit: bool) {
    let reply: actions::Action =
        serde_json::from_value(json!({"action":"reply","message":"Looks good"})).unwrap();
    let actions::Action::Reply { message } = reply else {
        unreachable!()
    };
    prop_assert_eq!(message, "Looks good");
    let mut relay = actions::Actions::default();
    relay.inspected = Some(base.into());
    let brief = json!({"audience":"Buyers","idea":"Compare tiers","outline":["Pricing"]});
    let action = || {
        serde_json::from_value(json!({"action":"execute","source":"Update('cta',{text:'Try'})","label":"Shorten button","direction":brief,"base_revision":explicit.then_some(7)})).unwrap()
    };
    let (tool, first) = relay.request(action(), "run-a").unwrap();
    relay.inspected = Some(u64::from(base) + 1);
    let (_, retry) = relay.request(action(), "run-a").unwrap();
    let (_, next) = relay.request(action(), "run-b").unwrap();
    prop_assert_eq!(tool, "execute");
    prop_assert_eq!(&first, &retry);
    prop_assert_eq!(&first["direction"], &brief);
    prop_assert_eq!(
        first["base_revision"].as_u64(),
        Some(if explicit { 7 } else { u64::from(base) })
    );
    prop_assert!(first["request_id"] != next["request_id"]);
    prop_assert!(actions::schema()["properties"]["direction"].is_object());
    let focus = serde_json::from_value(json!({"action":"get_state","focus":"pro"})).unwrap();
    let (_, read) = relay.request(focus, "run-c").unwrap();
    prop_assert_eq!(read["focus"].as_str(), Some("pro"));
    prop_assert!(
        serde_json::from_value::<actions::Action>(
            json!({"action":"get_state","document_id":"other"})
        )
        .is_err()
    );
}
