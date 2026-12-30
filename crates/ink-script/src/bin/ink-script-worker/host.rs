//! What a script can ask Ink. Edits queue up, and a read applies them to a private copy first.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasher, Hash, Hasher, RandomState};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ink_engine::Engine;
use ink_model::{Batch, Command, Document, Kind, Node, Patch};
use ink_paths::{Operation as PathOperation, icons, operate};
use ink_review::layout::{self, Issue};
use ink_scene::Scene;
use ink_script::design::{Operation, Plan};
use ink_script::replay::{self, FailedTest};
use ink_script::{
    Call, Header, MAX_AFTER, MAX_COMMANDS, MAX_GENERATED, MAX_READ, Reply, Request, ScriptError,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const MAX_LOGS: usize = 1_000;
const MAX_LOG_BYTES: usize = 256 * 1024;
const MAX_BYTES: usize = 32 * 1024 * 1024;
/// Layers the script would have to look through one by one otherwise.
const MAX_ISSUES: usize = 500;
/// Time for the recorded tests after the edits, and again for those before. Ink ends a worker that
/// takes much longer, and then the edits are lost.
const TESTING: Duration = Duration::from_secs(3);
/// Reads that resolve only the layers they return. After these, expanding everything pays off.
const LOOKUPS: usize = 64;
/// Space between a page's content and a new frame beside it.
const GAP: f32 = 80.;

const WHOLE: &str =
    "This changes pages or document settings. That needs execute with scope \"document\"";

type Outcome<T> = Result<T, ScriptError>;

#[derive(Deserialize)]
struct Edit {
    command: Value,
    line: Option<u32>,
}

#[derive(Deserialize)]
struct Step<T> {
    #[serde(flatten)]
    what: T,
    line: Option<u32>,
}

#[derive(Deserialize)]
struct Icons {
    #[serde(default)]
    query: String,
    library: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Icon {
    library: String,
    name: String,
    size: f32,
    color: String,
}

#[derive(Deserialize)]
struct Points {
    id: String,
    operations: Vec<PathOperation>,
}

#[derive(Deserialize)]
struct Play {
    start: String,
    steps: Vec<ink_scene::play::Input>,
}

#[derive(Deserialize)]
struct Design {
    operation: Operation,
}

pub struct Host {
    original: Arc<Document>,
    page: String,
    /// Layers outside the script's page when it started.
    other_pages: HashSet<String>,
    /// Other pages and the document's settings can change too.
    whole: bool,
    /// The script used that for a layer on another page.
    crossed: bool,
    seed: Option<String>,
    named: u64,
    replies: Option<Vec<Reply>>,
    answered: usize,
    /// The call that has no answer yet.
    pub pending: Option<Call>,
    pub after: Vec<Call>,
    /// Layers the script looked at.
    pub read: Vec<String>,
    /// Pages the script added, which it may also draw on.
    made: BTreeSet<String>,
    engine: Engine,
    commands: Vec<Command>,
    lines: Vec<Option<u32>>,
    applied: usize,
    /// A read of the only pending edit, before the document needs to be copied.
    read_back: Option<Value>,
    batches: usize,
    /// Paths drawn or edited since the last read. See `flush`.
    drawn: BTreeSet<String>,
    expanded: Option<Arc<Document>>,
    parents: HashMap<String, String>,
    /// Reads of this revision so far that did without `expanded`.
    lookups: usize,
    scene: Option<Arc<Scene>>,
    /// The original laid out, once something is compared with it.
    before: Option<Arc<Scene>>,
    bytes: usize,
    logs: Vec<String>,
    log_bytes: usize,
    /// The last request that failed, with the line of the edit behind it.
    pub refused: Option<ScriptError>,
}

impl Host {
    pub fn new(request: &mut Request) -> Outcome<Self> {
        let document = std::mem::take(&mut request.document);
        if !document.has_page(&request.page_id) {
            return Err(ScriptError::new(format!(
                "There is no page {}",
                request.page_id
            )));
        }
        let engine = Engine::resume(document);
        Ok(Self {
            page: request.page_id.clone(),
            other_pages: other_pages(engine.document(), &request.page_id),
            whole: request.whole_document,
            crossed: false,
            seed: request.seed.clone(),
            named: 0,
            replies: request.replies.take(),
            answered: 0,
            pending: None,
            after: vec![],
            read: vec![],
            made: BTreeSet::new(),
            original: engine.shared_document(),
            engine,
            commands: vec![],
            lines: vec![],
            applied: 0,
            read_back: None,
            batches: 0,
            drawn: BTreeSet::new(),
            expanded: None,
            parents: HashMap::new(),
            lookups: 0,
            scene: None,
            before: None,
            bytes: 0,
            logs: vec![],
            log_bytes: 0,
            refused: None,
        })
    }

    /// Everything the prelude needs before the script starts.
    pub fn settings(&mut self, request: &Request) -> Value {
        let header = Header::parse(&request.source).ok();
        let size = header
            .as_ref()
            .map_or(Header::default().size, |header| header.size);
        let name = header
            .and_then(|header| header.name)
            .or_else(|| (!request.name.is_empty()).then(|| request.name.clone()))
            .unwrap_or_else(|| "Script".into());
        let [width, height] = request
            .target
            .as_ref()
            .and_then(|id| self.scene().get(id).map(|item| item.local))
            .map_or(size, |area| [area.width, area.height]);
        json!({
            "document": self.original.id,
            "page": request.page_id,
            "pages": self.original.pages.iter().map(|page| &page.id).collect::<Vec<_>>(),
            "selection": request.selection,
            "input": request.inputs,
            "target": request.target,
            "width": width,
            "height": height,
            "at": request.at,
            "globals": request.globals,
            "maxGenerated": MAX_GENERATED,
            "script": { "name": name, "source": request.source, "inputs": request.inputs },
        })
    }

    /// Generators use the page as it was before any edits in the script.
    fn beside(&mut self) -> ink_model::Point {
        self.before()
            .items
            .iter()
            .filter(|item| item.parent.is_none() && item.visible && item.node.page_id == self.page)
            .map(|item| ink_model::Point {
                x: item.bounds.x + item.bounds.width + GAP,
                y: item.bounds.y,
            })
            .reduce(|a, b| ink_model::Point {
                x: a.x.max(b.x),
                y: a.y.min(b.y),
            })
            .unwrap_or_default()
    }

    pub fn call(&mut self, op: &str, argument: &str) -> Outcome<String> {
        let value = match op {
            "shader_presets" => Value::Array(ink_model::SHADER_PRESETS.iter().map(|p| {
                json!({"id": p.id, "name": p.name, "category": p.category})
            }).collect()),
            "shader_preset" => ink_model::SHADER_PRESETS.iter()
                .find(|p| p.id == argument)
                .map(|p| json!(p.shader()))
                .unwrap_or(Value::Null),
            "edit" => {
                self.edit(argument)?;
                Value::Null
            }
            "log" => {
                self.log(argument);
                Value::Null
            }
            "id" => json!(self.fresh(argument)),
            "beside" => json!(self.beside()),
            "path" => {
                let path = ink_paths::parse(argument).map_err(ScriptError::new)?;
                json!(path)
            }
            "pages" => {
                self.flush()?;
                json!(self.engine.document().pages)
            }
            "node" => {
                if let Some(value) = self.read_back(argument) {
                    value
                } else {
                    self.flush()?;
                    match self.lookup(&[argument.to_owned()])? {
                        Some(mut found) => found.pop().unwrap_or(Value::Null),
                        None => {
                            self.read()?;
                            self.node(argument).unwrap_or(Value::Null)
                        }
                    }
                }
            }
            "children" => {
                self.flush()?;
                self.children(argument)?
            }
            "tree" => {
                self.read()?;
                self.tree(argument)?
            }
            "bounds" => {
                self.flush()?;
                json!(self.scene().get(argument).map(|item| item.bounds))
            }
            "local" => {
                self.flush()?;
                json!(self.scene().get(argument).map(|item| item.local))
            }
            "check" => {
                self.flush()?;
                let page = self.engine.document().has_page(argument);
                let scene = self.scene();
                let wanted = |item: &ink_scene::Item| {
                    if page {
                        item.parent.is_none() && item.node.page_id == argument
                    } else {
                        item.node.id == argument
                    }
                };
                let checked = scene.items.iter().filter(|item| wanted(item));
                self.saw(checked.map(|item| item.node.id.clone()));
                let mut issues = layout::check(&scene, wanted);
                issues.truncate(MAX_ISSUES);
                json!(issues)
            }
            "play" => self.play(&parse(argument)?)?,
            "replay" => self.replay(argument)?,
            "saw" => {
                self.saw(parse::<Vec<String>>(argument)?);
                Value::Null
            }
            "icons" => find_icons(&parse(argument)?)?,
            "icon" => icon(&parse(argument)?)?,
            "materials" => self.materials(argument)?,
            "clips" => self.clips(argument)?,
            "points" => {
                self.points(argument)?;
                Value::Null
            }
            "design" => self.design(argument)?,
            "call" => self.answer(parse(argument)?)?,
            "after" => {
                self.follow_up(parse(argument)?)?;
                Value::Null
            }
            _ => return Err(ScriptError::new(format!("unknown operation {op}"))),
        };
        Ok(value.to_string())
    }

    /// What the materials of a 3D model are called, for putting layers on them.
    fn materials(&mut self, id: &str) -> Outcome<Value> {
        let slots = self.about_model(id, ink_scene::model_slots)?;
        let slots = slots.iter().map(|slot| {
            json!({ "material": slot.id, "name": slot.name, "mapped": slot.is_mapped })
        });
        Ok(slots.collect())
    }

    /// The movements a 3D model has.
    fn clips(&mut self, id: &str) -> Outcome<Value> {
        let clips = self.about_model(id, ink_scene::model_clips)?;
        let clips = clips.iter();
        Ok(clips.map(|clip| json!({ "clip": clip.name, "ms": clip.ms })).collect())
    }

    fn about_model<T>(&mut self, id: &str, read: fn(&[u8]) -> Result<T, String>) -> Outcome<T> {
        self.flush()?;
        let asset = self.engine.document().assets.get(id);
        let asset = asset.ok_or_else(|| ScriptError::new(format!("There is no asset {id}")))?;
        if asset.mime != ink_model::MODEL_MIME {
            return Err(ScriptError::new(format!("{id} is not a 3D model")));
        }
        // The worker only has the outline of a file, or its first bytes when that is long.
        read(&asset.data).map_err(|_| ScriptError::new(format!("Can’t read what is in {id}")))
    }

    fn saw(&mut self, ids: impl IntoIterator<Item = String>) {
        for id in ids {
            if self.read.len() == MAX_READ {
                return;
            }
            if !self.read.contains(&id) {
                self.read.push(id);
            }
        }
    }

    fn edit(&mut self, argument: &str) -> Outcome<()> {
        self.bytes += argument.len();
        if self.commands.len() >= MAX_COMMANDS || self.bytes > MAX_BYTES {
            return Err(ScriptError::new(format!(
                "One run is limited to {MAX_COMMANDS} edits and 32 MiB"
            )));
        }
        let Edit { command, line } = parse(argument)?;
        self.queue(parse_value(command)?, line)
    }

    fn queue(&mut self, command: Command, line: Option<u32>) -> Outcome<()> {
        if self.commands.len() >= MAX_COMMANDS {
            return Err(ScriptError::new(format!(
                "One run is limited to {MAX_COMMANDS} edits"
            )));
        }
        if self.read_back.is_some() {
            self.flush()?;
        }
        self.admit(&command)?;
        ink_model::check_command(self.engine.document(), &command).map_err(ScriptError::new)?;
        match &command {
            Command::Create { node, .. } if !node.path.contours.is_empty() => {
                self.drawn.insert(node.id.clone());
            }
            Command::EditPath { id, .. } => {
                self.drawn.insert(id.clone());
            }
            Command::Delete { id } => {
                self.drawn.remove(id);
            }
            _ => {}
        }
        self.commands.push(command);
        self.lines.push(line);
        Ok(())
    }

    /// Changes several anchors or whole segments of a path.
    fn points(&mut self, argument: &str) -> Outcome<()> {
        let Step {
            what: Points { id, operations },
            line,
        } = parse(argument)?;
        self.read()?;
        let (kind, path) = self
            .expanded
            .as_ref()
            .and_then(|document| document.nodes.get(&id))
            .map(|node| (node.kind, node.path.clone()))
            .filter(|(_, path)| !path.contours.is_empty())
            .ok_or_else(|| ScriptError::new(format!("{id} is not a path")))?;
        let path = operations
            .iter()
            .enumerate()
            .try_fold(path, |path, (index, operation)| {
                operate(&path, operation)
                    .map(|outcome| outcome.path)
                    .map_err(|e| ScriptError::new(format!("Operation {}: {e}", index + 1)))
            })?;
        // Text without a curve is still text.
        if path.contours.is_empty() && kind != Kind::Text {
            return self.queue(Command::Delete { id }, line);
        }
        self.drawn.insert(id.clone());
        let patch = Patch::from_iter([("path".to_owned(), json!(path))]);
        self.queue(Command::Update { id, patch }, line)
    }

    /// Uses the prototype on the private copy, as the player would.
    fn play(&mut self, Play { start, steps }: &Play) -> Outcome<Value> {
        self.saw([start.clone()]);
        let run = self.playable(|document, scene| {
            ink_scene::play::run(document, scene, start, steps).map_err(ScriptError::new)
        })??;
        Ok(json!(run))
    }

    /// Runs the recorded tests that start at a frame, or all of them for an empty id.
    fn replay(&mut self, start: &str) -> Outcome<Value> {
        let verdicts = self.playable(|document, scene| {
            if start.is_empty() {
                return Some(ink_scene::play::replay_all(document, scene));
            }
            let tests = document.nodes.get(start)?.own_recordings();
            let tests = tests.iter();
            let verdicts = tests
                .map(|(name, test)| ink_scene::play::replay(document, scene, start, name, test));
            Some(verdicts.collect())
        })?;
        let verdicts =
            verdicts.ok_or_else(|| ScriptError::new(format!("There is no frame {start}")))?;
        self.saw(verdicts.iter().map(|verdict| verdict.start.clone()));
        Ok(json!(verdicts))
    }

    /// Hands over the design as it will be once the edits so far are in.
    fn playable<T>(&mut self, work: impl FnOnce(&Document, &Scene) -> T) -> Outcome<T> {
        self.flush()?;
        // Links between copied screens join up at the end of a batch, and the edit is one batch.
        if self.batches > 1 {
            let whole = self.whole()?;
            let scene = ink_scene::resolve(whole.document());
            return Ok(work(whole.document(), &scene));
        }
        let scene = self.scene();
        Ok(work(self.engine.document(), &scene))
    }

    /// Runs one design system operation on the private copy and returns its report.
    fn design(&mut self, argument: &str) -> Outcome<Value> {
        let Step {
            what: Design { operation },
            line,
        } = parse(argument)?;
        self.flush()?;
        if operation.reaches_every_page() && !self.whole {
            return Err(ScriptError::new(WHOLE));
        }
        let every_page = operation.reaches_every_page();
        let scene = self.scene();
        let Plan {
            commands,
            page,
            report,
        } = operation
            .plan(self.engine.document(), &scene)
            .map_err(ScriptError::new)?;
        if let Some(page) = page
            && page != self.page
            && self.original.has_page(&page)
        {
            return Err(ScriptError::new(format!(
                "This library is already on page {page}. Refresh it with After(\"edit_design\", …)"
            )));
        }
        self.crossed |= every_page;
        for command in commands {
            self.queue(command, line)?;
        }
        Ok(Value::Object(report))
    }

    /// Returns the answer to a tool call, or stops the script until there is one.
    fn answer(&mut self, call: Call) -> Outcome<Value> {
        let Some(replies) = &self.replies else {
            return Err(ScriptError::new(
                "Call and After need the execute tool of ink-mcp",
            ));
        };
        if self.pending.is_some() {
            return Err(ScriptError::new("Waiting for an earlier call"));
        }
        let Some(reply) = replies.get(self.answered) else {
            self.pending = Some(call);
            return Err(ScriptError::new("Waiting for the answer to this call"));
        };
        if reply.call != call {
            return Err(ScriptError::new(format!(
                "Ink runs the program again after each Call, and this time it called {} differently. Either the document changed meanwhile, or the call depends on the time. Run it again",
                call.tool
            )));
        }
        self.answered += 1;
        Ok(match &reply.outcome {
            Ok(value) => json!({ "ok": value }),
            Err(refusal) => json!({ "error": refusal }),
        })
    }

    fn follow_up(&mut self, call: Call) -> Outcome<()> {
        if self.replies.is_none() {
            return Err(ScriptError::new(
                "Call and After need the execute tool of ink-mcp",
            ));
        }
        if self.after.len() == MAX_AFTER {
            return Err(ScriptError::new(format!(
                "A program can line up {MAX_AFTER} tools with After"
            )));
        }
        self.after.push(call);
        Ok(())
    }

    /// New layout problems, once every edit is applied.
    pub fn issues(&mut self, wanted: bool) -> Vec<Issue> {
        if !wanted || self.commands.is_empty() {
            return vec![];
        }
        let before = self.before();
        layout::added(&before, &self.scene())
    }

    /// Recorded tests that passed before the edits and fail now.
    pub fn tests_failed(&mut self, wanted: bool) -> Vec<FailedTest> {
        if !wanted
            || self.commands.is_empty()
            || !replay::has_tests(&self.original)
            || !replay::has_tests(self.engine.document())
        {
            return vec![];
        }
        let end = Instant::now() + TESTING;
        let failing = self.playable(|document, scene| replay::failing(document, scene, end));
        let (mut failed, mut all) = failing.unwrap_or((vec![], true));
        if !failed.is_empty() {
            let before = self.before();
            let end = Instant::now() + TESTING;
            failed.retain(|test| {
                let passes = test.passes(&self.original, &before, end);
                all &= passes.is_some();
                passes == Some(true)
            });
        }
        if !all {
            self.log(
                "There was no time to repeat every recorded test, so tests_failed can lack some",
            );
        }
        failed
    }

    fn before(&mut self) -> Arc<Scene> {
        let original = &self.original;
        let before = self
            .before
            .get_or_insert_with(|| ink_scene::resolve_for_editor(original).into());
        before.clone()
    }

    /// Keeps a script to the page it was run on and to pages it adds.
    fn admit(&mut self, command: &Command) -> Outcome<()> {
        let crossed = std::cell::Cell::new(self.crossed);
        let layer = |id: &str| {
            let root = id.split('/').next().unwrap_or(id);
            if self.other_pages.contains(root) {
                if !self.whole {
                    return Err(ScriptError::new(format!(
                        "{id} is on another page. A script can only change the page it runs on, unless execute has scope \"document\""
                    )));
                }
                crossed.set(true);
            }
            Ok(())
        };
        let page = |id: &str| {
            if id == self.page || self.made.contains(id) {
                Ok(())
            } else {
                Err(ScriptError::new(
                    "A script can only draw on the page it runs on and on pages it adds",
                ))
            }
        };
        let outcome = match command {
            Command::Create { node, parent, .. } => match parent {
                Some(parent) => layer(parent),
                None => page(&node.page_id),
            },
            Command::Update { id, .. }
            | Command::Reorder { id, .. }
            | Command::Delete { id }
            | Command::Duplicate { id, .. }
            | Command::EditPath { id, .. }
            | Command::Flatten { id }
            | Command::MakeComponent { id }
            | Command::UnmakeComponent { id }
            | Command::Override { id, .. }
            | Command::Reset { id, .. }
            | Command::Detach { id } => layer(id),
            Command::Reparent { id, parent, .. } => {
                layer(id)?;
                parent.as_deref().map_or(Ok(()), layer)
            }
            Command::Instantiate { parent, .. } => parent.as_deref().map_or(Ok(()), layer),
            Command::Boolean { ids, .. } | Command::BooleanGroup { ids, .. } => {
                ids.iter().try_for_each(|id| layer(id))
            }
            Command::PutAsset { id, .. } if self.original.assets.contains_key(id) => {
                Err(ScriptError::new(format!(
                    "The image {id} already exists. Add it with a new id"
                )))
            }
            Command::PutAsset { .. } => Ok(()),
            Command::SwapComponent { id, .. } => layer(id),
            Command::RenamePage { .. }
            | Command::ReorderPage { .. }
            | Command::DeletePage { .. }
            | Command::SetDocument { .. }
            | Command::DocumentScope
                if self.whole =>
            {
                crossed.set(crossed.get() || matches!(command, Command::DocumentScope));
                Ok(())
            }
            Command::RenamePage { id, .. } => page(id),
            Command::CreatePage { id, .. } => {
                self.made.insert(id.clone());
                Ok(())
            }
            Command::DuplicatePage { id, new_id, .. } => {
                page(id)?;
                self.made.insert(new_id.clone());
                Ok(())
            }
            _ => Err(ScriptError::new(WHOLE)),
        };
        self.crossed = crossed.get();
        outcome
    }

    fn log(&mut self, text: &str) {
        if self.logs.len() == MAX_LOGS || self.log_bytes > MAX_LOG_BYTES {
            return;
        }
        self.log_bytes += text.len();
        self.logs.push(text.into());
        if self.logs.len() == MAX_LOGS || self.log_bytes > MAX_LOG_BYTES {
            self.logs.push("Later output was left out".into());
        }
    }

    fn fresh(&mut self, kind: &str) -> String {
        let bits = match &self.seed {
            Some(seed) => {
                self.named += 1;
                let mut hasher = DefaultHasher::new();
                (seed, self.named).hash(&mut hasher);
                hasher.finish()
            }
            None => RandomState::new().build_hasher().finish(),
        };
        format!("{kind}-{bits:016x}")
    }

    /// A common last step is to read back the text style just set. Resolve the same single
    /// layer and inherited theme as lookup(). A second edit or a wider read still flushes.
    fn read_back(&mut self, wanted: &str) -> Option<Value> {
        let [Command::Update { id, patch }] = self.commands.as_slice() else {
            return None;
        };
        if self.applied != 0 || wanted != id.as_str() || self.original.nodes.len() < 512 {
            return None;
        }
        if let Some(value) = &self.read_back {
            return Some(value.clone());
        }
        let document = &self.original;
        let text = document.nodes.get(id)?;
        if text.kind != Kind::Text
            || !text.children.is_empty()
            || text.component
            || !patch.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "font_family" | "font_weight" | "font_size" | "opacity" | "visible"
                )
            })
        {
            return None;
        }
        if self.lookups == 0 || self.expanded.is_some() {
            self.parents = parents(document);
        }
        let parent = |id: &&str| self.parents.get(*id).map(String::as_str);
        let above: Vec<&str> = std::iter::successors(parent(&wanted), parent).collect();
        if above.iter().any(|id| document.nodes[*id].component)
            || document.nodes[above.last().copied().unwrap_or(wanted)].page_id != self.page
        {
            return None;
        }
        let alone = ink_engine::alone(document, std::slice::from_ref(id), &above)?;
        let mut engine = Engine::new(alone).ok()?;
        let edit = batch(&engine, self.commands.clone(), 1);
        engine.apply(edit).ok()?;
        let resolved = engine.document().expanded().ok()?;
        let value = self.describe(resolved.nodes.get(id)?);
        self.read_back = Some(value.clone());
        Some(value)
    }

    /// Applies queued edits to the private copy.
    pub fn flush(&mut self) -> Outcome<()> {
        if self.applied == self.commands.len() {
            return Ok(());
        }
        self.read_back = None;
        let start = self.applied;
        self.batches += 1;
        let batch = batch(
            &self.engine,
            self.scoped(self.commands[start..].to_vec()),
            self.batches,
        );
        self.expanded = None;
        self.lookups = 0;
        self.scene = None;
        self.engine
            .apply_on(&self.page, batch)
            .map_err(|failure| self.explain(&failure.message, start))?;
        self.settle_paths();
        self.applied = self.commands.len();
        Ok(())
    }

    /// Adds the commands that only applying the queued edits can tell.
    pub fn settle(&mut self) -> Outcome<()> {
        if self.drawn.is_empty() {
            return Ok(());
        }
        self.flush()
    }

    /// The engine fits a path's box when a batch ends, which moves the coordinates a script reads
    /// next. The real edit is a single batch, so setting a rotation to itself makes the engine fit
    /// the path at this same point there too.
    fn settle_paths(&mut self) {
        for id in std::mem::take(&mut self.drawn) {
            let root = id.split('/').next().unwrap_or(&id);
            let Some(node) = self.engine.document().nodes.get(root) else {
                continue;
            };
            self.commands.push(Command::Update {
                id: root.into(),
                patch: Patch::from_iter([("rotation".to_owned(), json!(node.rotation))]),
            });
            self.lines.push(None);
        }
    }

    /// Runs the whole result as the single batch it will be, when it was built in steps.
    pub fn verify(&mut self) -> Outcome<()> {
        if self.batches < 2 {
            return Ok(());
        }
        self.whole().map(|_| ())
    }

    /// The original with every edit so far in a single batch.
    fn whole(&self) -> Outcome<Engine> {
        let mut engine = Engine::resume(self.original.clone());
        let batch = batch(&engine, self.scoped(self.commands.clone()), 1);
        engine
            .apply_on(&self.page, batch)
            .map_err(|failure| self.explain(&failure.message, 0))?;
        Ok(engine)
    }

    /// Points an engine message such as “Command 3: …” at the line that made the edit.
    fn explain(&self, message: &str, start: usize) -> ScriptError {
        let numbered = message
            .strip_prefix("Command ")
            .and_then(|rest| rest.split_once(": "))
            .and_then(|(number, rest)| Some((number.parse::<usize>().ok()?.checked_sub(1)?, rest)));
        match numbered {
            Some((index, message)) => ScriptError {
                message: message.into(),
                line: self.lines.get(start + index).copied().flatten(),
                logs: vec![],
            },
            None => ScriptError::new(message),
        }
    }

    fn read(&mut self) -> Outcome<()> {
        self.flush()?;
        if self.expanded.is_none() {
            let expanded = match self.scene.as_ref().and_then(|scene| scene.expanded()) {
                Some(document) => document.clone(),
                None => Arc::new(
                    self.engine
                        .document()
                        .expanded()
                        .map_err(ScriptError::new)?,
                ),
            };
            self.parents = parents(&expanded);
            self.expanded = Some(expanded);
        }
        Ok(())
    }

    /// Layers with the same parent, resolved without the rest of the document. `None` when that
    /// takes the expanded document, such as for an instance.
    fn lookup(&mut self, ids: &[String]) -> Outcome<Option<Vec<Value>>> {
        let scene = self.scene.as_ref();
        if self.expanded.is_some()
            || self.lookups == LOOKUPS
            || scene.is_some_and(|scene| scene.expanded().is_some())
        {
            return Ok(None);
        }
        let document = self.engine.document();
        if self.lookups == 0 {
            self.parents = parents(document);
        }
        let parent = |id: &&str| self.parents.get(*id).map(String::as_str);
        let first = ids.first().map(String::as_str);
        let above: Vec<&str> =
            std::iter::successors(first.as_ref().and_then(parent), parent).collect();
        let Some(alone) = ink_engine::alone(document, ids, &above) else {
            return Ok(None);
        };
        self.lookups += 1;
        let mut nodes = alone.expanded().map_err(ScriptError::new)?.nodes;
        let found = ids.iter().filter_map(|id| {
            let mut node = nodes.remove(id)?;
            node.children.clone_from(&document.nodes[id].children);
            Some(self.describe(&node))
        });
        Ok(Some(found.collect()))
    }

    fn scene(&mut self) -> Arc<Scene> {
        if let Some(scene) = &self.scene {
            return scene.clone();
        }
        let document = self.engine.document();
        let updated = self
            .before
            .as_ref()
            .and_then(|before| before.updated(&self.original, document));
        let scene = Arc::new(match updated {
            Some(scene) => scene,
            None if self.expanded.is_some() => ink_scene::resolve(document),
            None => ink_scene::resolve_for_editor(document),
        });
        if self.applied == 0 {
            self.before = Some(scene.clone());
        }
        self.scene = Some(scene.clone());
        scene
    }

    fn describe(&self, node: &Node) -> Value {
        let mut value = json!(node);
        let parent = self.parents.get(&node.id);
        value["parent"] = json!(parent);
        // Only top-level layers store their page.
        let mut root = &node.id;
        while let Some(parent) = self.parents.get(root) {
            root = parent;
        }
        let root = self.engine.document().nodes.get(root);
        value["page_id"] = json!(root.map(|node| &node.page_id));
        // An instance is expanded into its component's kind, which would hide what it is.
        if let Some(stored) = self.engine.document().nodes.get(&node.id) {
            value["kind"] = json!(stored.kind);
            value["master"] = json!(stored.master);
            value["overrides"] = json!(stored.overrides);
        }
        value
    }

    fn node(&self, id: &str) -> Option<Value> {
        let node = self.expanded.as_ref()?.nodes.get(id)?;
        Some(self.describe(node))
    }

    fn page_roots<'a>(&'a self, page: &'a str) -> impl DoubleEndedIterator<Item = &'a String> {
        let document = self.engine.document();
        document
            .roots
            .iter()
            .filter(move |id| document.nodes[*id].page_id == page)
    }

    fn children(&mut self, root: &str) -> Outcome<Value> {
        let document = self.engine.document();
        let stored = if document.has_page(root) {
            Some(self.page_roots(root).cloned().collect())
        } else {
            let node = document.nodes.get(root);
            node.filter(|node| node.kind != Kind::Instance && node.design.replacements.is_empty())
                .map(|node| node.children.clone())
        };
        if let Some(ids) = stored
            && let Some(found) = self.lookup(&ids)?
        {
            return Ok(Value::Array(found));
        }
        self.read()?;
        let children = if self.engine.document().has_page(root) {
            self.page_roots(root)
                .filter_map(|id| self.node(id))
                .collect()
        } else {
            let parent = self
                .expanded
                .as_ref()
                .and_then(|document| document.nodes.get(root))
                .ok_or_else(|| ScriptError::new(format!("There is no layer or page {root}")))?;
            parent
                .children
                .iter()
                .filter_map(|id| self.node(id))
                .collect()
        };
        Ok(Value::Array(children))
    }

    /// A layer and everything inside it, or a page's layers, in paint order.
    fn tree(&self, root: &str) -> Outcome<Value> {
        let document = self.engine.document();
        let Some(expanded) = &self.expanded else {
            return Ok(json!([]));
        };
        let mut stack: Vec<(String, usize)> = if document.has_page(root) {
            self.page_roots(root)
                .rev()
                .map(|id| (id.clone(), 0))
                .collect()
        } else if expanded.nodes.contains_key(root) {
            vec![(root.into(), 0)]
        } else {
            return Err(ScriptError::new(format!(
                "There is no layer or page {root}"
            )));
        };
        let mut found = vec![];
        while let Some((id, depth)) = stack.pop() {
            let Some(node) = expanded.nodes.get(&id) else {
                continue;
            };
            stack.extend(
                node.children
                    .iter()
                    .rev()
                    .map(|child| (child.clone(), depth + 1)),
            );
            found.push(json!({ "depth": depth, "node": self.describe(node) }));
        }
        Ok(Value::Array(found))
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        let commands = std::mem::take(&mut self.commands);
        self.scoped(commands)
    }

    /// Goes last, so that numbers in messages still match the script's own commands.
    fn scoped(&self, mut commands: Vec<Command>) -> Vec<Command> {
        let scoped = |command: &Command| matches!(command, Command::DocumentScope);
        if self.crossed && !commands.is_empty() && !commands.iter().any(scoped) {
            commands.push(Command::DocumentScope);
        }
        commands
    }

    pub fn take_logs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }
}

