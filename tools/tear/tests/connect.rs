use std::{fs, path::Path};

use ink_connect::{Action, Client, Env, Kind, Options, State, Target, apply, plan, status};
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn preview_covers_only_the_ink_change(which: u8, seed: u16, granular: bool) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let client = Client::ALL[usize::from(which) % Client::ALL.len()];
    let target = Target::Client(client);
    let adapter = Path::new("example-ink-mcp");
    let file = status(&env, &target, adapter).file;
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let secret = format!("unrelated-{seed}");
    let before = if client == Client::Codex {
        format!(
            "model = '{secret}'\n[mcp_servers.other]\ncommand = '{secret}'\nargs = ['{secret}']\n"
        )
    } else {
        format!(r#"{{"token":"{secret}","mcpServers":{{"other":{{"command":"{secret}"}}}}}}"#)
    };
    fs::write(&file, &before).unwrap();
    let address = format!("https://example.invalid/{}/end", "x".repeat(420));
    let action = Action::Write(Options {
        granular,
        browser: Some("edge".into()),
        allow: vec![address.clone()],
        ..Default::default()
    });
    let shown = plan(&env, &target, adapter, &action).unwrap();
    prop_assert!(shown.lines.iter().all(|l| !l.text.contains(&secret)));
    prop_assert!(
        shown
            .lines
            .iter()
            .any(|l| l.kind == Kind::Added && l.text.contains(&address))
    );
    prop_assert_eq!(fs::read_to_string(&file).unwrap(), before.clone());

    let changed = before.replace(&secret, "another-value");
    fs::write(&file, &changed).unwrap();
    let current = plan(&env, &target, adapter, &action).unwrap();
    prop_assert_eq!(&current.lines, &shown.lines);
    prop_assert!(current != shown);
    prop_assert!(apply(&env, &shown).is_err());
    prop_assert_eq!(fs::read_to_string(&file).unwrap(), changed.clone());
    apply(&env, &current).unwrap();
    prop_assert_eq!(status(&env, &target, adapter).state, State::Connected);
    let remove = plan(&env, &target, adapter, &Action::Remove).unwrap();
    prop_assert!(
        remove
            .lines
            .iter()
            .all(|l| !l.text.contains("another-value"))
    );
    apply(&env, &remove).unwrap();
    prop_assert_eq!(fs::read_to_string(&file).unwrap(), changed);
}

#[tear_pbt::test]
fn removing_ink_does_not_restore_an_unreviewed_backup(seed: u16) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let adapter = Path::new("example-ink-mcp");
    let target = Target::File(home.path().join("settings.json"));
    let file = status(&env, &target, adapter).file;
    let before = format!(r#"{{"unrelated":{seed}}}"#);
    fs::write(&file, &before).unwrap();
    let add = plan(&env, &target, adapter, &Action::Write(Options::default())).unwrap();
    apply(&env, &add).unwrap();
    let remove = plan(&env, &target, adapter, &Action::Remove).unwrap();
    let configured = fs::read(&file).unwrap();
    fs::write(&remove.backup, r#"{"changed":true}"#).unwrap();
    prop_assert!(apply(&env, &remove).is_err());
    prop_assert_eq!(fs::read(&file).unwrap(), configured);
    let refreshed = plan(&env, &target, adapter, &Action::Remove).unwrap();
    prop_assert!(refreshed != remove);
    apply(&env, &refreshed).unwrap();
    prop_assert_eq!(fs::read_to_string(&file).unwrap(), before);
    prop_assert_eq!(
        fs::read_to_string(&remove.backup).unwrap(),
        r#"{"changed":true}"#
    );
}

#[tear_pbt::test]
fn unreadable_toml_keeps_its_values_out_of_errors(seed: u16) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let adapter = Path::new("example-ink-mcp");
    let target = Target::Client(Client::Codex);
    let file = status(&env, &target, adapter).file;
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let secret = format!("unrelated-{seed}");
    fs::write(&file, format!("token = '{secret}' trailing")).unwrap();
    let State::Unreadable(error) = status(&env, &target, adapter).state else {
        panic!("invalid TOML must not allow a write");
    };
    prop_assert!(!error.contains(&secret));
    let error = plan(&env, &target, adapter, &Action::Write(Options::default())).unwrap_err();
    let reason = format!("{error:#}");
    prop_assert!(!reason.contains(&secret));
}
