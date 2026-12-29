//! One static fragment in a fresh Chromium process, never in the browser's shared tab pool.

pub(super) mod fonts;
mod intake;

use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;

use super::{
    Access, Import, Session,
    browser::failed,
    canvas::{Edit, decode},
    grid,
    session::Page,
};
use crate::wire::Fault;

const SHELL: &str = r#"<!doctype html>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; frame-src 'none'">
<meta http-equiv="x-dns-prefetch-control" content="off">
<title>Pasted HTML</title>
<style>:where(body) { margin: 0; display: flow-root } :where(body *) { box-sizing: border-box }</style><body></body>"#;

/// Run on a worker thread. Dropping the future also drops the only owner of the private
/// browser context, including on cancellation or when Chromium stops responding.
pub fn preview(
    program: PathBuf,
    raw: &str,
    viewport: [u32; 2],
    page: &str,
    base: u64,
    destination: Option<&ink_model::Document>,
    cancel: &AtomicBool,
) -> Result<Edit, String> {
    if !viewport.iter().all(|side| (200..=4096).contains(side)) {
        return Err("Choose a viewport between 200 and 4096 px on each side.".into());
    }
    let clean = intake::parse(raw)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|error| error.to_string())?;
    let result = runtime.block_on(async {
        let cancelled = async {
            while !cancel.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            biased;
            _ = cancelled => Err("Preview cancelled".into()),
            _ = tokio::time::sleep(Duration::from_secs(20)) =>
                Err("Preview timed out. Try a smaller fragment.".into()),
            result = render(program, clean, viewport, page, base, destination) =>
                result.map_err(|fault| fault.message),
        }
    });
    runtime.shutdown_background();
    result
}

async fn render(
    program: PathBuf,
    clean: intake::Clean,
    [width, height]: [u32; 2],
    page_id: &str,
    base: u64,
    destination: Option<&ink_model::Document>,
) -> Result<Edit, Fault> {
    // Session::start installs Fetch interception before returning. An empty rule set
    // also tells Chromium's resolver to fail every host lookup.
    let session = Session::start(Arc::new(Access::offline(program))).await?;
    session.send("Network.enable", json!({})).await?;
    session
        .send(
            "Network.emulateNetworkConditions",
            json!({
                "offline": true, "latency": 0, "downloadThroughput": 0, "uploadThroughput": 0
            }),
        )
        .await?;
    session
        .send(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width":width, "height":height, "deviceScaleFactor":1, "mobile":false
            }),
        )
        .await?;
    let tree = session.send("Page.getFrameTree", json!({})).await?;
    let frame = tree["frameTree"]["frame"]["id"]
        .as_str()
        .ok_or_else(|| failed("Chromium could not create the preview."))?;
    session
        .send(
            "Page.setDocumentContent",
            json!({"frameId":frame, "html":SHELL}),
        )
        .await?;
    let world = session
        .send(
            "Page.createIsolatedWorld",
            json!({"frameId":frame, "worldName":"ink"}),
        )
        .await?;
    let page = Page {
        frame: frame.to_owned(),
        context: world["executionContextId"]
            .as_i64()
            .ok_or_else(|| failed("Chromium could not isolate the preview."))?,
    };

    // Install the helpers before any element can create named properties on Window.
    // The style text and fragment are JSON strings, never interpolated into the shell.
    let content = json!([clean.css, clean.html]);
    let element = session
        .run(
            &page,
            &format!(
                "{}\n{}\n{}\n({})(...{})",
                include_str!("page.js"),
                include_str!("import.js"),
                include_str!("paste/fonts.js"),
                include_str!("paste.js"),
                content
            ),
        )
        .await?;
    let fonts = fonts::load(&session, &page, destination, &element["families"]).await?;
    let element = element["selector"]
        .as_str()
        .ok_or_else(|| failed("No visible HTML to import."))?;
    let area = session.area_of(&page, element).await?;
    if area.width < 1. || area.height < 1. {
        return Err(failed("No visible HTML to import."));
    }
    if area.width.max(area.height) > 16_000. || area.width * area.height > 32_000_000. {
        return Err(failed("The layout is too large. Paste a smaller section."));
    }
    let import: Import = super::parse(json!({
        "document_id":"local", "page_id":page_id, "base_revision":base,
        "request_id":uuid::Uuid::new_v4().to_string(), "x":0, "y":0,
        "label":"Paste HTML", "element":element, "max_layers":1500
    }))?;
    import.check()?;
    let prepared = import
        .run_loaded(&session, &page, None, Some(fonts))
        .await?;
    let mut edit = Edit::from_prepared(prepared, 0, true, page_id.into(), base)?;
    edit.report["blocked_resources"] = json!(clean.blocked);
    edit.report["skipped"] = json!(clean.skipped);
    edit.report["unsupported"] = json!(clean.unsupported);
    let scale = (1024. / area.width.max(area.height)).min(1.);
    session
        .send(
            "Emulation.setDefaultBackgroundColorOverride",
            json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } }),
        )
        .await?;
    let png = session.shoot(area, scale).await?;
    let bytes = STANDARD
        .decode(png)
        .map_err(|_| failed("Could not read the HTML preview."))?;
    edit.preview = Some(decode(&bytes)?);
    Ok(edit)
}
