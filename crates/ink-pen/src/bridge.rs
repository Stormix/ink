//! Transfers through the Pen MCP server that ships with Pen 2.0.6.
//!
//! Pen opens a document it is asked for by address, and when that fails it runs the call against
//! the document that was focused last without saying so. So Ink only names documents that Pen
//! lists as open, and trusts none of those addresses. An export runs only in a document that
//! holds a single layer named with a one-time marker, and checks that in the same transaction
//! that writes. An import only reads, and only the focused document, which it checks before and
//! after.

use crate::files::Images;
use crate::source::Object;
use crate::{export, import};
use ink_model::Document;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use uuid::Uuid;

const MARKER: &str = "Ink destination ";
const QUICK: Duration = Duration::from_secs(20);
const SLOW: Duration = Duration::from_secs(120);

/// A document that Pen reports as open. Show the focused one to the user before importing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub uri: String,
    pub name: String,
    /// The one the user worked in last.
    pub focused: bool,
}

/// A new marker for one export. The user creates an empty Pen document, adds one rectangle and
/// gives it this name.
pub fn new_marker() -> String {
    format!("{MARKER}{}", Uuid::new_v4())
}

pub struct Bridge {
    process: Child,
    input: ChildStdin,
    output: Receiver<String>,
    next: u64,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Pen's MCP server: the file `INK_PEN_SERVER` names, or where the Windows installer puts it for
/// the current user.
pub fn default_server() -> Option<PathBuf> {
    let path = match std::env::var_os("INK_PEN_SERVER") {
        Some(path) => PathBuf::from(path),
        None => Path::new(&std::env::var_os("LOCALAPPDATA")?)
            .join("Programs/Pen/resources/app.asar.unpacked/out/mcp-server-windows-x64.exe"),
    };
    path.is_file().then_some(path)
}

impl Bridge {
    /// Starts Pen's MCP server and checks its tools and schema version. Pen must be running.
    pub fn start(server: Option<&Path>) -> Result<Self, String> {
        let server = match server {
            Some(server) => server.to_owned(),
            None => default_server().ok_or("Pen's MCP server was not found. Is Pen installed?")?,
        };
        let mut command = Command::new(&server);
        command
            .args(["--app", "desktop"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut process = command
            .spawn()
            .map_err(|error| format!("Cannot start {}: {error}", server.display()))?;
        let input = process
            .stdin
            .take()
            .ok_or("Pen's MCP server has no input")?;
        let lines = BufReader::new(
            process
                .stdout
                .take()
                .ok_or("Pen's MCP server has no output")?,
        );
        let (send, output) = channel();
        std::thread::spawn(move || {
            for line in lines.lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut bridge = Self {
            process,
            input,
            output,
            next: 0,
        };
        bridge.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "ink", "version": env!("CARGO_PKG_VERSION") },
            }),
            QUICK,
        )?;
        bridge.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        bridge.check_server()?;
        Ok(bridge)
    }

    fn check_server(&mut self) -> Result<(), String> {
        let tools = self.request("tools/list", json!({}), QUICK)?;
        let tools = tools
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let tool = |name: &str| {
            tools
                .iter()
                .find(|tool| tool.get("name") == Some(&json!(name)))
        };
        let takes_uri = tool("execute")
            .is_some_and(|tool| tool.pointer("/inputSchema/properties/uri").is_some());
        if !takes_uri || tool("get_app_state").is_none() || tool("read_skill").is_none() {
            return Err("This Pen version has a different MCP interface. Use a .pen file".into());
        }
        let schema = self.call("read_skill", json!({ "path": "pen-schema.md" }), QUICK)?;
        if !schema.contains(&format!("version: \"{}\"", crate::BRIDGE_SCHEMA)) {
            return Err(format!(
                "This Pen version does not use schema {}",
                crate::BRIDGE_SCHEMA
            ));
        }
        Ok(())
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.input, "{message}")
            .and_then(|()| self.input.flush())
            .map_err(|error| format!("Pen's MCP server stopped: {error}"))
    }

