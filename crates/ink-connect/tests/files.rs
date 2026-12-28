//! Every case works on files under a scratch home folder, never on the real ones.

use std::fs;
use std::path::{Path, PathBuf};

use ink_connect::{Action, Client, Env, Kind, Options, State, Target, apply, plan, status};

struct Home {
    root: PathBuf,
    env: Env,
    adapter: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ink-connect-{}-{name}", std::process::id()));
        _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).unwrap();
        Self {
            env: Env::at(&root.join("home"), &root.join("ink")),
            adapter: PathBuf::from(r"C:\Program Files\Ink\ink-mcp.exe"),
            root,
        }
    }

    fn file(&self, client: Client) -> PathBuf {
        status(&self.env, &Target::Client(client), &self.adapter).file
    }

    fn put(&self, client: Client, text: &str) -> PathBuf {
        let file = self.file(client);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }

    fn state(&self, client: Client) -> State {
        status(&self.env, &Target::Client(client), &self.adapter).state
    }

    fn run(&self, client: Client, action: Action) -> ink_connect::Plan {
        let plan = plan(&self.env, &Target::Client(client), &self.adapter, &action).unwrap_or_else(
            |error| {
                panic!(
                    "{client:?}: {error:#}\n{:?}",
                    fs::read_to_string(self.file(client))
                )
            },
        );
        apply(&self.env, &plan).unwrap();
        plan
    }

    fn connect(&self, client: Client) -> ink_connect::Plan {
        self.run(client, Action::Write(Options::default()))
    }

    /// Everything under the home folder, to show that nothing is left behind.
    fn listing(&self) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        fn walk(folder: &Path, out: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
            let mut entries: Vec<_> = fs::read_dir(folder)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    out.push((path.clone(), None));
                    walk(&path, out);
                } else {
                    out.push((path.clone(), Some(fs::read(&path).unwrap())));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root.join("home"), &mut out);
        out
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.root);
    }
}

const JSON_FILES: &[(&str, &str)] = &[
    ("empty object", "{}\n"),
    ("blank", ""),
    (
        "other keys",
        "{\n  \"theme\": \"dark\",\n  \"numStartups\": 12\n}\n",
    ),
    (
        "servers",
        "{\n  \"mcpServers\": {\n    \"files\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"files\"],\n      \"env\": { \"TOKEN\": \"secret-1\" }\n    }\n  },\n  \"theme\": \"dark\"\n}\n",
    ),
    (
        "no servers yet",
        "{\n  \"mcpServers\": {},\n  \"theme\": \"dark\"\n}",
    ),
    (
        "comments and trailing commas",
        "// My settings\n{\n    /* servers */\n    \"mcpServers\": {\n        // the first one\n        \"files\": { \"command\": \"npx\", },\n    },\n    \"theme\": \"dark\", // last\n}\n",
    ),
    (
        "windows line ends and tabs",
        "{\r\n\t\"mcpServers\": {\r\n\t\t\"files\": {\r\n\t\t\t\"command\": \"npx\"\r\n\t\t}\r\n\t}\r\n}\r\n",
    ),
    (
        "byte order mark",
        "\u{feff}{\n  \"mcpServers\": {\n    \"a\": {\"command\": \"a\"}\n  }\n}\n",
    ),
    (
        "one line",
        "{\"mcpServers\":{\"files\":{\"command\":\"npx\",\"args\":[\"-y\"]}},\"theme\":\"dark\"}",
    ),
    (
        "one line with spaces",
        "{ \"mcpServers\": { \"files\": { \"command\": \"npx\" } } }\n",
    ),
    ("one line, no servers", "{\"theme\":\"dark\"}"),
];

const JSON_CLIENTS: &[Client] = &[
    Client::ClaudeCode,
    Client::Cursor,
    Client::GeminiCli,
    Client::ClaudeDesktop,
    Client::Kiro,
];