fn other_pages(document: &Document, current: &str) -> HashSet<String> {
    let mut layers = HashSet::new();
    let mut stack: Vec<_> = document
        .roots
        .iter()
        .filter(|id| document.nodes[*id].page_id != current)
        .collect();
    while let Some(id) = stack.pop() {
        layers.insert(id.clone());
        stack.extend(&document.nodes[id].children);
    }
    layers
}

fn parents(document: &Document) -> HashMap<String, String> {
    let nodes = document.nodes.values();
    nodes
        .flat_map(|node| {
            let children = node.children.iter();
            children.map(|child| (child.clone(), node.id.clone()))
        })
        .collect()
}

fn batch(engine: &Engine, commands: Vec<Command>, number: usize) -> Batch {
    Batch {
        author: "script".into(),
        request_id: number.to_string(),
        base_revision: engine.document().revision,
        label: String::new(),
        commands,
    }
}

fn parse<T: DeserializeOwned>(text: &str) -> Outcome<T> {
    serde_json::from_str(text).map_err(|e| ScriptError::new(e.to_string()))
}

fn parse_value<T: DeserializeOwned>(value: Value) -> Outcome<T> {
    serde_json::from_value(value).map_err(|e| ScriptError::new(e.to_string()))
}

// Each worker handles one script, so its icon collection stays stable for the whole run.
static ICONS: std::sync::LazyLock<icons::Catalog> =
    std::sync::LazyLock::new(ink_owner::icons::catalog);