    fn request(&mut self, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let deadline = Instant::now() + limit;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .output
                .recv_timeout(left)
                .map_err(|_| "Pen did not answer. Check that Pen is running".to_owned())?;
            let Ok(mut reply) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if reply.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error");
                return Err(format!("Pen refused the request: {}", brief(message)));
            }
            return Ok(reply.get_mut("result").map(Value::take).unwrap_or_default());
        }
    }

    fn call(&mut self, tool: &str, arguments: Value, limit: Duration) -> Result<String, String> {
        let result = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
            limit,
        )?;
        let text: Vec<&str> = result
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect();
        let text = text.join("\n");
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(format!("Pen reported an error: {}", brief(&text)));
        }
        Ok(text)
    }

    /// Runs a snippet and returns the payload it printed after `token`.
    fn execute(
        &mut self,
        uri: &str,
        title: &str,
        code: &str,
        token: &str,
    ) -> Result<String, String> {
        let arguments = json!({ "uri": uri, "description": title, "input": code });
        let text = self.call("execute", arguments, SLOW)?;
        text.lines()
            .find_map(|line| line.trim().strip_prefix(token))
            .map(|payload| payload.trim().to_owned())
            .ok_or_else(|| format!("Pen did not finish the transfer: {}", brief(&text)))
    }

    /// The documents Pen has open, as `get_app_state` lists them.
    pub fn open(&mut self) -> Result<Vec<Open>, String> {
        let state = self.call("get_app_state", json!({}), QUICK)?;
        let mut lines = state
            .lines()
            .skip_while(|line| *line != "## Open Documents");
        if lines.next().is_none() {
            return Err("This Pen version lists its documents in a way Ink does not know".into());
        }
        let mut open = Vec::new();
        for line in lines.take_while(|line| !line.starts_with("## ")) {
            let Some((uri, name)) = line
                .strip_prefix("- `")
                .and_then(|entry| entry.split_once("`: "))
            else {
                continue;
            };
            let unfocused = name.strip_suffix(" (most recently focused)");
            open.push(Open {
                uri: uri.to_owned(),
                name: unfocused.unwrap_or(name).to_owned(),
                focused: unfocused.is_some(),
            });
        }
        Ok(open)
    }

    /// The document the user worked in last.
    pub fn active(&mut self) -> Result<Open, String> {
        let focused = self.open()?.into_iter().find(|document| document.focused);
        focused.ok_or_else(|| "Pen has no focused document. Click into one and try again".into())
    }

    /// Reads the focused document without changing it. `expected` is the URI the user confirmed.
    pub fn import_active(&mut self, expected: &str) -> Result<(Document, Vec<String>), String> {
        let before = self.active()?;
        if before.uri != expected {
            return Err("Another document is focused in Pen now. Confirm it and try again".into());
        }
        let token = format!("ink-{}:", Uuid::new_v4().simple());
        let code = format!(
            "const pages=Pages().map(p=>({{type:'page',id:p.id,name:p.name,\
             children:Get(p.id,(n,c)=>{{if(c.depth===1){{c.skipChildren();return n.id}}}})\
             .map(id=>Get(id,{{includePathGeometry:true}}))}}));\
             const all=GetVariables();\
             Print({}+JSON.stringify({{count:pages.reduce((sum,p)=>sum+p.children.length,0),\
             themes:all.themes||{{}},variables:all.variables||{{}},children:pages}}))",
            json!(token)
        );
        let payload = self.execute(expected, "Read document for Ink", &code, &token)?;
        if self.active()? != before {
            return Err("The focused document changed while Ink was reading it. Try again".into());
        }
        let mut value: Value = serde_json::from_str(&payload)
            .map_err(|_| "Pen returned an incomplete document".to_owned())?;
        let pages = value
            .get("children")
            .and_then(Value::as_array)
            .filter(|pages| !pages.is_empty())
            .ok_or("Pen returned no pages")?;
        let layers = |page: &Value| page.get("children").and_then(Value::as_array).map(Vec::len);
        let found: Option<usize> = pages.iter().map(layers).sum();
        let complete =
            found.map(|found| found as u64) == value.get("count").and_then(Value::as_u64);
        if !complete || pages.iter().any(|page| has_elided(&page["children"])) {
            return Err("Pen returned an incomplete document".into());
        }
        if let Some(object) = value.as_object_mut() {
            object.remove("count");
            object.insert("version".into(), crate::BRIDGE_SCHEMA.into());
        }
        let path = file_path(expected);
        let name = path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|stem| stem.to_string_lossy());
        import::document(
            value,
            name.as_deref().unwrap_or("Pen document"),
            path.as_deref().and_then(Path::parent),
            false,
        )
    }

    /// Pen's own address for a `.pen` file it has open. Ink never asks Pen for a file that is
    /// closed, because Pen would open it, or use another document when that fails. It looks at
    /// the file's location only, never its content.
    fn uri_of(&mut self, path: &Path) -> Result<String, String> {
        let wanted = path.canonicalize().ok().filter(|path| path.is_file());
        let wanted = wanted.ok_or_else(|| format!("{} is not an existing file", path.display()))?;
        let same = |document: &Open| {
            let path = file_path(&document.uri).and_then(|path| path.canonicalize().ok());
            path.is_some_and(|path| path == wanted)
        };
        let open = self.open()?.into_iter().find(same);
        open.map(|document| document.uri)
            .ok_or_else(|| format!("Open {} in Pen first, then try again", path.display()))
    }

    /// Fills the empty destination the user prepared, replacing its marker layer.
    ///
    /// `destination` is a `.pen` file that is open in Pen, or `None` for the focused document.
    /// Either way only the marker decides whether anything is written. Pen gives every layer a
    /// new id. It applies the whole transfer or none of it.
    pub fn export_marked(
        &mut self,
        document: &Document,
        marker: &str,
        destination: Option<&Path>,
    ) -> Result<Vec<String>, String> {
        let nonce = marker
            .strip_prefix(MARKER)
            .and_then(|nonce| Uuid::parse_str(nonce).ok())
            .ok_or("Create the marker with Ink first")?;
        let folder = format!("ink-{}", nonce.simple());
        let output = export::document(document, export::Target::Bridge, |id, asset| {
            crate::files::asset_url(&folder, id, asset)
        })?;
        let (steps, order) = steps(&output.value)?;
        let uri = match destination {
            Some(path) => self.uri_of(path)?,
            None => self.active()?.uri,
        };
        let guard = guard(marker);

        let mut images = None;
        if !output.assets.is_empty() {
            // Images need a folder, so confirm the destination before creating anything beside it.
            let token = format!("ink-{}:", Uuid::new_v4().simple());
            let code = format!("{guard}Print({})", json!(token));
            self.execute(&uri, "Check the Ink destination", &code, &token)?;
            let path =
                file_path(&uri).ok_or("Save the new document in Pen first, then try again")?;
            images = Some(Images::write(
                &path.with_file_name(&folder),
                &output.assets,
            )?);
        }

        let token = format!("ink-{}:", Uuid::new_v4().simple());
        let code = format!(
            "{guard}const steps={};const order={};const ids={{}};\
             for(const s of steps){{const n={{...s.props}};\
             if(n.ref)n.ref=ids[n.ref];\
             if(n.descendants)n.descendants=Object.fromEntries(Object.entries(n.descendants)\
             .map(([k,v])=>[k.split('/').map(p=>ids[p]).join('/'),v]));\
             ids[s.id]=Insert(s.parent===null?page:ids[s.parent],n)}}\
             Delete(marker);\
             for(const o of order)o.children.forEach((c,i)=>\
             Move(ids[c],o.parent===null?page:ids[o.parent],i));\
             Print({}+steps.length)",
            Value::from(steps),
            Value::from(order),
            json!(token)
        );
        let result = self.execute(&uri, "Insert Ink document", &code, &token);
        let mut reports = output.reports;
        match result {
            Ok(_) => {
                if let Some(images) = images {
                    images.keep();
                }
                reports.push("Pen assigned new layer ids".into());
                Ok(reports)
            }
            Err(error) => {
                // A lost answer can follow a finished insert that needs its images.
                let left = if images.is_some() {
                    format!(" The images are in {folder}.")
                } else {
                    String::new()
                };
                if let Some(images) = images {
                    images.keep();
                }
                Err(format!(
                    "{error}. Check the destination in Pen before trying again.{left}"
                ))
            }
        }
    }
}

