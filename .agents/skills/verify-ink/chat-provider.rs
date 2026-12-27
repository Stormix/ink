use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

fn message() -> String {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    let mut node = Command::new(env::var_os("INK_VERIFY_NODE").unwrap())
        .args(["-e", "process.stdout.write(JSON.parse(require('fs').readFileSync(0,'utf8')).message.content)"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    node.stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let output = node.wait_with_output().unwrap();
    assert!(output.status.success());
    println!("{line}");
    String::from_utf8(output.stdout).unwrap()
}

fn main() {
    let prompt = message();
    let args: Vec<_> = env::args().skip(1).collect();
    if prompt.starts_with("Two drafts") {
        let config = args.windows(2).find(|a| a[0] == "--mcp-config").unwrap();
        let status = Command::new(env::var_os("INK_VERIFY_NODE").unwrap())
            .arg(env::current_exe().unwrap().with_file_name("drafts.cjs"))
            .arg(&config[1])
            .status()
            .unwrap();
        std::process::exit(status.code().unwrap_or(1));
    }
    let reply = if prompt.starts_with("Inspect tags") {
        let references = prompt.matches("Attached Ink layer (data):").count();
        let cover = prompt.contains(r#""name":"Cover""#);
        let groove = prompt.contains(r#""node_id":"groove-41""#);
        format!("References {references}, Cover {cover}, Groove 42 {groove}.")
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
        let follow_up = message();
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
        let options: Vec<_> = args
            .iter()
            .filter(|a| a.starts_with("--model=") || a.starts_with("--effort="))
            .cloned()
            .collect();
        format!("Reviewed. {}", options.join(" "))
    };
    println!(
        r#"{{"type":"assistant","session_id":"10000000-0000-4000-8000-000000000001","message":{{"content":[{{"type":"text","text":{reply:?}}}]}}}}"#
    );
    println!("{}", r#"{"type":"result","subtype":"success"}"#);
}
