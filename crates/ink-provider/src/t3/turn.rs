use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use super::{
    Client,
    actions::{self, Action},
    canvas::Bridge,
    relay,
};
use crate::Session;

/// Each request is a turn in T3 Code, so an agent that repeats itself has to stop.
const MAX_CALLS: usize = 40;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Turn {
    thread_id: String,
    run_id: String,
}

pub(super) async fn run(session: &mut Session, mut cancelled: oneshot::Receiver<()>) -> Result<()> {
    let mut client = tokio::select! {
        _ = &mut cancelled => return Ok(()),
        client = Client::connect() => client?,
    };
    let mut thread = None;
    let result = converse(&mut client, session, &mut thread, cancelled).await;
    if let Some(id) = thread.filter(|_| session.once) {
        let args = json!({"threadId": id, "action": "archive"});
        let _ = timeout(
            Duration::from_secs(5),
            client.call("t3_thread_organize", args),
        )
        .await;
    }
    client.close().await;
    result
}

async fn converse(
    client: &mut Client,
    session: &mut Session,
    thread: &mut Option<String>,
    mut cancelled: oneshot::Receiver<()>,
) -> Result<()> {
    let mut bridge = if let Some(canvas) = &session.canvas {
        tokio::select! {
            biased;
            _ = &mut cancelled => return Ok(()),
            result = Bridge::start(canvas, session.place.scratch()) => Some(result?),
        }
    } else {
        None
    };
    let mut feedback = None;
    let mut calls = 0;
    loop {
        let mut attachments = vec![];
        let prompt = if let Some(result) = feedback.take() {
            result
        } else {
            let Some(message) = (tokio::select! {
                biased;
                _ = &mut cancelled => return Ok(()),
                prompt = session.prompt() => prompt?,
            }) else {
                return Ok(());
            };
            calls = 0;
            if !message.images.is_empty() {
                session.status("Sending images to T3 Code…");
            }
            for image in message.images {
                attachments.push(tokio::select! {
                    biased;
                    _ = &mut cancelled => return Ok(()),
                    attachment = client.upload(image) => attachment?,
                });
            }
            let mut prompt = message.text;
            if let Some(bridge) = &mut bridge {
                session.status("Reading the Ink canvas…");
                tokio::select! {
                    biased;
                    _ = &mut cancelled => return Ok(()),
                    result = bridge.attach(&mut prompt) => result?,
                }
            }
            prompt
        };
        let instance = session
            .provider
            .id
            .strip_prefix("t3:")
            .filter(|id| !id.is_empty())
            .context("Choose a T3 Code provider.")?;
        let model = session.provider.model.trim();
        ensure!(!model.is_empty(), "Choose a T3 Code model.");
        let (tool, mut args) = if let Some(id) = thread.as_deref() {
            // T3 lets the user change a scratch thread's account outside Ink.
            let page = tokio::select! {
                biased;
                _ = &mut cancelled => return Ok(()),
                result = summary(client, id) => result?,
            };
            check_thread(&page, session)?;
            if !attachments.is_empty() && bridge.is_some() {
                // T3 can’t ask for a canvas request in a message with attachments, so they go first.
                let args = json!({
                    "threadId": id,
                    "message": relay::IMAGES,
                    "attachments": std::mem::take(&mut attachments),
                });
                let (turn, stopped) = submit(
                    client,
                    "t3_thread_send_attachments",
                    args,
                    thread.as_deref(),
                    &mut cancelled,
                )
                .await?;
                let seen = !stopped
                    && tokio::select! {
                        biased;
                        _ = &mut cancelled => false,
                        result = turn.wait(client, session, false) => {
                            ensure!(
                                result?["status"] == "completed",
                                "The turn with your images didn’t finish in T3 Code. Try again."
                            );
                            true
                        }
                    };
                if !seen {
                    return turn.interrupt(client).await;
                }
                let page = tokio::select! {
                    biased;
                    _ = &mut cancelled => return Ok(()),
                    result = summary(client, id) => result?,
                };
                check_thread(&page, session)?;
            }
            if attachments.is_empty() {
                ("t3_thread_send", json!({"threadId": id, "mode": "queue"}))
            } else {
                ("t3_thread_send_attachments", json!({"threadId": id}))
            }
        } else {
            let title: String = prompt
                .trim()
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(60)
                .collect();
            (
                "t3_thread_launch",
                json!({
                    "scratch": true,
                    "title": format!("Ink · {title}"),
                    "modelSelection": {"instanceId": instance, "model": model, "options": session.provider.options},
                    "runtimeMode": "approval-required",
                }),
            )
        };
        args["message"] = Value::String(prompt);
        if !attachments.is_empty() {
            args["attachments"] = Value::Array(attachments);
        }
        if bridge.is_some() {
            args["outputSchema"] = actions::schema();
            session.status("Waiting for T3 Code…");
        }
        let (turn, stopped) = submit(client, tool, args, thread.as_deref(), &mut cancelled).await?;
        *thread = Some(turn.thread_id.clone());
        if !stopped {
            tokio::select! {
                biased;
                _ = &mut cancelled => {},
                reply = turn.reply(client, session) => {
                    match reply? {
                        None => session.done()?,
                        Some(Action::Reply { message }) => {
                            session.text(&message)?;
                            session.done()?;
                        }
                        Some(action) => {
                            calls += 1;
                            ensure!(calls <= MAX_CALLS, "Ink stopped after {MAX_CALLS} canvas requests. Send a message to continue.");
                            let bridge = bridge.as_mut().context("Canvas access is off.")?;
                            session.status("Using Ink tools…");
                            feedback = Some(tokio::select! {
                                biased;
                                _ = &mut cancelled => return Ok(()),
                                result = bridge.perform(action, &turn.run_id) => result?,
                            });
                        }
                    }
                    continue;
                }
            }
        }
        return turn.interrupt(client).await;
    }
}

