use super::{ChatAccess, Client, Server, transport};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_agent::web::canvas::{self, Action, Canvas, Event, Setup};
use ink_agent::web::chat::Browser;
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tear_host::{Failure, expect_eq};

pub(super) fn check(group: &str, server: &Server) -> Result<(), Failure> {
    let grant = server.chat(ChatAccess::ReviewOnly, "Designer");
    let mut chat = Client::code(group, "Designer", server.pipe(), Some(&grant))?;
    let edit = server.chat(ChatAccess::Edit, "Editor");
    let mut other = Client::open(group, "Editor", Some(server.pipe()), Some(&edit))?;
    let available = |chat: &mut Client| {
        chat.tool("get_state", json!({}))
            .map(|v| v["also_available"]["web_pages"].clone())
    };
    expect_eq!("initially-private", available(&mut chat)?, false);

    let listener = TcpListener::bind("127.0.0.1:0").map_err(transport)?;
    let url = format!("http://{}/", listener.local_addr().map_err(transport)?);
    let (open, requests) = mpsc::channel();
    grant.share_browser(Some(Browser::new(
        vec![url.clone()],
        None,
        move |request| {
            let _ = open.send(request);
        },
    )));
    expect_eq!("can-open-link", available(&mut chat)?, true);
    let source = format!(
        r#"
        const page = Call("web_open", {{url: "{url}"}});
        const outline = Call("web_inspect", {{styles:true}}).outline;
        Call("web_capture");
        return {{title: page.title, outline}};
    "#
    );
    let reading = std::thread::spawn(move || {
        let result = chat.rpc(
            "tools/call",
            json!({"name":"execute","arguments":{
                "document_id":"board","dry_run":true,"source":source
            }}),
        );
        (chat, result)
    });
    let request = requests
        .recv_timeout(Duration::from_secs(8))
        .map_err(transport)?;
    expect_eq!("opens-prompt-url", request.url(), url.as_str());
    expect_eq!("open-pending", request.pending(), true);
    let (wake, events) = mpsc::channel();
    let setup = Setup {
        engine: Default::default(),
        program: canvas::installed().ok_or_else(|| transport("Chat needs Chrome or Edge"))?,
        url: request.url().to_owned(),
        size: [640, 480],
        scale: 1.,
        dark: false,
    };
    let tab = Canvas::tab(setup, move || {
        let _ = wake.send(());
    })
    .map_err(transport)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(transport)?;
    let mut stream = runtime
        .block_on(async {
            listener.set_nonblocking(true)?;
            let server = tokio::net::TcpListener::from_std(listener)?;
            let (stream, _) =
                tokio::time::timeout(Duration::from_secs(10), server.accept()).await??;
            stream.into_std()
        })
        .map_err(transport)?;
    stream.set_nonblocking(false).map_err(transport)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(transport)?;
    for line in BufReader::new(&stream).lines() {
        if line.map_err(transport)?.is_empty() {
            break;
        }
    }
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>Portfolio</title><h1>Live hero</h1>").map_err(transport)?;
    drop(stream);
    let wait = |ready: fn(&Event) -> bool| {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            events
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .map_err(transport)?;
            for (epoch, event) in tab.take() {
                if ready(&event) {
                    return Ok(epoch);
                }
                if let Event::Failed(reason) | Event::Unavailable(reason) = event {
                    return Err(transport(reason));
                }
            }
        }
    };
    let epoch = wait(|e| matches!(e, Event::Loading(false)))?;
    let page = tab
        .share(epoch, &url)
        .ok_or_else(|| transport("missing page"))?;
    expect_eq!(
        "origin-without-slash",
        page.matches(url.trim_end_matches('/')),
        true
    );
    expect_eq!(
        "exact-query",
        page.matches(&format!("{url}?private")),
        false
    );
    request.loaded(page.clone());
    let (mut chat, result) = reading.join().map_err(|_| transport("Chat stopped"))?;
    let result = result?;
    let reply: serde_json::Value =
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or_default())
            .map_err(transport)?;
    expect_eq!("opened-page-title", reply["result"]["title"], "Portfolio");
    expect_eq!(
        "other-chat",
        other.tool("web_inspect", json!({}))?["error"]["code"],
        "web_not_authorized"
    );
    expect_eq!(
        "live-text",
        result["content"][0]["text"]
            .as_str()
            .is_some_and(|s| s.contains("Live hero")),
        true
    );
    expect_eq!(
        "live-picture",
        result["content"][1]["mimeType"],
        "image/png"
    );
    let png = STANDARD
        .decode(result["content"][1]["data"].as_str().unwrap_or_default())
        .map_err(transport)?;
    let image = image::load_from_memory(&png).map_err(transport)?;
    expect_eq!(
        "viewport-pixels",
        (image.width(), image.height()),
        (640, 480)
    );
    grant.share_browser(None);
    expect_eq!("turn-ended", available(&mut chat)?, false);
    let redirected = page.clone();
    edit.share_browser(Some(Browser::new(
        vec![url.clone(), format!("{url}redirect")],
        Some(page.clone()),
        move |request| {
            request.loaded(redirected.clone());
        },
    )));
    for name in ["web_act", "web_import", "web_close"] {
        let blocked = other.tool(name, json!({}))?;
        expect_eq!("read-only-page", blocked["error"]["code"], "not_allowed");
    }
    expect_eq!(
        "edit-reads",
        other.tool("web_open", json!({"url":url}))?["title"],
        "Portfolio"
    );
    expect_eq!(
        "no-navigation",
        other.tool("web_open", json!({"url":format!("{url}private")}))?["error"]["code"],
        "web_not_authorized"
    );
    tab.send(epoch, Action::Navigate(format!("{url}#next")));
    let next = wait(|e| matches!(e, Event::Route(_)))?;
    expect_eq!("old-visit-unavailable", page.current(), false);
    expect_eq!(
        "visit-ended",
        other.tool("web_inspect", json!({}))?["error"]["code"],
        "no_page"
    );
    expect_eq!(
        "redirect-cannot-share-another-url",
        other.tool("web_open", json!({"url":format!("{url}redirect")}))?["error"]["code"],
        "web_not_authorized"
    );
    edit.share_browser(Some(Browser::new(
        vec![],
        tab.share(next, &format!("{url}#next")),
        |_| {},
    )));
    drop(tab);
    expect_eq!(
        "tab-closed",
        other.tool("web_capture", json!({}))?["error"]["code"],
        "no_page"
    );
    Ok(())
}
