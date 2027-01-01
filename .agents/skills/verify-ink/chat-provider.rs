use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

/// The next message, or `None` once Ink has closed the conversation.
fn message() -> Option<(usize, String)> {
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).unwrap() == 0 {
        return None;
    }
    let mut node = Command::new(env::var_os("INK_VERIFY_NODE").unwrap())
        .args([
            "-e",
            r#"
            const c = JSON.parse(require('fs').readFileSync(0,'utf8')).message.content;
            const blocks = Array.isArray(c) ? c : [{type:'text', text:c}];
            console.log(blocks.filter(b => b.type === 'image').length);
            process.stdout.write(blocks.filter(b => b.type === 'text').map(b => b.text).join(''));
        "#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    node.stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let output = node.wait_with_output().unwrap();
    assert!(output.status.success());
    println!("{line}");
    let data = String::from_utf8(output.stdout).unwrap();
    let (count, text) = data.split_once('\n').unwrap();
    Some((count.trim().parse().unwrap(), text.to_owned()))
}

/// Asks before a command and says what the user decided.
fn permission() -> String {
    println!(
        "{}",
        r#"{"type":"control_request","request_id":"ask-1","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{"command":"npm run tokens -- --out design/tokens.json","description":"Export the tokens"},"tool_use_id":"bash-1"}}"#
    );
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    let allowed = line.contains(r#""behavior":"allow""#) && line.contains("npm run tokens");
    let denied = line.contains(r#""behavior":"deny""#);
    format!("Allowed {allowed}, denied {denied}.")
}

/// What Ink gave a program it found in T3 Code. `chat.blood` writes these logins and homes.
fn launch(args: &[String]) -> String {
    let value = |name: &str| env::var(name).unwrap_or_default();
    let codex = args.first().is_some_and(|arg| arg == "exec");
    let (home, address, login, plain) = if codex {
        (
            value("CODEX_HOME"),
            args.iter()
                .any(|arg| arg.contains("http://127.0.0.1:9/codex")),
            args.iter().any(|arg| arg.contains("INK_CODEX_HEADER_0"))
                && value("INK_CODEX_HEADER_0") == "synthetic-codex-login",
            args.iter().any(|arg| arg == "--ignore-user-config"),
        )
    } else {
        (
            value("CLAUDE_CONFIG_DIR"),
            value("ANTHROPIC_BASE_URL") == "http://127.0.0.1:9/claude",
            value("ANTHROPIC_AUTH_TOKEN") == "synthetic-claude-login",
            args.windows(2)
                .any(|pair| pair[0] == "--setting-sources" && pair[1].is_empty()),
        )
    };
    let program = env::current_exe().unwrap();
    let name = |path: &std::path::Path| path.file_name().unwrap().to_string_lossy().into_owned();
    let exposed = args.iter().any(|arg| arg.contains("synthetic-"));
    let personal = !plain
        || env::var_os("PERSONAL_SETTING").is_some()
        || args.iter().any(|arg| arg.contains("personal-"));
    format!(
        "Program {}, home {}, address {address}, login {login}, in arguments {exposed}, personal settings {personal}.",
        name(&program),
        name(std::path::Path::new(&home)),
    )
}

fn codex(args: &[String]) {
    let mut prompt = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut prompt).unwrap();
    assert!(prompt.starts_with("Show launch"));
    let reply = launch(args);
    println!(r#"{{"type":"thread.started","thread_id":"10000000-0000-4000-8000-000000000002"}}"#);
    println!(
        r#"{{"type":"item.completed","item":{{"id":"a","type":"agent_message","text":{reply:?}}}}}"#
    );
    println!("{}", r#"{"type":"turn.completed","usage":{}}"#);
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "exec") {
        return codex(&args);
    }
    while let Some((images, prompt)) = message() {
        answer(&args, images, prompt);
    }
}

fn answer(args: &[String], images: usize, prompt: String) {
    let act = [
        ("Draw it", "direct"),
        ("Stream it", "stream"),
        ("Stream fail", "stream-fail"),
        ("Stream clash", "stream-clash"),
    ]
    .into_iter()
    .find_map(|(start, act)| prompt.starts_with(start).then_some(act));
    if let Some(act) = act {
        let config = args.windows(2).find(|a| a[0] == "--mcp-config").unwrap();
        let status = Command::new(env::var_os("INK_VERIFY_NODE").unwrap())
            .arg(env::current_exe().unwrap().with_file_name("drafts.cjs"))
            .arg(&config[1])
            .arg(act)
            .status()
            .unwrap();
        std::process::exit(status.code().unwrap_or(1));
    }
    let reply = if prompt.contains("Attached files (data).") {
        // The names, and the last line of each file, which proves that all of it arrived.
        let files = prompt.split("\n\nFile \"").skip(1).map(|file| {
            let (name, rest) = file.split_once("\":\n").unwrap();
            let (fence, rest) = rest.split_once('\n').unwrap();
            let text = rest.split(&format!("\n{fence}")).next().unwrap();
            let left_out = text.matches("characters of embedded data left out").count();
            let last = text.trim_end().lines().last().unwrap_or_default();
            format!("{name} ends {last:?}, left out {left_out}")
        });
        let files: Vec<_> = files.collect();
        format!("Images {images}. {}.", files.join(". "))
    } else if prompt.starts_with("Show guide") {
        let guides = prompt.matches("[Ink design guide]").count();
        let direction = prompt.contains("references/direction.md");
        format!("Guides {guides}, direction {direction}.")
    } else if prompt.starts_with("Show launch") {
        launch(args)
    } else if prompt.starts_with("Ask permission") {
        permission()
    } else if images > 0 {
        if prompt.contains("Fail reply") {
            std::process::exit(1);
        }
        let spacing = prompt.contains("Match the spacing");
        let names = prompt.split("they were sent: [").nth(1).unwrap_or_default();
        let names = names
            .split(']')
            .next()
            .unwrap_or_default()
            .replace(['\\', '"'], "");
        format!("Images {images}, text {spacing}, names {names}.")
    } else if prompt.starts_with("Inspect tags") {
        let references = prompt.matches("Attached Ink layer (data):").count();
        let cover = prompt.contains(r#""name":"Cover""#);
        let groove = prompt.contains(r#""node_id":"groove-41""#);
        format!("References {references}, Cover {cover}, Groove 42 {groove}.")
    } else if prompt.contains("What is selected") {
        let tags = prompt.matches("Attached Ink layer (data):").count();
        let data = prompt.split("Selected in Ink (data): ").nth(1);
        let data = data.and_then(|data| data.lines().next()).unwrap_or("none");
        let names: Vec<_> = data
            .split(r#""name":""#)
            .skip(1)
            .filter_map(|name| name.split('"').next())
            .collect();
        format!("Selected {}, tags {tags}.", names.join(" and "))
    } else if prompt.contains("[Skill /skill:better-typography]") {
        let text = prompt.contains("## Measured, not preferred");
        let note = prompt.contains("apply its advice to layers on the canvas");
        format!("Bundled text {text}, note {note}.")
    } else if prompt.contains("[Skill /skill:") {
        let review = prompt.contains("Compare the heading with the caption.");
        let header = prompt.contains("description: Critique");
        let project = args.iter().any(|a| a.contains("--skills"));
        format!("Skill text {review}, header {header}, folders {project}.")
    } else if prompt.starts_with("Steer reply") {
        println!(
            "{}",
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Checking Cover."}]}}"#
        );
        let (images, follow_up) = message().unwrap();
        assert_eq!(images, 0);
        assert!(follow_up.starts_with("Check the spacing"));
        assert!(follow_up.contains("[Ink chat]"));
        "Steered to spacing.".to_owned()
    } else if prompt.starts_with("Hold reply") {
        std::thread::park_timeout(std::time::Duration::from_secs(2));
        "First reply.".to_owned()
    } else if prompt.contains("Plan only.") {
        "Check type and color.\n\n```ink-team\n{\"context\":\"Player\",\"tasks\":[{\"name\":\"Type\",\"provider\":\"local:claude\",\"access\":\"off\",\"prompt\":\"Review type\"},{\"name\":\"Color\",\"provider\":\"local:claude\",\"access\":\"off\",\"prompt\":\"Review color\"}]}\n```".to_owned()
    } else if prompt.starts_with("Show spacing") {
        println!(
            "{}",
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Checking Cover."},{"type":"tool_use","id":"a","name":"capture","input":{}},{"type":"text","text":"Measuring margins."},{"type":"tool_use","id":"b","name":"measure","input":{}},{"type":"tool_use","id":"c","name":"inspect","input":{}}]}}"#
        );
        println!(
            "{}",
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"Cover"},{"type":"tool_result","tool_use_id":"b","content":"32 px"},{"type":"tool_result","tool_use_id":"c","content":"Missing layer","is_error":true}]}}"#
        );
        "Found 32 px.".to_owned()
    } else {
        let settings = args.iter().position(|a| a == "--settings");
        let options: Vec<_> = args
            .iter()
            .enumerate()
            .filter(|(at, a)| {
                a.starts_with("--model=")
                    || a.starts_with("--effort=")
                    || settings.is_some_and(|flag| flag + 1 == *at)
            })
            .map(|(_, a)| a.clone())
            .collect();
        format!("Reviewed. {}", options.join(" "))
    };
    println!(
        r#"{{"type":"assistant","session_id":"10000000-0000-4000-8000-000000000001","message":{{"content":[{{"type":"text","text":{reply:?}}}]}}}}"#
    );
    println!("{}", r#"{"type":"result","subtype":"success"}"#);
}