const TOML_FILES: &[(&str, &str)] = &[
    ("blank", ""),
    (
        "settings",
        "model = \"gpt-5\"\napproval_policy = \"on-request\"\n",
    ),
    (
        "servers and comments",
        "# Codex\nmodel = \"gpt-5\" # the default\n\n[mcp_servers.files]\ncommand = \"npx\"\nargs = [\"-y\", \"files\"]\n\n[mcp_servers.files.env]\nTOKEN = \"secret-1\"\n",
    ),
    (
        "no final line end",
        "model = \"gpt-5\"\n\n[profiles.fast]\nmodel = \"mini\"",
    ),
    (
        "windows line ends",
        "model = \"gpt-5\"\r\n\r\n[mcp_servers.files]\r\ncommand = \"npx\"\r\n",
    ),
    ("blank line at the end", "model = \"gpt-5\"\n\n"),
];

#[test]
fn connect_then_remove_restores_every_byte() {
    let home = Home::new("exact");
    let mut cases: Vec<(Client, &str, &str)> = Vec::new();
    for client in JSON_CLIENTS {
        cases.extend(
            JSON_FILES
                .iter()
                .map(|(name, text)| (*client, *name, *text)),
        );
    }
    cases.extend(
        TOML_FILES
            .iter()
            .map(|(name, text)| (Client::Codex, *name, *text)),
    );
    cases.extend(
        JSON_FILES
            .iter()
            .map(|(name, text)| (Client::OpenCode, *name, *text)),
    );
    cases.extend(
        JSON_FILES
            .iter()
            .map(|(name, text)| (Client::Zed, *name, *text)),
    );
    for (client, name, text) in cases {
        let file = home.put(client, text);
        let before = home.listing();
        assert_eq!(
            home.state(client),
            State::NotConnected,
            "{client:?}, {name}"
        );
        let plan = home.connect(client);
        // Another server's token stays off the screen, unless its line is the one that changes.
        let around = plan.lines.iter().filter(|line| line.kind == Kind::Context);
        assert!(
            around
                .into_iter()
                .all(|line| !line.text.contains("secret-1")),
            "{client:?}, {name}"
        );
        assert_eq!(
            home.state(client),
            State::Connected,
            "{client:?}, {name}:\n{}",
            fs::read_to_string(&file).unwrap()
        );
        assert_eq!(
            fs::read_to_string(&plan.backup).unwrap(),
            text,
            "{client:?}, {name}"
        );
        home.run(client, Action::Remove);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            text,
            "{client:?}, {name}"
        );
        assert_eq!(home.listing(), before, "{client:?}, {name}");
        fs::remove_file(file).unwrap();
    }
    assert!(!home.root.join("ink/agent-clients.json").exists());
}

/// Without the backup, Remove takes the entry out of the file as it is now.
#[test]
fn remove_without_the_backup_is_exact_too() {
    let home = Home::new("surgical");
    // Whether the blank line before Ink's table was there already is not in the file.
    let unsure = ["no final line end", "blank line at the end"];
    let toml = TOML_FILES.iter().filter(|(name, _)| !unsure.contains(name));
    let cases = JSON_FILES
        .iter()
        .filter(|(name, _)| *name != "blank")
        .map(|(name, text)| (Client::Cursor, *name, *text))
        .chain(toml.map(|(name, text)| (Client::Codex, *name, *text)));
    for (client, name, text) in cases {
        let file = home.put(client, text);
        let plan = home.connect(client);
        fs::remove_file(&plan.backup).unwrap();
        home.run(client, Action::Remove);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            text,
            "{client:?}, {name}"
        );
    }
}

#[test]
fn a_file_ink_made_goes_again() {
    let home = Home::new("made");
    for client in Client::ALL {
        let before = home.listing();
        assert_eq!(home.state(client), State::NotInstalled);
        let plan = home.connect(client);
        assert!(plan.creates_file() && !plan.backs_up());
        assert_eq!(home.state(client), State::Connected, "{client:?}");
        assert!(home.run(client, Action::Remove).deletes_file());
        assert_eq!(home.listing(), before, "{client:?}");
    }
}