/// Stops the snippet unless the document has one page that holds the marker layer and nothing
/// else. It leaves `marker` and `page` for the transfer. A visit of the whole document starts at
/// the pages, also those of linked libraries, so a document with a library is refused too.
fn guard(marker: &str) -> String {
    format!(
        "const no=()=>{{throw new Error('This is not the Ink destination')}};\
         const all=Pages();if(all.length!==1)no();const page=all[0].id;let marker=null;\
         Get((n,c)=>{{if(c.depth===0){{if(n.id!==page)no();return}}\
         if(marker!==null||c.depth!==1||n.name!=={}||n.type!=='rectangle')no();marker=n.id}});\
         if(marker===null)no();",
        json!(marker)
    )
}

/// Pen shows "..." where it leaves something out.
fn has_elided(layers: &Value) -> bool {
    let Some(layers) = layers.as_array() else {
        return true;
    };
    layers.iter().any(|layer| {
        !layer.is_object()
            || layer.get("geometry") == Some(&json!("..."))
            || layer.get("children").is_some_and(has_elided)
    })
}

/// What went wrong, without the snippet that Pen quotes back in full.
fn brief(text: &str) -> String {
    let thrown = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Failed to execute: Error: "));
    let text = thrown.unwrap_or(text);
    text.chars().take(400).collect::<String>().trim().to_owned()
}

