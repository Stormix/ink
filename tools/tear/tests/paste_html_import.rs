use ink_agent::web::{canvas, paste};
use ink_engine::Engine;
use ink_model::{Batch, ColumnTrack, Direction, Document, Kind, Term, Variable, VariableKind};
use std::{io::ErrorKind, net::TcpListener, sync::atomic::AtomicBool};
use tear_pbt::prelude::*;

#[path = "paste_html_import/fonts.rs"]
mod fonts;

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
          main { width: 480px }
          #card > div { width: 32px; height: 24px; background: var(--ink) }
          #card > div:last-child { background: #123456 }
          .grid > div, #mixed > div { height: 24px; background: #aaa }
          #mixed { display: grid; grid-template-columns: 80px 1fr; gap: calc(10px + 6px) }
          #pixels { grid-template-columns: 240px 240px }
          #unsupported { grid-template-columns: minmax(12ch,1fr) 1fr }
          #drift { grid-template-columns: .25fr .25fr }
          #auto { grid-template-columns: repeat(auto-fit,minmax(100px,1fr)) }
          #capped { gap: 16px; grid-template-columns: repeat(auto-fill,minmax(min(100%,max(170px,(100% - 32px) / 3)),1fr)) }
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
          <div id="sidebar" class="grid grid-cols-[240px_minmax(0,1fr)]"><div></div><div></div></div>
          <div id="weighted" class="grid grid-cols-[80px_1fr_2fr] gap-2 p-2">
            <div class="col-span-2"></div><div></div>
          </div>
          <div id="pixels" class="grid"><div></div><div></div></div>
          <div id="unsupported" class="grid"><div></div><div></div></div>
          <div id="drift" class="grid"><div></div><div></div></div>
          <div id="offset" class="grid grid-cols-2"><div style="grid-column:2"></div></div>
          <div id="auto" class="grid"><div></div><div></div></div>
          <div id="capped" class="grid"><div></div><div></div></div>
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
        Some(&doc),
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
    prop_assert!(grid.layout.tracks.is_none());
    use ColumnTrack::{Fr, Px};
    let mixed = named("div#mixed");
    let sidebar = named("div#sidebar");
    let pixels = named("div#pixels");
    let weighted = named("div#weighted");
    for (node, tracks) in [
        (mixed, vec![Px(80.), Fr(1.)]),
        (sidebar, vec![Px(240.), Fr(1.)]),
        (pixels, vec![Px(240.), Px(240.)]),
        (weighted, vec![Px(80.), Fr(1.), Fr(2.)]),
    ] {
        prop_assert_eq!(node.layout.direction, Direction::Grid);
        prop_assert_eq!(node.layout.tracks.as_ref(), Some(&tracks));
        prop_assert_eq!(node.layout.columns, None);
        prop_assert_eq!(node.layout.min_column, None);
    }
    prop_assert_eq!(imported.nodes[&weighted.children[0]].flow.column_span, 2);
    let auto = named("div#auto");
    let capped = named("div#capped");
    prop_assert_eq!(auto.layout.min_column, Some(100.));
    prop_assert_eq!(auto.layout.columns, Some(2));
    prop_assert_eq!(capped.layout.min_column, Some(170.));
    prop_assert_eq!(capped.layout.columns, Some(3));
    for width in [480., 800.] {
        let mut resized = imported.clone();
        resized.nodes.get_mut(&imported.roots[0]).unwrap().width = width;
        let scene = ink_scene::resolve(&resized);
        let cell = |grid: &ink_model::Node, i: usize| scene.get(&grid.children[i]).unwrap().local;
        prop_assert_eq!(cell(sidebar, 0).width, 240.);
        prop_assert_eq!(cell(sidebar, 1).x, 240.);
        prop_assert_eq!(cell(sidebar, 1).width, width - 240.);
        prop_assert_eq!(cell(mixed, 0).width, 80.);
        prop_assert_eq!(cell(mixed, 1).x, 96.);
        prop_assert_eq!(cell(mixed, 1).width, width - 96.);
        prop_assert_eq!(cell(pixels, 1).width, 240.);
        let share = (width - 112.) / 3.;
        prop_assert!((cell(weighted, 0).width - (88. + share)).abs() < 0.01);
        prop_assert!((cell(weighted, 1).x - (104. + share)).abs() < 0.01);
        prop_assert!((cell(weighted, 1).width - 2. * share).abs() < 0.01);
        prop_assert_eq!(cell(auto, 1).width, width / 2.);
        prop_assert_eq!(
            cell(capped, 0).width,
            if width == 480. { 232. } else { 256. }
        );
    }
    let fixed = report["layout"]["fixed"].as_array().unwrap();
    for (name, x, reason) in [
        ("div#unsupported", 240., "grid column rule"),
        ("div#drift", 120., "column widths"),
        ("div#offset", 240., "would put"),
    ] {
        let node = named(name);
        prop_assert_eq!(node.layout.direction, Direction::Free);
        prop_assert_eq!(imported.nodes[node.children.last().unwrap()].x, x);
        prop_assert!(fixed.iter().any(|entry| {
            entry["id"] == node.id && entry["reason"].as_str().unwrap().contains(reason)
        }));
    }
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