fn check_thread(page: &Value, session: &Session) -> Result<()> {
    let instance = session
        .provider
        .id
        .strip_prefix("t3:")
        .context("Choose a T3 Code provider.")?;
    let model = session.provider.model.trim();
    ensure!(
        page["providerInstanceId"] == instance && page["model"] == model,
        "The provider or model changed in T3 Code. Start a new chat."
    );
    ensure!(
        page["runtimeMode"] == "approval-required",
        "The T3 Code permission mode changed. Start a new chat to use Supervised access."
    );
    Ok(())
}

/// Starts a turn. The second value is whether the user stopped it meanwhile.
async fn submit(
    client: &mut Client,
    tool: &str,
    mut args: Value,
    thread: Option<&str>,
    cancelled: &mut oneshot::Receiver<()>,
) -> Result<(Turn, bool)> {
    args["clientRequestId"] = json!(Uuid::new_v4().to_string());
    // A dropped request may already have started the run. Give T3 time to return its ID.
    let submit = client.call(tool, args);
    tokio::pin!(submit);
    let (sent, stopped) = tokio::select! {
        result = &mut submit => (result?, false),
        _ = cancelled => {
            let sent = timeout(Duration::from_secs(10), submit).await
                .context("T3 Code did not confirm the turn. Check the thread in T3 Code.")??;
            (sent, true)
        }
    };
    let turn: Turn = serde_json::from_value(sent).context("T3 Code did not return a run ID.")?;
    ensure!(
        !turn.thread_id.is_empty()
            && !turn.run_id.is_empty()
            && thread.is_none_or(|id| id == turn.thread_id),
        "T3 Code did not confirm this conversation."
    );
    Ok((turn, stopped))
}

async fn summary(client: &mut Client, thread: &str) -> Result<Value> {
    let args = json!({"threadId": thread, "limit": 1, "runLimit": 1, "maxCharsPerItem": 1});
    let mut page = client.call("t3_thread_read", args).await?;
    ensure!(
        page["thread"]["threadId"] == thread,
        "Unexpected T3 Code thread."
    );
    Ok(page["thread"].take())
}

impl Turn {
    async fn steer(&self, client: &mut Client, session: &Session, message: String) -> Result<()> {
        let page = summary(client, &self.thread_id).await?;
        check_thread(&page, session)?;
        // An outputSchema would force T3 to start a new run. The active run owns the canvas relay.
        if page["activeRunId"] == self.run_id
            && let Some(sent) = client
                .try_call(
                    "t3_thread_send",
                    json!({
                        "threadId": self.thread_id, "mode": "steer", "message": message,
                        "clientRequestId": Uuid::new_v4().to_string()
                    }),
                )
                .await?
        {
            ensure!(
                sent["threadId"] == self.thread_id
                    && sent["runId"] == self.run_id
                    && sent["delivery"] == "steered",
                "Check T3 Code to confirm where the follow-up was sent."
            );
            session.steered();
        } else {
            session.output.lock().unwrap().steer_declined = true;
            (session.wake)();
        }
        Ok(())
    }

    async fn interrupt(&self, client: &mut Client) -> Result<()> {
        // A thread-wide stop would also cancel work started by someone else.
        let args = json!({"threadId": self.thread_id, "runId": self.run_id});
        let interrupted = timeout(
            Duration::from_secs(5),
            client.call("t3_thread_interrupt", args),
        )
        .await
        .context("Check T3 Code to confirm the turn stopped.")??;
        ensure!(
            interrupted["threadId"] == self.thread_id
                && (interrupted["runId"] == self.run_id
                    || interrupted["status"] == "no_active_run"),
            "Check T3 Code to confirm the turn stopped."
        );
        Ok(())
    }

