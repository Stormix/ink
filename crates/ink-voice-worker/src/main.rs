//! Turns speech into text for `ink_voice::Engine`, which starts and ends this process.

mod inbox;
mod model;

use std::convert::Infallible;
use std::io;

use ink_voice::wire::{self, Command, Message, Reply};

use inbox::Inbox;
use model::Model;

fn main() {
    let answer = if supported() {
        let Err(message) = serve(&Inbox::open());
        Reply::Failed(message)
    } else {
        Reply::Unsupported
    };
    let _ = wire::reply(&mut io::stdout(), &answer);
    quit();
}

/// Answers until something fails. Ink ends the process when it has no more use for it.
fn serve(inbox: &Inbox) -> Result<Infallible, String> {
    let Message::Command(Command::Load {
        model,
        silence,
        gpu,
    }) = inbox.next()
    else {
        return Err("The speech engine was given no model".into());
    };
    let model = Model::load(&model, &silence, gpu).map_err(|error| error.to_string())?;
    say(&Reply::Done);
    loop {
        let Message::Command(Command::Begin { words }) = inbox.next() else {
            return Err("The speech engine was given sound without a recording".into());
        };
        say(&Reply::Done);
        let text = model
            .listen(inbox, words)
            .map_err(|error| error.to_string())?;
        say(&Reply::Text(text));
    }
}

fn say(reply: &Reply) {
    if wire::reply(&mut io::stdout(), reply).is_err() {
        quit();
    }
}

/// The instructions `-DGGML_NATIVE=OFF` still builds with. See .cargo/config.toml.
fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi2")
            && is_x86_feature_detected!("f16c")
            && is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    true
}

/// Ends the process without exit handlers, which can crash while the engine is working.
fn quit() -> ! {
    #[cfg(windows)]
    // SAFETY: the pseudo handle always names this process.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 0);
    }
    #[cfg(unix)]
    // SAFETY: takes no pointers and does not return.
    unsafe {
        libc::_exit(0)
    }
    #[cfg(windows)]
    std::process::abort()
}