#[test]
fn a_file_ink_made_goes_even_after_its_entry_was_edited() {
    let home = Home::new("made-edited");
    let before = home.listing();
    home.connect(Client::Kiro);
    let file = home.file(Client::Kiro);
    let edited = fs::read_to_string(&file)
        .unwrap()
        .replace("\"args\": []", "\"args\": [\"--verbose\", \"1\"]");
    fs::write(&file, edited).unwrap();
    assert_eq!(home.state(Client::Kiro), State::Edited);
    home.connect(Client::Kiro);
    assert!(home.run(Client::Kiro, Action::Remove).deletes_file());
    assert_eq!(home.listing(), before);
}

#[test]
fn changes_made_elsewhere_stay() {
    let home = Home::new("elsewhere");
    let text =
        "{\n  \"mcpServers\": {\n    \"files\": {\n      \"command\": \"npx\"\n    }\n  }\n}\n";
    let file = home.put(Client::Cursor, text);
    home.connect(Client::Cursor);
    // The client rewrites its file with another server and Ink's entry last.
    let theirs = "{\n  \"mcpServers\": {\n    \"files\": {\n      \"command\": \"npx\"\n    },\n    \"docs\": {\n      \"url\": \"https://example.com/mcp\"\n    },\n    \"ink\": {\n      \"type\": \"stdio\",\n      \"command\": \"C:\\\\Program Files\\\\Ink\\\\ink-mcp.exe\",\n      \"args\": []\n    }\n  }\n}\n";
    fs::write(&file, theirs).unwrap();
    assert_eq!(home.state(Client::Cursor), State::Connected);
    let plan = home.run(Client::Cursor, Action::Remove);
    assert!(plan.backs_up());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"mcpServers\": {\n    \"files\": {\n      \"command\": \"npx\"\n    },\n    \"docs\": {\n      \"url\": \"https://example.com/mcp\"\n    }\n  }\n}\n"
    );
    assert_eq!(fs::read_to_string(&plan.backup).unwrap(), theirs);
}

#[test]
fn an_entry_edited_by_hand_is_shown_not_overwritten() {
    let home = Home::new("edited");
    let text = "{\n  \"mcpServers\": {\n    \"ink\": {\n      \"command\": \"C:\\\\Program Files\\\\Ink\\\\ink-mcp.exe\",\n      \"args\": [\"--tools\", \"granular\", \"--verbose\", \"yes\"],\n      \"env\": { \"INK_LOG\": \"1\" }\n    }\n  }\n}\n";
    let file = home.put(Client::ClaudeCode, text);
    assert_eq!(home.state(Client::ClaudeCode), State::Edited);
    let target = Target::Client(Client::ClaudeCode);
    let plan = plan(
        &home.env,
        &target,
        &home.adapter,
        &Action::Write(Options::default()),
    )
    .unwrap();
    // Planning wrote nothing, and the plan says which line would go and what comes instead.
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let changed: Vec<_> = plan
        .lines
        .iter()
        .filter(|l| l.kind != Kind::Context)
        .collect();
    assert_eq!(changed.len(), 2, "{:#?}", plan.lines);
    assert_eq!(changed[0].kind, Kind::Removed);
    assert!(changed[0].text.contains("--verbose"));
    assert_eq!(
        (changed[1].kind, changed[1].text.trim()),
        (Kind::Added, "\"args\": [],")
    );
    // What Ink does not set stays.
    apply(&home.env, &plan).unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("\"env\": { \"INK_LOG\": \"1\" }")
    );
    assert_eq!(home.state(Client::ClaudeCode), State::Connected);
}

#[test]
fn an_entry_for_another_copy_is_outdated() {
    let home = Home::new("outdated");
    let text = "[mcp_servers.ink]\ncommand = 'D:\\old\\ink-mcp.exe' # moved\nargs = [\"--workspace\", 'D:\\site', \"--tools\", \"granular\"]\nstartup_timeout_sec = 20\n";
    let file = home.put(Client::Codex, text);
    let found = status(&home.env, &Target::Client(Client::Codex), &home.adapter);
    assert_eq!(found.state, State::Outdated);
    let options = found.options.unwrap();
    assert!(options.granular);
    assert_eq!(
        options.kept,
        [("--workspace".to_owned(), r"D:\site".to_owned())]
    );
    let plan = home.run(Client::Codex, Action::Write(options));
    let changed: Vec<_> = plan
        .lines
        .iter()
        .filter(|l| l.kind != Kind::Context)
        .collect();
    assert_eq!(changed.len(), 4, "{:#?}", plan.lines);
    let now = fs::read_to_string(&file).unwrap();
    assert!(
        now.contains("startup_timeout_sec = 20") && now.contains("# moved"),
        "{now}"
    );
    assert_eq!(home.state(Client::Codex), State::Connected);
}

