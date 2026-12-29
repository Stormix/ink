use std::collections::BTreeSet;

use ink_agent::{
    ChatAccess, Level, Server,
    operations::{Operation, Route},
};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use super::{Client, transport};

fn listed(client: &mut Client) -> Result<Vec<Value>, Failure> {
    let response = client.rpc("tools/list", json!({}))?;
    response["tools"]
        .as_array()
        .cloned()
        .ok_or_else(|| transport(response))
}

pub(super) fn check(group: &str, server: &Server, client: &mut Client) -> Result<(), Failure> {
    let granular = listed(client)?;
    let mut code = Client::code(group, "Catalog", server.pipe(), None)?;
    let grant = server.chat(ChatAccess::Plan, "Planner");
    let mut planner = Client::open(group, "Planner", Some(server.pipe()), Some(&grant))?;
    let chat = listed(&mut planner)?;
    let mut checked = BTreeSet::new();
    for operation in Operation::ALL {
        let Route::Shared(id) = operation.route() else {
            let name = operation.id().replace('-', "_");
            expect_eq!(
                "human-or-local",
                granular.iter().any(|t| t["name"] == name),
                false
            );
            continue;
        };
        let name = id.name();
        if !checked.insert(name) {
            continue;
        }
        let mut matching = granular.iter().filter(|tool| tool["name"] == name);
        let tool = matching
            .next()
            .ok_or_else(|| transport(format!("missing {name}")))?;
        expect_eq!("unique-tool", matching.count(), 0);
        let read = id.minimum() == Level::Review;
        expect_eq!("minimum-access", tool["annotations"]["readOnlyHint"], read);
        let result = code.rpc(
            "tools/call",
            json!({"name":"search","arguments":{"query":name}}),
        )?;
        let signature = result["content"][0]["text"]
            .as_str()
            .ok_or_else(|| transport(&result))?;
        let via = if read { "Call" } else { "After" };
        let entry = format!("### {name}, a tool for {via}");
        expect_eq!("code-route", signature.contains(&entry), true);
        let visible = chat.iter().any(|tool| tool["name"] == name);
        expect_eq!("plan-discovery", visible, id.available_in_review_chat());
        if !visible {
            let rejected = planner.call(name, json!({"request_id":format!("plan-{name}")}))?;
            expect_eq!("plan-denied", rejected["error"]["code"], "not_allowed");
        }
    }
    Ok(())
}