fn find_icons(params: &Icons) -> Outcome<Value> {
    let library = params.library.as_deref();
    if let Some(id) = library
        && ICONS.libraries().all(|library| library.id != id)
    {
        let known = ICONS
            .libraries()
            .map(|library| library.id.as_str())
            .collect::<Vec<_>>();
        return Err(ScriptError::new(format!(
            "There is no icon set {id}. Ink has {}",
            known.join(" and ")
        )));
    }
    let limit = params.limit.unwrap_or(20).clamp(1, 200);
    let found = ICONS.search(&params.query, library, limit);
    Ok(json!(
        found
            .iter()
            .map(|icon| json!({ "library": icon.library.id, "name": icon.name, "tags": icon.tags }))
            .collect::<Vec<_>>()
    ))
}

/// An icon as the properties of a new layer.
fn icon(params: &Icon) -> Outcome<Value> {
    let Icon {
        library,
        name,
        size,
        color,
    } = params;
    let icon = ICONS.find(library, name).ok_or_else(|| {
        ScriptError::new(format!(
            "There is no icon {name} in {library}. Search with Icons"
        ))
    })?;
    if !(1.0..=4096.).contains(size) {
        return Err(ScriptError::new("An icon's size is between 1 and 4096"));
    }
    let color = ink_model::parse_color(color)
        .ok_or_else(|| ScriptError::new(format!("“{color}” is not a color")))?;
    let node = icon
        .node(String::new(), *size, &color)
        .map_err(ScriptError::new)?;
    let (mut layer, plain) = (json!(node), json!(Node::default()));
    if let Some(fields) = layer.as_object_mut() {
        fields.retain(|key, value| key == "kind" || plain.get(key) != Some(value));
        fields.remove("id");
        fields.remove("page_id");
    }
    Ok(layer)
}
