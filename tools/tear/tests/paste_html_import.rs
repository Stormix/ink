use ink_agent::web::{canvas, paste};
use ink_engine::Engine;
use ink_model::{Batch, Direction, Document, Kind, Term, Variable, VariableKind};
use std::{io::ErrorKind, net::TcpListener, sync::atomic::AtomicBool};
use tear_pbt::prelude::*;

/// Exercise the real CSS cascade, snapshot and import as one document edit.
// Every trial starts a fresh browser. The default 30 s generation budget cannot fit 100 launches.
#[tear_pbt::test(profile = "nightly", runs = 100)]
fn static_html_import(conflicts: u8) {
    let browser = canvas::installed().expect("Paste HTML needs Chrome or Edge");
    let trap = TcpListener::bind("127.0.0.1:0").unwrap();
    trap.set_nonblocking(true).unwrap();
    let address = trap.local_addr().unwrap();
    let html = r#"
        <style>
          :root { --ink: #123456; --space: 19px; --other: 16px }
          main { width: 360px }
          #card > div { width: 32px; height: 24px; background: var(--ink) }
          #card > div:last-child { background: #123456 }
          #equal > div, #mixed > div { height: 24px; background: #aaa }
          #mixed { display: grid; grid-template-columns: 80px 1fr; gap: calc(10px + 6px) }
          #label { font-family: 'Ink Missing Test', sans-serif; color: var(--ink) }
          #clipped { width: 24px; height: 24px; background: red; clip-path: circle(40%) }
          #remote { border: 3px double red; background-image: url(http://TRAP/style) }
        </style>
        <main>
          <div id="card" class="flex items-center gap-4 rounded-xl bg-white p-6">
            <div id="bound"></div><div id="literal"></div>
          </div>
          <div id="equal" class="grid grid-cols-2 gap-[19px]"><div></div><div></div></div>
          <div id="mixed"><div></div><div></div></div>
          <div id="override" class="flex gap-4" style="gap:var(--space)">
            <div style="width:24px;height:24px;background:red"></div>
            <div style="width:24px;height:24px;background:blue"></div>
          </div>
          <div id="label">Ready 🚀 <strong>go</strong></div>
          <svg width="20" height="20" viewBox="0 0 20 20"><path d="M1 1L19 1L10 19Z"/></svg>
          <div id="clipped"></div>
          <div id="remote">Safe</div>
          <img src="http://TRAP/image" onerror="document.querySelector('#label').textContent='handler ran'">
          <script>document.querySelector('#label').textContent='script ran'; fetch('http://TRAP/script')</script>
        </main>
    "#.replace("TRAP", &address.to_string());
    let mut doc = Document::default();
    let collisions = 1 + conflicts % 4;
    for suffix in 1..=collisions {
        let name = if suffix == 1 {
            "ink".into()
        } else {
            format!("ink {suffix}")
        };
        doc.design.variables.insert(
            name,
            Variable::new(VariableKind::Color, Term::Text("#654321".into())),
        );
    }
    doc.design.variables.insert(
        "space".into(),
        Variable::new(VariableKind::Number, Term::Number(19.)),
    );
    let preview = paste::preview(
        browser,
        &html,
        [480, 640],
        &doc.pages[0].id,
        doc.revision,
        &AtomicBool::new(false),
    );
    prop_assert_eq!(trap.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    let preview = preview.unwrap();
    prop_assert!(preview.preview.is_some());
    let edit = preview
        .finalize(&doc.design.variables)
        .with_fonts(&doc.fonts);
    let report = &edit.report;
    let renamed = format!("ink {}", collisions + 1);
    let variables = report["variables"].as_array().unwrap();
    prop_assert_eq!(variables.len(), 2);
    prop_assert!(
        variables.iter().any(|entry| entry["name"] == renamed
            && entry["renamed"] == true
            && entry["new"] == true)
    );
    prop_assert!(
        variables
            .iter()
            .any(|entry| entry["name"] == "space" && entry["new"] == false)
    );
    prop_assert!(
        report["missing_fonts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "Ink Missing Test")
    );
    prop_assert!(
        report["skipped_styles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "border-style")
    );
    prop_assert!(!report["pictures"].as_array().unwrap().is_empty());
    prop_assert!(!report["blocked_resources"].as_array().unwrap().is_empty());
    let mut engine = Engine::new(doc.clone()).unwrap();
    engine
        .apply(Batch {
            author: "human".into(),
            request_id: "paste".into(),
            label: edit.label,
            base_revision: doc.revision,
            commands: edit.commands,
        })
        .unwrap();
    let imported = engine.document();
    prop_assert_eq!(&imported.roots, &[edit.root]);
    prop_assert!(!imported.assets.is_empty());
    prop_assert!(imported.nodes.values().any(|node| node.kind == Kind::Path));
    let named = |name: &str| {
        imported
            .nodes
            .values()
            .find(|node| node.name == name)
            .unwrap()
    };
    let card = named("div#card");
    prop_assert_eq!(card.layout.direction, Direction::Row);
    prop_assert_eq!(card.layout.gap, 16.);
    prop_assert_eq!(card.radius, 12.);
    prop_assert_eq!(card.layout.padding, [24.; 4]);
    prop_assert!(!card.design.bindings.contains_key("layout.gap"));
    prop_assert_eq!(&named("div#bound").design.bindings["fill"], &renamed);
    prop_assert!(!named("div#literal").design.bindings.contains_key("fill"));
    prop_assert_eq!(
        &named("div#override").design.bindings["layout.gap"],
        "space"
    );
    let grid = named("div#equal");
    prop_assert_eq!(grid.layout.direction, Direction::Grid);
    prop_assert_eq!(grid.layout.columns, Some(2));
    prop_assert_eq!(grid.layout.gap, 19.);
    let mixed = named("div#mixed");
    prop_assert_eq!(mixed.layout.direction, Direction::Free);
    prop_assert_eq!(imported.nodes[&mixed.children[1]].x, 96.);
    let fixed = report["layout"]["fixed"].as_array().unwrap();
    prop_assert!(fixed.iter().any(|entry| {
        entry["id"] == mixed.id
            && entry["reason"]
                .as_str()
                .unwrap()
                .contains("different widths")
    }));
    let label = imported
        .nodes
        .values()
        .find(|node| node.text == "Ready 🚀 go")
        .unwrap();
    prop_assert!(
        label
            .typography
            .spans
            .iter()
            .any(|span| span.start == 9 && span.end == 11 && span.font_weight == Some(700))
    );
    engine.undo("human", "undo-paste", None, true).unwrap();
    let after = engine.document();
    prop_assert_eq!(&after.design, &doc.design);
    prop_assert_eq!(&after.assets, &doc.assets);
    prop_assert_eq!(&after.nodes, &doc.nodes);
    prop_assert_eq!(&after.roots, &doc.roots);
}
