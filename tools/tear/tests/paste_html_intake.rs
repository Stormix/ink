#[path = "../../../crates/ink-agent/src/web/css.rs"]
pub mod css;
#[path = "../../../crates/ink-agent/src/web/grid.rs"]
pub mod grid;
#[path = "../../../crates/ink-agent/src/web/paste/intake.rs"]
mod intake;

use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, RgbaImage};
use intake::parse;
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn supplied_styles_follow_zero_specificity_defaults(gap: u8, padding: u8) {
    let source = format!(
        r#"
        <style>
          :root {{ --space: calc(10px + 6px) }}
          section {{ padding:{padding}px }}
          section .label {{ color:var(--ink, #123456) }}
          section {{ & > strong {{ gap:var(--space) }} }}
        </style>
        <section class="flex items-center gap-4 rounded-xl bg-white p-6" style="gap:{gap}px">
          <strong class="label">Card</strong>
        </section>"#
    );
    let clean = parse(&source).unwrap();
    prop_assert!(clean.css.starts_with(":where("));
    for declaration in [
        "display:flex",
        "align-items:center",
        "gap:16px",
        "border-radius:12px",
        "background-color:#fff",
        "padding:24px",
        "calc(10px + 6px)",
        "section .label",
        "& > strong",
        "gap:var(--space)",
    ] {
        prop_assert!(
            clean.css.contains(declaration),
            "{declaration} in {}",
            clean.css
        );
    }
    prop_assert!(clean.css.find("padding:24px").unwrap() < clean.css.find(":root").unwrap());
    prop_assert!(clean.css.contains(&format!("padding:{padding}px")));
    prop_assert!(clean.html.contains(&format!("style=\"gap:{gap}px;\"")));
    prop_assert!(!clean.html.contains("<style"));
    prop_assert!(clean.blocked.is_empty());
}

#[tear_pbt::test]
fn brackets_only_generate_bounded_values(n: u16) {
    let source = format!(
        r##"<div class="grid grid-cols-2 gap-[19px] w-[{n}px] text-[#c0ffee] bg-[#1234] hover:flex p-[1px;display:none] gap-[1e3px]"></div>"##
    );
    let clean = parse(&source).unwrap();
    prop_assert!(clean.css.contains("repeat(2,minmax(0,1fr))"));
    prop_assert!(clean.css.contains("gap:19px"));
    prop_assert!(clean.css.contains("color:#c0ffee"));
    prop_assert!(clean.css.contains("background-color:#1234"));
    prop_assert_eq!(clean.css.contains(&format!("width:{n}px")), n <= 4096);
    prop_assert!(!clean.css.contains("display:none"));
    for class in ["hover:flex", "p-[1px;display:none]", "gap-[1e3px]"] {
        prop_assert!(clean.unsupported.iter().any(|entry| entry == class));
    }
}

#[tear_pbt::test]
fn grid_utilities_only_emit_bounded_tracks(px: u16, count: u8) {
    let columns = format!("grid-cols-[{px}px_repeat({count},minmax(0,2fr))]");
    let source = format!(
        r#"<div class="grid {columns} col-span-2 row-span-3 grid-cols-[240px_1fr] grid-cols-[repeat(101,1fr)] grid-cols-[1fr_0fr] grid-cols-[10000001px_1fr] grid-cols-[minmax(12ch,1fr)] grid-cols-[1fr;display:none] grid-cols-[url(bad)]"></div>"#
    );
    let clean = parse(&source).unwrap();
    let valid = (1..=99).contains(&count);
    prop_assert_eq!(
        clean.css.contains(&format!(
            "grid-template-columns:{px}px repeat({count},minmax(0,2fr))"
        )),
        valid
    );
    prop_assert_eq!(clean.unsupported.contains(&columns), !valid);
    prop_assert!(clean.css.contains("grid-template-columns:240px 1fr"));
    prop_assert!(clean.css.contains("grid-column:span 2 / span 2"));
    prop_assert!(clean.css.contains("grid-row:span 3 / span 3"));
    prop_assert_eq!(
        clean.css.matches("grid-template-columns:").count(),
        1 + usize::from(valid)
    );
    prop_assert!(!clean.css.contains("display:none"));
    prop_assert!(!clean.css.contains("url("));
}

#[test]
fn long_grid_classes_keep_the_same_track_limit_as_the_editor() {
    let tracks = vec!["minmax(0,1.25fr)"; 100].join("_");
    let clean = parse(&format!(
        r#"<div class="grid grid-cols-[{tracks}] grid-cols-[{tracks}_1fr]"></div>"#
    ))
    .unwrap();
    assert!(clean.skipped.is_empty());
    assert_eq!(clean.unsupported.len(), 1);
    assert_eq!(clean.css.matches("grid-template-columns:").count(), 1);
    assert!(clean.css.contains(&tracks.replace('_', " ")));
}

#[test]
fn capped_grid_keeps_the_authored_limit_when_fewer_columns_fit() {
    let clean = parse(
        r#"<div class="grid gap-4 grid-cols-[repeat(auto-fill,minmax(min(100%,max(170px,(100%_-_32px)_/_3)),1fr))]"></div>"#,
    )
    .unwrap();
    assert!(clean.unsupported.is_empty());
    assert!(clean.css.contains("max(170px,(100% - 32px) / 3)"));
    let template = "repeat(auto-fill, minmax(min(100%, max(170px, 33.3333% - 10.6667px)), 1fr))";
    let columns = grid::parse(template, 1., 16.).unwrap();
    let layout = columns.layout(&[232., 232.], 480., 16.).unwrap();
    assert_eq!(layout.columns, Some(3));
    assert_eq!(layout.min_column, Some(170.));
    assert!(layout.tracks.is_none());
    assert!(grid::parse(template, 1., 8.).is_none());
    let collapsed = grid::parse(&template.replace("auto-fill", "auto-fit"), 1., 16.).unwrap();
    let layout = collapsed.layout(&[392., 392.], 800., 16.).unwrap();
    assert_eq!(layout.columns, Some(2));
    let uncapped = grid::parse("repeat(auto-fill, minmax(170px, 1fr))", 1., 16.).unwrap();
    let layout = uncapped.layout(&[232., 232.], 480., 16.).unwrap();
    assert_eq!(layout.columns, None);
    assert_eq!(layout.min_column, Some(170.));
}

#[test]
fn grid_units_survive_scaling_and_nested_repeats_are_rejected() {
    use ink_model::ColumnTrack::{Fr, Px};

    let Some(grid::Columns::Tracks(tracks)) =
        grid::parse("repeat(2, 20px minmax(0px, 1.5fr)) 2fr", 2., 0.)
    else {
        panic!("missing grid columns");
    };
    assert_eq!(tracks, [Px(40.), Fr(1.5), Px(40.), Fr(1.5), Fr(2.)]);
    for unsupported in [
        "repeat(2, repeat(2, 1fr))",
        "repeat(51, 1fr 2fr)",
        "minmax(96px, 1fr) 1fr",
        "minmax(0px, auto)",
        "20% 1fr",
        "10000000px 1fr",
        "none",
        "",
    ] {
        assert!(grid::parse(unsupported, 2., 0.).is_none(), "{unsupported}");
    }
}

#[tear_pbt::test]
fn resources_never_reach_styles_or_markup(index: u8) {
    let resources = [
        r#"url("https://outside.test/a")"#,
        r#"u\72l(https://outside.test/a)"#,
        "VAR(--other, URL(//outside.test/a))",
        r#"image-set("file:///outside.test" 1x)"#,
        r#"-webkit-image-set("https://outside.test" 1x)"#,
        r#"src("https://outside.test")"#,
        "url(data:image/svg+xml,outside.test)",
    ];
    let value = resources[usize::from(index) % resources.len()];
    let source = format!(
        r#"
        <style>
            @import "https://outside.test";
            @font-face {{ font-family: Bad; src: url(https://outside.test) }}
            :root {{ --bad:{value}; --good:5px }}
            div {{ color:red; background:{value}; padding:8px }}
        </style>
        <div id="card" aria-label="Status" style='background:{value};margin:4px' onclick='run()'>
          <a href="javascript:run()" ping="//outside.test">Label</a>
          <iframe srcdoc="outside.test"></iframe><script>run()</script>
          <img src="file:///outside.test" srcset="//outside.test 1x" onerror="run()">
          <svg viewBox="0 0 16 16" onload="run()">
            <path d="M0 0L16 16" fill='{value}'/>
            <use href="//outside.test"/><foreignObject>outside.test</foreignObject>
          </svg>
        </div>"#
    );
    let clean = parse(&source).unwrap();
    for forbidden in [
        "outside.test",
        "run()",
        "iframe",
        "script",
        "src=",
        "href=",
        "srcset=",
        "onload=",
    ] {
        prop_assert!(
            !clean.html.contains(forbidden),
            "{forbidden} in {}",
            clean.html
        );
        prop_assert!(
            !clean.css.contains(forbidden),
            "{forbidden} in {}",
            clean.css
        );
    }
    prop_assert!(clean.css.contains("--good:5px"));
    prop_assert!(clean.css.contains("color:red"));
    prop_assert!(clean.css.contains("padding:8px"));
    prop_assert!(clean.html.contains("margin:4px"));
    prop_assert!(clean.html.contains("id=\"card\""));
    prop_assert!(clean.html.contains("aria-label=\"Status\""));
    prop_assert!(!clean.html.contains("<img"));
    prop_assert!(
        clean
            .blocked
            .iter()
            .any(|entry| entry == "External, invalid or oversized image")
    );
    prop_assert!(clean.html.contains("viewBox=\"0 0 16 16\""));
    prop_assert!(clean.html.contains("<path"));
    prop_assert!(!clean.blocked.is_empty());
}

#[test]
fn component_sources_offer_the_rendered_html_path() {
    for source in [
        "<Card />",
        "<><div>Hi</div></>",
        "<div className='flex'/>",
        "<section {...props} />",
        "<span>{person.name}</span>",
        "export default () => <div/>",
        "<button onClick={doThing}>Go</button>",
    ] {
        let reason = parse(source).unwrap_err();
        assert!(reason.contains("rendered HTML") && reason.contains("Browser on Canvas"));
    }
    assert!(parse("<script>run()</script>").is_err());
    let clean = parse(r#"<div title="&quot; onclick=&quot;run()">&lt;script&gt;</div>"#).unwrap();
    assert_eq!(
        clean.html,
        r#"<div title="&quot; onclick=&quot;run()">&lt;script&gt;</div>"#
    );
}

#[test]
fn only_decoded_rasters_within_the_shared_pixel_budget_survive() {
    let mut buffer = Cursor::new(Vec::new());
    RgbaImage::new(2001, 2000)
        .write_to(&mut buffer, ImageFormat::Png)
        .unwrap();
    let png = STANDARD.encode(buffer.into_inner());
    let image = format!(r#"<img src="data:image/png;base64,{png}">"#);
    let source = format!(
        r#"{image}{image}<img src="data:image/jpeg;base64,{png}"><img src="data:image/png;base64,PHN2Zy8+">"#
    );
    let clean = parse(&source).unwrap();
    assert_eq!(clean.html.matches("<img").count(), 1);
    assert_eq!(clean.html.matches("src=").count(), 1);
    assert!(clean.html.contains("data:image/png;base64,"));
    assert!(!clean.blocked.is_empty());
}

#[test]
fn oversized_input_and_excessive_depth_fail_before_rendering() {
    assert!(parse(&" ".repeat(2 * 1024 * 1024 + 1)).is_err());
    assert!(parse(&"<div>".repeat(65)).is_err());
    assert!(parse(&"<div>".repeat(64)).is_ok());
    assert!(parse(&"<br>".repeat(4097)).is_err());
    let source = format!(
        "<style>p{{color:{}red}}</style><p>Text</p>",
        " ".repeat(256 * 1024)
    );
    assert!(parse(&source).is_err());
}
