use std::{fs, path::Path};

use ink_connect::{Action, Client, Env, Kind, Options, State, Target, apply, plan, status};
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn an_existing_draft_is_preserved(seed: u16) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let file = home.path().join("settings.json");
    let target = Target::File(file.clone());
    let draft = home.path().join("settings.json.ink-tmp");
    let other = format!("another file {seed}");
    fs::write(&draft, &other).unwrap();
    let shown = plan(
        &env,
        &target,
        Path::new("example-ink-mcp"),
        &Action::Write(Options::default()),
    )
    .unwrap();
    prop_assert!(apply(&env, &shown).is_err());
    prop_assert!(!file.exists());
    prop_assert_eq!(fs::read_to_string(draft).unwrap(), other);
}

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
    if client == Client::Codex {
        prop_assert!(
            shown
                .lines
                .iter()
                .any(|l| l.kind == Kind::Added && l.text == "[mcp_servers.ink]")
        );
    }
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
fn updating_an_inline_entry_hides_its_environment_and_neighbors(seed: u16, edited: bool) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let adapter = Path::new("new-ink-mcp");
    let target = Target::File(home.path().join("settings.json"));
    let file = status(&env, &target, adapter).file;
    let secret = format!("unrelated-{seed}");
    let args = if edited {
        r#"["--unknown","example"]"#
    } else {
        "[]"
    };
    let before = format!(
        r#"{{"mcpServers":{{"other":{{"command":"{secret}"}},"ink":{{"command":"old-ink-mcp","args":{args},"env":{{"TOKEN":"{secret}"}}}}}}}} // {secret}"#
    );
    fs::write(&file, before).unwrap();
    let expected = if edited {
        State::Edited
    } else {
        State::Outdated
    };
    prop_assert_eq!(status(&env, &target, adapter).state, expected);
    let shown = plan(&env, &target, adapter, &Action::Write(Options::default())).unwrap();
    prop_assert!(shown.lines.iter().all(|l| !l.text.contains(&secret)));
    prop_assert!(
        shown
            .lines
            .iter()
            .any(|l| l.kind == Kind::Removed && l.text.contains("old-ink-mcp"))
    );
    prop_assert!(
        shown
            .lines
            .iter()
            .any(|l| l.kind == Kind::Added && l.text.contains("new-ink-mcp"))
    );
    apply(&env, &shown).unwrap();
    let changed = fs::read_to_string(&file).unwrap();
    prop_assert_eq!(changed.matches(&secret).count(), 3);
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
fn connecting_never_claims_an_unrelated_sibling(existing: bool, seed: u16) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let file = home.path().join("settings.json");
    let target = Target::File(file.clone());
    let adapter = Path::new("example-ink-mcp");
    let sibling = home.path().join("settings.json.ink-backup");
    let sentinel = format!("unrelated-{seed}");
    fs::write(&sibling, &sentinel).unwrap();
    if existing {
        fs::write(&file, "{}").unwrap();
    }
    let add = plan(&env, &target, adapter, &Action::Write(Options::default())).unwrap();
    prop_assert_eq!(add.backs_up(), existing);
    if existing {
        prop_assert_ne!(&add.backup, &sibling);
    }
    apply(&env, &add).unwrap();
    prop_assert_eq!(fs::read_to_string(&sibling).unwrap(), sentinel.clone());
    let remove = plan(&env, &target, adapter, &Action::Remove).unwrap();
    apply(&env, &remove).unwrap();
    prop_assert_eq!(fs::read_to_string(&sibling).unwrap(), sentinel);
    if existing {
        prop_assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
        prop_assert!(!add.backup.exists());
    } else {
        prop_assert!(!file.exists());
    }
}

#[tear_pbt::test]
fn a_sibling_created_after_preview_stops_the_write(seed: u16) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let file = home.path().join("settings.json");
    let target = Target::File(file.clone());
    let adapter = Path::new("example-ink-mcp");
    fs::write(&file, "{}").unwrap();
    let add = plan(&env, &target, adapter, &Action::Write(Options::default())).unwrap();
    let sentinel = format!("other-{seed}");
    fs::write(&add.backup, &sentinel).unwrap();
    prop_assert!(apply(&env, &add).is_err());
    prop_assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
    prop_assert_eq!(fs::read_to_string(&add.backup).unwrap(), sentinel);
}

#[tear_pbt::test]
fn a_replaced_backup_stops_overwrite_and_cleanup(created_file: bool, seed: u16) {
    let home = tempfile::tempdir().unwrap();
    let env = Env::at(home.path(), &home.path().join("data"));
    let file = home.path().join("settings.json");
    let target = Target::File(file.clone());
    let adapter = Path::new("example-ink-mcp");
    let write = Action::Write(Options::default());
    if !created_file {
        fs::write(&file, "{}").unwrap();
    }
    let add = plan(&env, &target, adapter, &write).unwrap();
    apply(&env, &add).unwrap();
    let edited = if created_file {
        r#"{"mcpServers":{"ink":{"command":"another-program"}}}"#
    } else {
        r#"{"mcpServers":{"ink":{"command":"example-ink-mcp"},"other":{"command":"keep"}}}"#
    };
    fs::write(&file, edited).unwrap();
    if created_file {
        let update = plan(&env, &target, adapter, &write).unwrap();
        apply(&env, &update).unwrap();
    }
    let before = fs::read(&file).unwrap();
    let remove = plan(&env, &target, adapter, &Action::Remove).unwrap();
    prop_assert_eq!(remove.deletes_file(), created_file);
    prop_assert_eq!(remove.backs_up(), !created_file);
    let sentinel = format!("replacement-{seed}");
    fs::write(&remove.backup, &sentinel).unwrap();
    prop_assert!(apply(&env, &remove).is_err());
    prop_assert_eq!(fs::read(&file).unwrap(), before.clone());
    let updated = plan(&env, &target, adapter, &Action::Remove).unwrap();
    apply(&env, &updated).unwrap();
    prop_assert_eq!(fs::read_to_string(&remove.backup).unwrap(), sentinel);
    if created_file {
        prop_assert!(!file.exists());
    } else {
        prop_assert_eq!(fs::read(&updated.backup).unwrap(), before);
        prop_assert!(fs::read_to_string(&file).unwrap().contains("keep"));
    }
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