#[test]
fn a_file_that_changed_after_the_plan_is_left_alone() {
    let home = Home::new("raced");
    let file = home.put(Client::GeminiCli, "{}\n");
    let target = Target::Client(Client::GeminiCli);
    let plan = plan(
        &home.env,
        &target,
        &home.adapter,
        &Action::Write(Options::default()),
    )
    .unwrap();
    fs::write(&file, "{ \"theme\": \"dark\" }\n").unwrap();
    assert!(apply(&home.env, &plan).is_err());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{ \"theme\": \"dark\" }\n"
    );
    assert!(!plan.backup.exists());
}

#[test]
fn a_file_ink_cannot_read_is_left_alone() {
    let home = Home::new("unreadable");
    home.put(Client::Kiro, "{ mcpServers: { } }\n");
    assert!(matches!(home.state(Client::Kiro), State::Unreadable(_)));
    let target = Target::Client(Client::Kiro);
    assert!(
        plan(
            &home.env,
            &target,
            &home.adapter,
            &Action::Write(Options::default())
        )
        .is_err()
    );
}

#[test]
fn opencode_keeps_the_layout_its_file_has() {
    let home = Home::new("opencode");
    let old = "{\n  \"mcp\": {\n    \"files\": {\n      \"type\": \"local\",\n      \"command\": [\"npx\"],\n      \"enabled\": true\n    }\n  }\n}\n";
    let file = home.put(Client::OpenCode, old);
    home.connect(Client::OpenCode);
    let now = fs::read_to_string(&file).unwrap();
    assert!(
        now.contains(
            "  \"mcp\": {\n    \"ink\": {\n      \"type\": \"local\",\n      \"command\": ["
        ),
        "{now}"
    );
    home.run(Client::OpenCode, Action::Remove);
    fs::write(&file, "{}\n").unwrap();
    home.connect(Client::OpenCode);
    let now = fs::read_to_string(&file).unwrap();
    assert!(
        now.contains("\"mcp\": {\n    \"servers\": {\n      \"ink\": {"),
        "{now}"
    );
    assert_eq!(home.state(Client::OpenCode), State::Connected);
}

#[test]
fn web_tools_need_a_browser_and_an_address() {
    let home = Home::new("web");
    home.put(Client::Cursor, "{}\n");
    let target = Target::Client(Client::Cursor);
    let mut options = Options {
        browser: Some("edge".into()),
        ..Options::default()
    };
    assert!(
        plan(
            &home.env,
            &target,
            &home.adapter,
            &Action::Write(options.clone())
        )
        .is_err()
    );
    options.allow = vec!["http://localhost:3000".into()];
    options.granular = true;
    home.run(Client::Cursor, Action::Write(options.clone()));
    let found = status(&home.env, &target, &home.adapter);
    assert_eq!(
        (found.state, found.options),
        (State::Connected, Some(options))
    );
}

#[test]
fn another_json_file_works_like_a_client() {
    let home = Home::new("file");
    let file = home.root.join("home/project/.mcp.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{\n  \"mcpServers\": {}\n}\n").unwrap();
    let target = Target::File(file.clone());
    let write = Action::Write(Options::default());
    apply(
        &home.env,
        &plan(&home.env, &target, &home.adapter, &write).unwrap(),
    )
    .unwrap();
    assert_eq!(
        status(&home.env, &target, &home.adapter).state,
        State::Connected
    );
    apply(
        &home.env,
        &plan(&home.env, &target, &home.adapter, &Action::Remove).unwrap(),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"mcpServers\": {}\n}\n"
    );
}
