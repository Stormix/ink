//! Runs one script: a request on stdin, its result on stdout.

mod host;

use std::cell::RefCell;
use std::io::{Read, Write};
use std::rc::Rc;
use std::time::Instant;

use ink_script::{Output, Request, ScriptError, TIME_LIMIT};
use rquickjs::context::EvalOptions;
use rquickjs::{CaughtError, Context, Ctx, Exception, Function, Object, Runtime};
use serde::Deserialize;
use serde_json::{Map, Value};

use host::Host;

const HEAP: usize = 128 * 1024 * 1024;
const SCRIPT_STACK: usize = 1024 * 1024;
/// Room for the script's stack plus the layout and validation it calls into.
const THREAD_STACK: usize = 64 * 1024 * 1024;
const FILE: &str = "script.js";

fn main() {
    let worker = std::thread::Builder::new()
        .stack_size(THREAD_STACK)
        .spawn(|| {
            let mut input = Vec::new();
            std::io::stdin()
                .lock()
                .read_to_end(&mut input)
                .map_err(|e| ScriptError::new(e.to_string()))?;
            let request =
                serde_json::from_slice(&input).map_err(|e| ScriptError::new(e.to_string()))?;
            drop(input);
            run(request)
        });
    let result = worker
        .map_err(|e| ScriptError::new(e.to_string()))
        .and_then(|thread| {
            thread
                .join()
                .unwrap_or_else(|_| Err(ScriptError::new("The script failed inside Ink")))
        });
    let bytes = serde_json::to_vec(&result).expect("results contain only JSON-safe values");
    let mut stdout = std::io::stdout().lock();
    if stdout
        .write_all(&bytes)
        .and_then(|()| stdout.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}

fn run(mut request: Request) -> Result<Output, ScriptError> {
    let host = Rc::new(RefCell::new(Host::new(&mut request)?));
    // The process ends after this run, so freeing its copies of the document would only delay it.
    std::mem::forget(host.clone());
    let internal = |error: rquickjs::Error| ScriptError::new(error.to_string());
    let runtime = Runtime::new().map_err(internal)?;
    runtime.set_memory_limit(HEAP);
    runtime.set_max_stack_size(SCRIPT_STACK);
    let deadline = Instant::now() + TIME_LIMIT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(internal)?;

    let done = context.with(|ctx| {
        evaluate(&ctx, &host, &request)
            .map_err(|error| describe(CaughtError::from_error(&ctx, error), deadline))
    });
    let mut host = host.borrow_mut();
    // However the script ended, it did so without the answer it asked for.
    if let Some(call) = host.pending.take() {
        return Ok(Output {
            pending: Some(call),
            ..Output::default()
        });
    }
    // A read can be what applies an earlier edit, and the edit's own line is the one to fix.
    let done = done.map_err(|error| match host.refused.take() {
        Some(refused) if refused.line.is_some() && refused.message == error.message => refused,
        _ => error,
    });
    let output = done.and_then(|done| {
        if request.check || !request.unchecked {
            host.flush()?;
            host.verify()?;
        } else {
            host.settle()?;
        }
        Ok(Output {
            issues: host.issues(request.check),
            tests_failed: host.tests_failed(request.check),
            after: std::mem::take(&mut host.after),
            pending: None,
            commands: host.take_commands(),
            logs: host.take_logs(),
            read: std::mem::take(&mut host.read),
            result: done.result,
            selection: done.selection,
            frame: done.frame,
            globals: done.globals,
        })
    });
    output.map_err(|error| ScriptError {
        logs: host.take_logs(),
        ..error
    })
}

#[derive(Deserialize)]
struct Done {
    result: Value,
    selection: Option<Vec<String>>,
    frame: Option<String>,
    globals: Map<String, Value>,
}

fn evaluate<'js>(
    ctx: &Ctx<'js>,
    host: &Rc<RefCell<Host>>,
    request: &Request,
) -> rquickjs::Result<Done> {
    let bridge = Function::new(ctx.clone(), {
        let host = host.clone();
        move |ctx: Ctx<'js>, op: String, argument: String| {
            let mut host = host.borrow_mut();
            host.call(&op, &argument).map_err(|error| {
                let thrown = Exception::throw_message(&ctx, &error.message);
                host.refused = Some(error);
                thrown
            })
        }
    })?;
    let setup: Function = ctx.eval_with_options(include_str!("prelude.js"), options("ink.js"))?;
    let settings = host.borrow_mut().settings(request);
    let finish: Function = setup.call((bridge, settings.to_string()))?;

    // On the first line, so line numbers in errors match the file.
    let wrapped = format!("(function () {{{}\n}})", request.source);
    let script: Function = ctx.eval_with_options(wrapped, options(FILE))?;
    let value: rquickjs::Value = script.call(())?;
    if value.is_promise() {
        return Err(Exception::throw_message(
            ctx,
            "Scripts run from top to bottom and cannot wait for promises",
        ));
    }
    let done: String = finish.call((value,))?;
    serde_json::from_str(&done).map_err(|error| Exception::throw_message(ctx, &error.to_string()))
}

fn options(file: &str) -> EvalOptions {
    let mut options = EvalOptions::default();
    // Lets `hero = Insert(…)` make a variable without declaring it.
    options.strict = false;
    options.filename = Some(file.into());
    options
}

fn describe(error: CaughtError, deadline: Instant) -> ScriptError {
    if Instant::now() >= deadline {
        return ScriptError::new(format!(
            "The script ran for more than {} seconds",
            TIME_LIMIT.as_secs()
        ));
    }
    match error {
        CaughtError::Exception(exception) => {
            let line = exception
                .stack()
                .and_then(|stack| line(&stack))
                .or_else(|| property(exception.as_object(), "lineNumber"));
            let message = exception.message().unwrap_or_default();
            ScriptError {
                message: if message.is_empty() {
                    "The script threw an error without a message".into()
                } else {
                    message
                },
                line,
                logs: vec![],
            }
        }
        CaughtError::Value(value) => ScriptError::new(
            value
                .as_string()
                .and_then(|text| text.to_string().ok())
                .unwrap_or_else(|| "The script threw a value that is not an error".into()),
        ),
        CaughtError::Error(error) => ScriptError::new(error.to_string()),
    }
}

fn property(object: &Object, name: &str) -> Option<u32> {
    object.get::<_, Option<u32>>(name).ok().flatten()
}

/// The innermost line of the user's script in a stack trace.
fn line(stack: &str) -> Option<u32> {
    let (_, rest) = stack.split_once(&format!("{FILE}:"))?;
    let digits = rest.find(|c: char| !c.is_ascii_digit());
    rest[..digits.unwrap_or(rest.len())].parse().ok()
}
