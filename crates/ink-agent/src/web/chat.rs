//! The browser permission for one user message. Only the editor can supply the links and tabs.
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::sync::{Mutex, oneshot};
use tokio::time::timeout;

use super::canvas::{SharedPage, destination};
use crate::wire::Fault;

pub struct Browser {
    links: Vec<String>,
    page: Arc<Mutex<Option<SharedPage>>>,
    open: Box<dyn Fn(OpenPage) + Send + Sync>,
}

pub struct OpenPage {
    url: String,
    browser: Weak<Browser>,
    reply: oneshot::Sender<Result<SharedPage, Fault>>,
}

impl OpenPage {
    pub fn matches(&self, url: &str) -> bool {
        same_address(url, &self.url)
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn pending(&self) -> bool {
        !self.reply.is_closed() && self.browser.strong_count() > 0
    }

    pub fn loaded(self, page: SharedPage) {
        let result = if page.matches(&self.url) {
            Ok(page)
        } else {
            Err(Fault::new(
                "web_not_authorized",
                "The page moved to another address. Ask the user to share the final URL.",
            ))
        };
        let _ = self.reply.send(result);
    }

    pub fn failed(self, reason: &str) {
        let _ = self.reply.send(Err(Fault::new("no_page", reason)));
    }
}

impl Browser {
    pub fn new(
        links: Vec<String>,
        page: Option<SharedPage>,
        open: impl Fn(OpenPage) + Send + Sync + 'static,
    ) -> Self {
        Self {
            links,
            page: Arc::new(Mutex::new(page)),
            open: Box::new(open),
        }
    }

    pub(crate) async fn call(
        browser: &Weak<Self>,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, Fault> {
        let expired = || Fault::new("not_allowed", "This reply has ended.");
        let page = browser.upgrade().ok_or_else(expired)?.page.clone();
        let mut current = page.lock().await;
        if tool == "web_open" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Open {
                url: String,
            }
            let Open { url } = super::parse(arguments.clone())?;
            if !current
                .as_ref()
                .is_some_and(|page| page.current() && page.matches(&url))
            {
                let (reply, result) = oneshot::channel();
                {
                    let access = browser.upgrade().ok_or_else(expired)?;
                    if !access.links.iter().any(|link| same_address(link, &url)) {
                        return Err(Fault::new(
                            "web_not_authorized",
                            "Use an exact URL from the user's current message.",
                        ));
                    }
                    let url = destination(&url).map_err(Fault::invalid)?;
                    (access.open)(OpenPage {
                        url,
                        browser: browser.clone(),
                        reply,
                    });
                }
                *current = None;
                let loaded = timeout(Duration::from_secs(30), result)
                    .await
                    .map_err(|_| {
                        Fault::new(
                            "no_page",
                            "The page took too long to load. Try web_open again.",
                        )
                    })?
                    .map_err(|_| {
                        Fault::new("no_page", "The browser tab closed before the page loaded.")
                    })??;
                *current = Some(loaded);
            }
        }
        let page = current.as_ref().ok_or_else(|| {
            Fault::new(
                "no_page",
                "Call web_open with the URL from the user's message first.",
            )
        })?;
        page.read(tool, arguments).await
    }
}

pub(super) fn same_address(a: &str, b: &str) -> bool {
    fn normalized(url: &str) -> &str {
        if let Some(bare) = url.strip_suffix('/')
            && bare
                .split_once("://")
                .is_some_and(|(_, host)| !host.contains(['/', '?', '#']))
        {
            return bare;
        }
        url
    }
    normalized(a) == normalized(b)
}
