//! Scripts run in the real worker process. `INK_SCRIPT_WORKER` names the one to test.

#[path = "large_files/board.rs"]
mod board;

use board::{batch, board};
use ink_engine::Engine;
use ink_model::{DEFAULT_PAGE, Node};
use ink_review::layout;
use ink_scene::resolve;
use ink_script::{Output, PRESETS, Request};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::LazyLock};
use tear_pbt::prelude::*;

/// Ink looks for the worker beside the program that runs a script, which is this test.
static WORKER: LazyLock<()> = LazyLock::new(|| {
    let built = std::env::var_os("INK_SCRIPT_WORKER").expect("INK_SCRIPT_WORKER is not set");
    let built = PathBuf::from(built);
    let beside = std::env::current_exe()
        .unwrap()
        .with_file_name(built.file_name().unwrap());
    std::fs::copy(built, beside).unwrap();
});

fn request(engine: &Engine, source: &str) -> Request {
    LazyLock::force(&WORKER);
    Request::shared(engine.shared_document(), DEFAULT_PAGE, source)
}

fn run(engine: &Engine, source: &str) -> Output {
    let mut request = request(engine, source);
    request.check = true;
    ink_script::run(request).unwrap()
}

/// Layer order, defaults, line breaks and cross-page reads survive grouped transfer.
#[tear_pbt::test]
fn large_worker_request(index: u16) {
    let mut document = board();
    let n = usize::from(index) % 2050;
    for i in 0..2050 {
        let id = format!("layer-{i}");
        document.roots.push(id.clone());
        document.nodes.insert(
            id.clone(),
            ink_model::Node {
                id,
                name: format!("Row\n{i}"),
                ..ink_model::Node::default()
            },
        );
    }
    let engine = Engine::new(document).unwrap();
    let source = format!(
        r#"
        const item = Get("layer-{n}");
        return JSON.stringify([item.name, item.opacity, Get("c-text").page_id, Get("a").children]);
    "#
    );
    let output = ink_script::run(request(&engine, &source)).unwrap();
    let actual: Value = serde_json::from_str(output.result.as_str().unwrap()).unwrap();
    prop_assert_eq!(
        actual,
        json!([
            format!("Row\n{n}"),
            1,
            board::SECOND,
            ["a-text", "a-box", "a-card"]
        ])
    );
}

/// Leaving the check to the commit never changes what a script asks for. An edit that can't be
/// made fails in the commit instead, and running the script again names its line.
#[tear_pbt::test]
fn unchecked_edits_are_the_same_commands(size: u8, read: bool, broken: bool) {
    let mut engine = Engine::new(board()).unwrap();
    let source = [
        format!(
            "Update('a-text', {{ font_size: {} }});",
            u32::from(size) + 1
        ),
        if read { "Get('a-text');" } else { "" }.into(),
        format!(
            "Update('b-box', {{ opacity: {} }});",
            if broken { 2 } else { 1 }
        ),
    ]
    .join("\n");
    let checked = ink_script::run(request(&engine, &source));
    let mut quick = request(&engine, &source);
    quick.unchecked = true;
    let quick = ink_script::run(quick).unwrap();
    prop_assert_eq!(quick.commands.len(), 2);
    prop_assert_eq!(checked.is_err(), broken);
    if let Ok(checked) = checked {
        prop_assert_eq!(json!(quick.commands), json!(checked.commands));
    }
    let edit = batch("edit".into(), 0, quick.commands);
    prop_assert_eq!(engine.apply_on(DEFAULT_PAGE, edit).is_err(), broken);
}

/// Reading a few layers resolves only those. They must be the same as in the expanded document,
/// before and after an edit, and however many are read.
#[tear_pbt::test]
fn quick_reads_match_the_expanded_document(size: u8, reads: u8) {
    let engine = Engine::new(board()).unwrap();
    let size = u32::from(size) + 1;
    let reads = u32::from(reads) % 80 + 1;
    let source = format!(
        r#"
        const ids = ["a", "a-text", "a-box", "b"];
        const read = () => {{
          const top = Children();
          let few;
          for (let i = 0; i < {reads}; i++) few = ids.map((id) => Get(id));
          const all = Find(() => true);
          const from = (list) => list.map((node) => all.find((other) => other.id === node.id));
          return {{
            top: top.map((node) => node.id),
            inside: Children("a").map((node) => node.id),
            same: JSON.stringify([few, top]) === JSON.stringify([from(few), from(top)]),
            size: few[1].font_size,
          }};
        }};
        const before = read();
        Update("a-text", {{ font_size: {size} }});
        return JSON.stringify([before, read()]);
        "#
    );
    let output = run(&engine, &source);
    let found: Value = serde_json::from_str(output.result.as_str().unwrap()).unwrap();
    let expected = |size: u32| {
        json!({
            "top": ["a", "b"], "inside": ["a-text", "a-box", "a-card"], "same": true, "size": size
        })
    };
    prop_assert_eq!(found, json!([expected(16), expected(size)]));
    prop_assert_eq!(output.commands.len(), 1);
}

