use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ink_agent::{Access, Level};
use ink_owner::{ExternalChange, Owner};

const SAVE_INTERVAL: Duration = Duration::from_secs(1);

const USAGE: &str = "\
Keeps one Ink document open for local agents without a window.

Usage: ink-host FILE [--pipe GROUP] [--review-only] [--allow-copy-folder DIR]...

  FILE                     The .ink file to open. It is created if it does not exist.
  --pipe GROUP             Serve only bridges started with the same group (default: ink)
  --review-only            Agents can read, capture and comment, but not change the design
  --allow-copy-folder DIR  Let agents save copies as new files in this folder. Can be repeated

Changes are saved to FILE as they happen. Press Ctrl+C to stop.";

fn main() -> Result<()> {
    let mut file = None;
    let mut pipe = "ink".to_owned();
    let access = Access::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--pipe") => {
                pipe = args
                    .next()
                    .and_then(|value| value.into_string().ok())
                    .context("--pipe needs a group name")?;
            }
            Some("--review-only") => access.set_usual_level(Level::Review),
            Some("--allow-copy-folder") => {
                let folder = args.next().context("--allow-copy-folder needs a folder")?;
                access.allow_copies(&PathBuf::from(folder))?;
            }
            Some(flag) if flag.starts_with('-') => bail!("unexpected option '{flag}'\n\n{USAGE}"),
            _ if file.is_none() => file = Some(PathBuf::from(arg)),
            _ => bail!("ink-host opens one file at a time\n\n{USAGE}"),
        }
    }
    let Some(file) = file else { bail!("{USAGE}") };

    let owner = Owner::open(&file).with_context(|| format!("could not open {}", file.display()))?;
    let stopped = stop_signal()?;
    let server = ink_agent::serve_with(owner.clone(), &pipe, access.clone())?;
    let document = owner.snapshot().document;
    println!("Serving {} ({})", file.display(), document.id);
    println!("Pipe {}", server.pipe());
    for (name, folder) in access.copy_folders() {
        println!(
            "Agents can save copies to \"{name}\" ({})",
            folder.display()
        );
    }
    println!("Press Ctrl+C to stop.");

    // Repeating the same problem every second would bury everything else.
    let mut reported = None;
    while matches!(
        stopped.recv_timeout(SAVE_INTERVAL),
        Err(RecvTimeoutError::Timeout)
    ) {
        if owner.dirty() {
            match owner.save() {
                Ok(()) => reported = None,
                Err(error) => {
                    let message = match error.downcast_ref::<ExternalChange>() {
                        Some(change) => format!(
                            "Not saving: {change}. Open the file in Ink to choose what to keep."
                        ),
                        None => format!("Could not save, trying again: {error:#}"),
                    };
                    if reported.as_ref() != Some(&message) {
                        eprintln!("{message}");
                        reported = Some(message);
                    }
                }
            }
        }
    }
    // Stop accepting edits first, so the last save has everything.
    drop(server);
    if owner.dirty() {
        owner.save().context("could not save before stopping")?;
    }
    Ok(())
}

/// Receives once when the user stops the process, closes its console or signs out.
fn stop_signal() -> Result<Receiver<()>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let stopped = {
        let _guard = runtime.enter();
        signals()?
    };
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        runtime.block_on(stopped);
        let _ = sender.send(());
    });
    Ok(receiver)
}

#[cfg(windows)]
fn signals() -> Result<impl Future<Output = ()> + Send> {
    use tokio::signal::windows;
    let (mut interrupt, mut brk) = (windows::ctrl_c()?, windows::ctrl_break()?);
    let (mut close, mut shutdown) = (windows::ctrl_close()?, windows::ctrl_shutdown()?);
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = brk.recv() => {}
            _ = close.recv() => {}
            _ = shutdown.recv() => {}
        }
    })
}

#[cfg(target_os = "macos")]
fn signals() -> Result<impl Future<Output = ()> + Send> {
    use tokio::signal::unix::{SignalKind, signal};
    let (mut interrupt, mut terminate) = (
        signal(SignalKind::interrupt())?,
        signal(SignalKind::terminate())?,
    );
    let mut close = signal(SignalKind::hangup())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
            _ = close.recv() => {}
        }
    })
}
