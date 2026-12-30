//! What a script can call, described for people and agents who write one.
//!
//! The functions themselves are in the worker's `prelude.js`. Keep both in step.

/// One function, as `search` in ink-mcp shows it.
#[derive(Clone, Copy, Debug)]
pub struct Function {
    pub name: &'static str,
    /// TypeScript, without `declare`.
    pub signature: &'static str,
    pub summary: &'static str,
    pub example: &'static str,
    /// Other words people search for.
    pub words: &'static str,
}

/// Types that the signatures use and that have no JSON schema of their own.
pub const TYPES: &str = "\
type Id = string;
/** Where a function takes a layer, the id or an object with an id works. */
type Ref = Id | { id: Id };
type Box = { x: number; y: number; width: number; height: number };
/** What reading returns: every Layer property, resolved, plus these. */
type Node = Layer & {
  id: Id; name: string; parent: Id | null; page_id: Id; children: Id[];
  readonly bounds: Box; // page coordinates, after layout
  readonly box: Box;    // the parent's coordinates, after layout
};
type Issue = {
  kind: \"hidden\" | \"clipped\" | \"overflow\" | \"text_overflow\";
  id: Id; name: string; by?: Id; visible_bounds?: Box;
  past?: [top: number, right: number, bottom: number, left: number];
};
declare const ink: {
  document: Id; page: Id; selection: Id[]; target: Id | null;
  input: Record<string, any>; width: number; height: number;
};";

macro_rules! api {
    ($($name:literal: $signature:literal, $summary:literal, $words:literal, $example:literal;)*) => {
        &[$(Function {
            name: $name,
            signature: $signature,
            summary: $summary,
            words: $words,
            example: $example,
        }),*]
    };
}