/// The worker reuses its first layout to find new problems. It must report what two full layouts
/// would, and what its commands really cause.
#[tear_pbt::test]
fn reported_issues_match_full_layouts(width: u8, component: bool) {
    let mut engine = Engine::new(board()).unwrap();
    let before = resolve(engine.document());
    let width = u32::from(width) * 2 + 2;
    let extra = if component {
        r#"MakeComponent("b");"#
    } else {
        ""
    };
    let source = format!(
        r#"
        Check();
        Update("a-box", {{ width: {width} }});
        Update("b-text", {{ font_family: "serif", font_size: 24 }});
        {extra}
        return Bounds("a-box").width;
        "#
    );
    let output = run(&engine, &source);
    prop_assert_eq!(output.result.as_f64(), Some(f64::from(width)));
    let edit = batch("edit".into(), 0, output.commands);
    engine.apply_on(DEFAULT_PAGE, edit).unwrap();
    let expected = layout::added(&before, &resolve(engine.document()));
    prop_assert_eq!(expected.is_empty(), width <= 200);
    prop_assert_eq!(json!(output.issues), json!(expected));
}

/// A single style read can use an isolated layer. Another edit or a wider read must see it too.
#[tear_pbt::test]
fn read_back_before_another_edit(size: u8, more: bool) {
    let mut document = board();
    for n in 0..512 {
        let id = format!("more-{n}");
        document.roots.push(id.clone());
        document.nodes.insert(
            id.clone(),
            Node {
                id,
                ..Node::default()
            },
        );
    }
    let engine = Engine::new(document).unwrap();
    let size = u32::from(size) + 1;
    let source = format!(
        r#"
        Update("a-text", {{font_family: "serif", font_size: {size}}});
        const first = Get("a-text");
        const second = Get("a-text");
        if ({more}) Update("a-text", {{font_family: "monospace"}});
        const last = Children("a").find(v => v.id === "a-text");
        return JSON.stringify([first.font_size, first.font_family, second.parent, last.font_family, last.font_size]);
    "#
    );
    let mut script = request(&engine, &source);
    script.unchecked = true;
    let output = ink_script::run(script).unwrap();
    let actual: Value = serde_json::from_str(output.result.as_str().unwrap()).unwrap();
    let family = if more { "monospace" } else { "serif" };
    prop_assert_eq!(actual, json!([size, "serif", "a", family, size]));
}

/// A donut chart draws a slice for each value above zero and a legend row for every value. It
/// stops with a reason when the values have no shares.
#[tear_pbt::test]
fn donut_chart_draws_shares_or_explains(values: Vec<u8>, negative: bool, own: bool) {
    let mut engine = Engine::new(board()).unwrap();
    let preset = PRESETS.iter().find(|p| p.id == "donut-chart").unwrap();
    // Most generated lists are longer than the limit, so keep them close to it.
    let values = &values[..values.len().min(12)];
    let mut entries: Vec<String> = (values.iter().enumerate())
        .map(|(i, value)| format!("Part-{i} {value}"))
        .collect();
    if negative {
        entries.push("Loss -1".into());
    }
    let mut request = request(&engine, preset.source);
    request.inputs = [("values".into(), json!(entries.join(", ")))].into();
    if own {
        let colors: Vec<String> = (0..values.len()).map(|i| format!("#0000{i:02X}")).collect();
        request
            .inputs
            .insert("colors".into(), json!(colors.join(" ")));
    }
    let output = ink_script::run(request);
    let problem = if negative {
        Some("“Loss -1” is negative")
    } else if values.is_empty() {
        Some("at least one value")
    } else if values.len() > 10 {
        Some("up to 10 values")
    } else if values.iter().all(|value| *value == 0) {
        Some("add up to zero")
    } else {
        None
    };
    if let Some(problem) = problem {
        let message = output.unwrap_err().message;
        prop_assert!(message.contains(problem), "{message}");
    } else {
        let edit = batch("edit".into(), 0, output.unwrap().commands);
        engine.apply_on(DEFAULT_PAGE, edit).unwrap();
        let nodes = &engine.document().nodes;
        let named = |name: &str| nodes.values().find(|node| node.name == name);
        for (i, value) in values.iter().enumerate() {
            let slice = named(&format!("Part-{i}"));
            prop_assert_eq!(slice.is_some(), *value > 0);
            prop_assert!(named(&format!("Part-{i} legend")).is_some());
            if let (true, Some(slice)) = (own, slice) {
                let fill = json!(slice.fill).to_string().to_uppercase();
                prop_assert!(fill.contains(&format!("#0000{i:02X}")), "{fill}");
            }
        }
    }
}