    async fn wait(
        &self,
        client: &mut Client,
        session: &mut Session,
        allow_steering: bool,
    ) -> Result<Value> {
        let mut pending = false;
        loop {
            let args = json!({"threadId": self.thread_id, "runId": self.run_id, "timeoutMs": 4000});
            let result = tokio::select! {
                biased;
                Some(message) = session.steering.recv(), if allow_steering => {
                    self.steer(client, session, message).await?;
                    continue;
                }
                result = client.call("t3_thread_wait", args) => result?,
            };
            ensure!(
                result["threadId"] == self.thread_id,
                "Unexpected T3 Code thread."
            );
            if !result["timedOut"]
                .as_bool()
                .context("Invalid T3 Code wait result.")?
            {
                return Ok(result);
            }
            let thread = summary(client, &self.thread_id).await?;
            let needs_input = thread["pendingRequestCount"].as_u64().unwrap_or(0) > 0;
            if pending != needs_input {
                pending = needs_input;
                session.status(if pending {
                    "Open T3 Code to answer a question or review a request."
                } else {
                    "Waiting for T3 Code…"
                });
            }
        }
    }

    async fn reply(&self, client: &mut Client, session: &mut Session) -> Result<Option<Action>> {
        let result = self.wait(client, session, true).await?;
        // T3 can return a continuation when a run restarted. Only read its own answer.
        let run = result["runId"]
            .as_str()
            .context("Missing T3 Code run ID.")?;
        if session.canvas.is_some()
            && result["status"] == "completed"
            && !result["output"].is_null()
        {
            ensure!(
                run == self.run_id,
                "T3 Code returned a canvas request from another run."
            );
            let action = serde_json::from_value(result["output"].clone())
                .context("T3 Code returned an invalid Ink request. Ask it to try again.")?;
            return Ok(Some(action));
        }
        match result["status"].as_str() {
            Some("completed") => self.read(client, session, run, false).await,
            Some("failed") => self.read(client, session, run, true).await,
            Some("cancelled" | "interrupted" | "rolled_back") => {
                bail!("The turn stopped in T3 Code.")
            }
            _ => bail!("T3 Code did not confirm the end of this turn."),
        }?;
        Ok(None)
    }

    async fn read(
        &self,
        client: &mut Client,
        session: &mut Session,
        run: &str,
        failed: bool,
    ) -> Result<()> {
        let (view, kind) = if failed {
            ("activity", "error")
        } else {
            ("messages", "assistant_message")
        };
        let mut args = json!({
            "threadId": self.thread_id, "view": view, "runLimit": 1, "maxCharsPerItem": 20000,
        });
        loop {
            let page = client.call("t3_thread_read", args.clone()).await?;
            ensure!(
                page["thread"]["threadId"] == self.thread_id,
                "Unexpected T3 Code thread."
            );
            let items = page["items"].as_array().context("Invalid T3 Code reply.")?;
            let item = items.iter().rev().find(|item| {
                item["runId"] == run
                    && item["type"] == kind
                    && item["subagentId"].is_null()
                    && (args["itemId"].is_null() || item["itemId"] == args["itemId"])
            });
            let Some(item) = item else {
                if args["itemId"].is_null()
                    && let Some(before) = page["earlierPosition"].as_u64()
                    && before < args["beforePosition"].as_u64().unwrap_or(u64::MAX)
                {
                    args["beforePosition"] = json!(before);
                    continue;
                }
                if failed {
                    bail!("The turn failed. Check T3 Code for details.");
                }
                bail!("T3 Code did not return the full reply for this turn.");
            };
            let text = item["text"]
                .as_str()
                .context("Missing T3 Code message text.")?;
            if failed {
                bail!(
                    "T3 Code failed. {}",
                    text.chars().take(500).collect::<String>()
                );
            }
            session.text(text)?;
            if item["textTruncated"] != true {
                return Ok(());
            }
            let next = item["nextTextOffset"]
                .as_u64()
                .context("Incomplete T3 Code reply.")?;
            ensure!(
                next > args["textOffset"].as_u64().unwrap_or(0) && item["itemId"].is_string(),
                "Invalid T3 Code reply offset."
            );
            args = json!({
                "threadId": self.thread_id, "itemId": item["itemId"], "textOffset": next,
                "runLimit": 1, "maxCharsPerItem": 20000,
            });
        }
    }
}