#[test]
fn exported_custom_columns_reimport_as_a_resizable_grid() {
    use ink_model::{Fill, Layout, Node, Sizing};
    use ink_scene::{CodeOptions, CodeStyle, code, resolve};

    let tracks = ColumnTrack::parse_list("240px 1fr").unwrap();
    let mut source = Document::default();
    let mut frame = Node {
        id: "board".into(),
        name: "Board".into(),
        kind: Kind::Frame,
        width: 480.,
        height: 48.,
        layout: Layout {
            direction: Direction::Grid,
            tracks: Some(tracks.clone()),
            ..Layout::default()
        },
        ..Node::default()
    };
    for (id, color) in [("sidebar", "#123456"), ("content", "#345678")] {
        frame.children.push(id.into());
        source.nodes.insert(
            id.into(),
            Node {
                id: id.into(),
                name: id.into(),
                width_mode: Sizing::Fill,
                height: 48.,
                fill: Some(Fill::Solid {
                    color: color.into(),
                }),
                ..Node::default()
            },
        );
    }
    source.roots.push(frame.id.clone());
    source.nodes.insert(frame.id.clone(), frame);
    let saved = serde_json::to_vec(&source).unwrap();
    let source: Document = serde_json::from_slice(&saved).unwrap();
    assert_eq!(source.version, 2);
    let scene = resolve(&source);
    for style in [CodeStyle::Css, CodeStyle::Tailwind] {
        let html = code(
            &source,
            &scene,
            &["board"],
            CodeOptions {
                style,
                page: false,
                ..CodeOptions::default()
            },
        )
        .unwrap()
        .markup;
        let doc = Document::default();
        let edit = paste::preview(
            canvas::installed().unwrap(),
            &html,
            [480, 640],
            &doc.pages[0].id,
            doc.revision,
            Some(&doc),
            &AtomicBool::new(false),
        )
        .unwrap()
        .finalize(&doc.design.variables)
        .with_fonts(&doc.fonts);
        let mut engine = Engine::new(doc).unwrap();
        engine
            .apply(Batch {
                author: "human".into(),
                request_id: "reimport".into(),
                label: edit.label,
                base_revision: 0,
                commands: edit.commands,
            })
            .unwrap();
        let mut reopened = engine.document().clone();
        let grid = reopened
            .nodes
            .values_mut()
            .find(|n| n.layout.tracks.as_ref() == Some(&tracks))
            .unwrap_or_else(|| panic!("{style:?}: {}\n{html}", edit.report));
        grid.width = 800.;
        grid.width_mode = Sizing::Fixed;
        let children = grid.children.clone();
        let resolved = resolve(&reopened);
        assert_eq!(resolved.get(&children[0]).unwrap().local.width, 240.);
        assert_eq!(resolved.get(&children[1]).unwrap().local.width, 560.);
    }
}