fn file_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file:///")?;
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, tail @ ..] = rest {
        let escaped = (*first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        bytes.push(escaped.unwrap_or(*first));
        rest = if escaped.is_some() { &tail[2..] } else { tail };
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    path.is_absolute().then_some(path)
}

/// Splits the document into inserts, with every component complete before its first instance,
/// and lists the final order of the children of each parent.
fn steps(document: &Value) -> Result<(Vec<Value>, Vec<Value>), String> {
    struct Layer<'a> {
        props: &'a Object,
        parent: Option<&'a str>,
        children: Vec<&'a str>,
    }
    fn collect<'a>(
        layers: &'a Value,
        parent: Option<&'a str>,
        all: &mut Vec<&'a str>,
        out: &mut HashMap<&'a str, Layer<'a>>,
    ) -> Vec<&'a str> {
        let mut ids = Vec::new();
        for props in layers
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
        {
            let id = props.get("id").and_then(Value::as_str).unwrap_or("");
            all.push(id);
            ids.push(id);
            let children = props
                .get("children")
                .map(|list| collect(list, Some(id), all, out))
                .unwrap_or_default();
            out.insert(
                id,
                Layer {
                    props,
                    parent,
                    children,
                },
            );
        }
        ids
    }
    fn target<'a>(layer: &Layer<'a>) -> Option<&'a str> {
        layer.props.get("ref").and_then(Value::as_str)
    }
    fn visit<'a>(
        id: &'a str,
        layers: &HashMap<&'a str, Layer<'a>>,
        state: &mut BTreeMap<&'a str, bool>,
        out: &mut Vec<&'a str>,
    ) -> Result<(), String> {
        match state.get(id) {
            Some(true) => return Ok(()),
            Some(false) => return Err(format!("Component {id} contains itself")),
            None => {}
        }
        let layer = layers
            .get(id)
            .ok_or_else(|| format!("Component {id} is missing"))?;
        state.insert(id, false);
        if let Some(component) = target(layer) {
            visit(component, layers, state, out)?;
        }
        for child in &layer.children {
            visit(child, layers, state, out)?;
        }
        if target(layer).is_some() {
            out.push(id);
        }
        state.insert(id, true);
        Ok(())
    }

    let mut all = Vec::new();
    let mut layers = HashMap::new();
    let roots = collect(&document["children"], None, &mut all, &mut layers);
    // Ordinary layers go first in document order, so each parent exists before its children.
    let mut sequence: Vec<&str> = all
        .iter()
        .copied()
        .filter(|id| target(&layers[id]).is_none())
        .collect();
    let mut state = BTreeMap::new();
    for id in &all {
        visit(id, &layers, &mut state, &mut sequence)?;
    }
    let steps = sequence
        .iter()
        .map(|id| {
            let layer = &layers[id];
            let mut props = layer.props.clone();
            props.remove("id");
            props.remove("children");
            json!({ "id": id, "parent": layer.parent, "props": props })
        })
        .collect();
    let has_instance = |children: &[&str]| children.iter().any(|id| target(&layers[id]).is_some());
    let mut order = Vec::new();
    if has_instance(&roots) {
        order.push(json!({ "parent": null, "children": roots }));
    }
    for id in &all {
        if has_instance(&layers[id].children) {
            order.push(json!({ "parent": id, "children": layers[id].children }));
        }
    }
    Ok((steps, order))
}