pub const FUNCTIONS: &[Function] = api! {
    "ShaderPresets": "function ShaderPresets(): {id: string; name: string; category: string}[];",
        "List the built-in shader fills and effects.", "gallery preset library style", "return ShaderPresets();";
    "ShaderPreset": "function ShaderPreset(id: string): {pen: {type: 'shader'; code: string; uniforms: Record<string, unknown>}} | null;",
        "Get an editable copy of a built-in shader by id, or null if unknown. Use ShaderPresets() to list ids.",
        "gallery shader effect fill style",
        "const shader = ShaderPreset('silk');\nshader.pen.uniforms.speed = 0.4;\nInsert(ink.page, {kind:'rectangle', width:320, height:180, appearance:{fills:[{source:{type:'shader',shader}}]}});";
    "Insert": "function Insert(parent: Ref | null, layer: Layer, index?: number): Id;\nfunction Insert(parent: Ref | null, layers: Layer[], index?: number): Id[];",
        "Create layers with their children. null or ink.page puts them directly on the page.",
        "create add new layer frame text rectangle draw children",
        "const card = Insert(ink.page, {\n  kind: \"frame\", name: \"Card\", x: 80, y: 80, width: 280, height_mode: \"fit\", fill: \"#FFFFFF\", radius: 12,\n  layout: { direction: \"column\", gap: 8, padding: [20, 20, 20, 20] },\n  children: [{ kind: \"text\", text: \"Morning ferry\", font_size: 18, width_mode: \"fill\", fill: \"#0F172A\" }],\n});";
    "Update": "function Update(target: Ref | Ref[], patch: Partial<Layer> | ((node: Node) => Partial<Layer> | null)): void;",
        "Change properties. Nested objects such as layout are replaced whole, except design, appearance, flow, shape and typography, where only the keys you give change.",
        "edit change set property style color fill bulk",
        "Update(Find({ kind: \"text\" }).filter(n => n.font_size < 12), { font_size: 12 });\nUpdate(\"card\", n => ({ layout: { ...n.layout, gap: 12 } }));";
    "Delete": "function Delete(target: Ref | Ref[]): void;",
        "Delete layers and everything inside them.", "remove erase", "Delete(Find({ name: \"Old\" }));";
    "Copy": "function Copy(target: Ref, offset?: { x?: number; y?: number }): Id;",
        "Duplicate a layer beside the original.", "duplicate clone", "const next = Copy(\"card\", { x: 320 });";
    "Move": "function Move(target: Ref, parent: Ref | null, index?: number): void;",
        "Put a layer in another parent on the same page.", "reparent nest group order", "Move(\"title\", \"header\", 0);";
    "Reorder": "function Reorder(target: Ref, index: number): void;",
        "Change a layer's place among its siblings. Later ones paint on top.", "z order front back stack", "Reorder(\"badge\", 0);";
    "Get": "function Get(target: Ref): Node | null;\nfunction Get(targets: Ref[]): (Node | null)[];",
        "Read a layer with the values in effect. Works for layers inside instances, such as \"button/label\".",
        "read inspect properties node", "const { name, bounds } = Get(\"card\");\nreturn { name, bounds };";
    "Children": "function Children(target?: Ref): Node[];",
        "Read the direct children of a layer, or the page's top-level layers.", "read list tree query roots",
        "return { children: Children().map(n => ({ id: n.id, name: n.name, kind: n.kind, bounds: n.bounds })) };";
    "Find": "function Find(match: Partial<Record<keyof Node, unknown | RegExp>> | ((node: Node) => boolean), root?: Ref): Node[];",
        "Search a whole tree, instances included. Return only the fields you need.",
        "query search filter select tree read name text",
        "return Find({ kind: \"text\", text: /price/i }).map(n => [n.id, n.text]);";
    "Visit": "type Visitor = (node: Node, at: { depth: number; parent: Node | null; ancestors: Node[]; stop(): void }) => false | void;\nfunction Visit(visitor: Visitor | Record<string, Visitor>): void;\nfunction Visit(root: Ref, visitor: Visitor | Record<string, Visitor>): void;",
        "Walk a tree in paint order. Name functions after layer kinds, or enter and leave. Return false to skip what is inside.",
        "walk traverse tree query depth", "Visit(\"screen\", { text(n) { if (!n.text.trim()) Delete(n); } });";
    "Bounds": "function Bounds(target: Ref): Box | null;",
        "A layer's box in page coordinates, after layout and after the edits so far.", "measure size position layout box", "const b = Bounds(\"card\");\nInsert(ink.page, { kind: \"rectangle\", x: b.x + b.width + 40, y: b.y, width: 80, height: 80, fill: \"#E2E8F0\" });";
    "Pages": "function Pages(): { id: Id; name: string }[];", "List the document's pages.", "page list", "return Pages();";
    "AddPage": "function AddPage(name: string): Id;", "Add a page. Insert can draw on it right away.", "page create new", "const page = AddPage(\"Checkout\");\nInsert(page, { kind: \"frame\", name: \"Cart\", width: 390, height: 844, fill: \"#FFFFFF\" });";
    "Check": "function Check(root?: Ref): Issue[];",
        "Find layout problems on the page or in a layer, after the edits so far: hidden and clipped layers, layers that stick out of their frame, and text too large for its box. It compares boxes, so shadows and rounded corners do not count.",
        "validate validation layout clipping clipped overflow overlap lint verify",
        "const issues = Check(\"screen\");\nif (issues.length) throw new Error(JSON.stringify(issues));";
    "Play": "type PlayStep = { click: Ref } | { click_at: [x: number, y: number] } | { move_to: [x: number, y: number] } | { hover: Ref } | { press: Ref } | \"release\" | { drag: { layer: Ref; by: [x: number, y: number] } } | \"leave\" | \"outside\" | { key: string } | { fill: { layer: Ref; text: string } } | { wait: number } | { scroll: Ref } | { scroll_by: { layer: Ref; by: [x: number, y: number] } } | { resize: [width: number, height: number] } | \"back\";\ntype PlayProblem = { kind: \"elsewhere\" | \"hidden\" | \"out_of_view\" | \"covered\" | \"no_interaction\" | \"nothing_before\" | \"missing_screen\" | \"hidden_screen\" | \"no_variant\" | \"needs_scroll\" | \"nothing_to_scroll\" | \"nothing_open\" | \"already_shown\" | \"no_value\" | \"no_input\" | \"restless\" | \"cannot_show\" | \"newer_ink\"; by?: Id; name?: string; to?: Id; frame?: Id; value?: string; reason?: string };\nfunction Play(start: Ref, steps?: PlayStep[]): { screen: Id; back: Id[]; variants?: Record<Id, Id>; open?: Id[]; values?: Record<Id, Record<string, string | number | boolean>>; done: boolean; trace: { step: number; layer?: Id; screen: Id; address?: string; changed?: { instance: Id; component: Id }[]; problem?: PlayProblem }[] };",
        "Use the prototype from a frame on, after the edits so far, and see where it leads. A click goes through the same hit testing as the player, so a covered or hidden layer fails with the reason. The pointer stays where a step put it, so a clicked button is still hovered until \"leave\" or another screen. press holds a layer until \"release\", which clicks it. drag moves a layer that has design.prototype.drag by a distance and lets go, so it stops at the nearest of its stops. Springs arrive at once. fill types into a layer with an input in place of what it holds. wait is the only time that passes. scroll brings a layer into view, which needs_scroll asks for. variants says which component each changed instance shows at the end, open which frames are on top, and values what every value is. It stops at the first step that fails. Throw then, and nothing is committed. Links are design.interactions.",
        "prototype play click hover press drag gesture key type fill form wait scroll state test flow link interaction navigate screen simulate",
        "Update(\"pay\", { design: { interactions: { click: { actions: [{ type: \"go\", to: \"receipt\", transition: { kind: \"push\" } }] } } } });\nconst run = Play(\"cart\", [{ click: \"pay\" }, \"back\"]);\nif (!run.done || run.screen !== \"cart\") throw new Error(JSON.stringify(run.trace));";
    "Replay": "/** PlayProblem is in Play. */\nfunction Replay(start?: Ref): { start: Id; name: string; passed: boolean; step?: number; problem?: PlayProblem; miss?: { kind: \"screen\"; wanted: Id; got: Id } | { kind: \"value\"; value: string; wanted: string | number | boolean; got: string | number | boolean | null } }[];",
        "Run the recorded tests of a frame, or of the whole document, after the edits so far. They are design.prototype.tests on the frame they start from. problem says why a step failed, and miss what was different after the last one. A test that passed before an edit and fails after it is in tests_failed of the result, without calling this.",
        "prototype test tests recorded recording regression verify flow check play",
        "Update(\"cart\", { design: { prototype: { tests: { \"Pays\": { steps: [{ do: \"click\", to: \"pay\" }], ends: { to: \"receipt\" } } } } } });\nconst broken = Replay(\"cart\").filter(test => !test.passed);\nif (broken.length) throw new Error(JSON.stringify(broken));";
    "MakeComponent": "function MakeComponent(target: Ref): void;", "Turn a layer into a reusable component.", "component master symbol", "MakeComponent(\"button\");";
    "Instantiate": "function Instantiate(component: Ref, parent: Ref | null, properties?: Partial<Layer>): Id;",
        "Place an instance of a component. Find components with Call(\"find_components\", { query }).", "component instance place use symbol",
        "const ok = Instantiate(\"button\", \"footer\", { x: 24, y: 16 });\nOverride(ok, \"label\", { text: \"Pay now\" });";
    "Override": "function Override(instance: Ref, target: Id, patch: Partial<Layer>): void;",
        "Change one layer in one instance. Use the layer path inside the component (such as group/label), or the component's own id for its root.", "component instance customize variant",
        "Override(\"button-2\", \"label\", { text: \"Cancel\" });";
    "Reset": "function Reset(instance: Ref, target?: Id): void;", "Remove an instance's overrides, all of them or one layer's.", "component instance override restore", "Reset(\"button-2\", \"label\");";
    "Detach": "function Detach(instance: Ref): void;", "Turn an instance into ordinary layers.", "component instance unlink", "Detach(\"button-2\");";
    "Design": "function Design(operation: DesignOperation): Record<string, unknown>;",
        "Do one design system operation as part of this edit: bind variables, choose themes, make variants, swap components, fill slots, scale, import CSS or design tokens, or add a starter library. To link or refresh a library file, use Call(\"list_libraries\"), Call(\"review_library\", …) and After(\"update_library\", …). Returns a report, such as overrides_lost_on after a swap. Operations on variables, axes, families and libraries need scope \"document\".",
        "variable token theme variant slot swap scale css library bind design system",
        "Design({ action: \"bind\", id: \"card\", property: \"fill\", variable: \"surface\" });";
    "Command": "function Command(command: Command): void;",
        "Send any apply command as it is. set_document, delete_page and reorder_page need scope \"document\".",
        "apply raw set_document variables slides fonts settings page",
        "Command({ op: \"set_document\", patch: { design: { variables: { accent: { kind: \"color\", values: [{ value: \"#0EA5E9\" }] } } } } });";
    "Path": "function Path(svg: string): PathData;", "Turn SVG path data into anchors. The path property also takes the string itself.", "vector svg curve shape draw", "Insert(ink.page, { kind: \"path\", name: \"Tick\", path: \"M0 6L5 11L14 0\", stroke: \"#16A34A\" });";
    "EditPoints": "function EditPoints(target: Ref, operations: PathOperation[]): void;",
        "Move, cut, slice, join, bend, straighten or delete anchors and segments. Coordinates are the path's own, as Get shows them.",
        "path vector anchor segment bezier curve", "EditPoints(\"wave\", [{ action: \"move\", points: [{ contour: 0, index: 1 }], by: { x: 0, y: -12 } }]);";
    "EditPath": "function EditPath(target: Ref, edit: PathEdit): void;", "Change one anchor, handle or contour.", "path vector anchor handle smooth close contour", "EditPath(\"wave\", { action: \"close\", contour: 0, closed: true });";
    "Combine": "function Combine(operation: \"union\" | \"subtract\" | \"intersect\" | \"xor\", targets: Ref[], options?: { live?: boolean }): Id;",
        "Combine shapes. With live, they stay editable inside a group that draws their combined outline; change its operation with Update(id, { shape: { boolean: \"union\" } }). Otherwise one path replaces them. subtract removes the later ones from the first.",
        "boolean path shape merge vector exclude live editable group", "const ring = Combine(\"subtract\", [\"outer\", \"inner\"], { live: true });\nUpdate(\"inner\", { width: 40, height: 40 });";
    "Flatten": "function Flatten(target: Ref): Id;", "Turn a live boolean group into the path it draws. It keeps its id, and the shapes in it are gone.", "boolean path outline bake vector", "Flatten(\"ring\");";
    "Icons": "function Icons(query: string, options?: { library?: string; limit?: number }): { library: string; name: string; tags: string }[];",
        "Search bundled and imported icon sets.", "icon search glyph symbol lucide phosphor", "return Icons(\"arrow right\", { limit: 5 }).map(i => `${i.library}/${i.name}`);";
    "Icon": "function Icon(library: string, name: string, options?: { size?: number; color?: string } & Partial<Layer>): Layer;",
        "An icon as a layer to insert. It stays an editable path.", "icon insert glyph symbol", "Insert(\"toolbar\", Icon(\"lucide\", \"search\", { size: 20, color: \"#334155\" }));";
    "AddImage": "function AddImage(mime: \"image/png\" | \"image/jpeg\" | \"image/webp\" | \"video/mp4\" | \"video/quicktime\" | \"video/webm\" | \"model/gltf-binary\", base64: string): Id;", "Add an image, video or GLB model for a fill. For video, set poster to a still image asset. Put a model in appearance.fills as { source: { type: \"model\", model: { asset } } }.", "picture photo asset bitmap video 3d model glb", "const photo = AddImage(\"image/png\", data);\nUpdate(\"cover\", { fill: { type: \"image\", asset: photo, fit: \"cover\" } });";
    "Materials": "function Materials(asset: Id): { material: string; name: string; mapped: boolean }[];",
        "The materials that show on a 3D model. To put a layer on one that is mapped, add { material, layer } to artwork in the model of its paint.", "3d model glb material artwork texture screen label blender uv", "return Materials(Get(\"phone\").appearance.fills[0].source.model.asset);";
    "Clips": "function Clips(asset: Id): { clip: string; ms: number }[];",
        "The movements in a 3D model, such as a lid that opens. Hold one with { clip, at } in poses of the model, and animate appearance.fills.0.source.model.poses.<clip>.at from 0 to 1 to play it.", "3d model glb animation clip pose motion play blender explode", "return Clips(Get(\"phone\").appearance.fills[0].source.model.asset);";
    "Select": "function Select(targets: Ref | Ref[]): void;", "Show the user these layers as your selection after the edit.", "highlight presence", "Select(card);";
    "Print": "function Print(...values: unknown[]): void;", "Add a line to logs, also when the program fails later.", "log console debug", "Print(\"cards\", cards.length);";
    "Random": "function Random(seed: number): () => number;", "A repeatable random sequence. Math.random() repeats too.", "seed noise pattern", "const next = Random(7);";
    "Call": "function Call(tool: string, args?: object): any;",
        "Use a tool that only reads and get its result. Also web_open, web_act and web_close, and reserve_frame, renew_reservation and release_reservation, which act at once. document_id defaults to this document. It sees the committed document, without this program's edits. Failures throw an Error with a code. At most 24 calls, and Ink runs the program again from the top after each one, so do not make a call depend on the time.",
        "tool adapter comments notes css changes web branches references skills compose reserve reservation",
        "const open = Call(\"list_comments\", { resolved: false }).comments;\nreturn open.map(c => [c.id, c.text]);";
    "After": "function After(tool: string, args?: object): void;",
        "Line up any tool to run once this program's edits are committed, in order: capture, export, comment, save_document, undo, branches. document_id, request_id and base_revision are filled in. Not part of the undo step, and skipped by dry_run.",
        "tool adapter capture export comment save undo redo branch presence later",
        "const card = Insert(ink.page, layer);\nAfter(\"capture\", { node_id: card, scale: 2 });";
};
