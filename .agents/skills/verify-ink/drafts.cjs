// Act only through the disposable editor's own chat connection.
const { spawn } = require("node:child_process");
const { join, basename, dirname } = require("node:path");
const { createInterface } = require("node:readline");
const { command, args } = JSON.parse(process.argv[2]).mcpServers.ink;
const run = basename(dirname(__dirname));
if (command !== join(__dirname, "ink-mcp.exe") || !/^[a-f0-9]{32}$/.test(run)
    || !args.includes("--pipe") || args[args.indexOf("--pipe") + 1] !== run
    || !args.includes("--only-pipe") || !args.includes("--chat-grant")) {
    throw Error("Expected a private verify.ps1 chat");
}

const adapter = spawn(command, args, { windowsHide: true });
const lines = createInterface({ input: adapter.stdout })[Symbol.asyncIterator]();
let id = 0;
function send(message) {
    adapter.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
}
async function request(method, params) {
    send({ id: ++id, method, params });
    while (true) {
        const { value, done } = await lines.next();
        if (done) throw Error("Adapter closed");
        const response = JSON.parse(value);
        if (response.id !== id) continue;
        if (response.error || response.result.isError) throw Error(method);
        return response.result;
    }
}
async function call(name, args) {
    const result = await request("tools/call", { name, arguments: args });
    return result.structuredContent ?? JSON.parse(result.content[0].text);
}
async function preview() {
    await request("initialize", { protocolVersion: "2025-03-26", capabilities: {},
        clientInfo: { name: "Ink verification", version: "1" } });
    send({ method: "notifications/initialized" });
    const { documents } = await call("get_state", {});
    if (documents.length !== 1) throw Error("Expected one demo");
    const document_id = documents[0].document_id ?? documents[0].id;
    const state = await call("get_state", { document_id });
    if (state.name !== "Player") throw Error("Unexpected document");
    for (const [name, fill] of [["Day", "#FF562E"], ["Night", "#151413"]]) {
        const frame = { kind: "frame", name, x: 420, y: 0, width: 360, height: 624, fill,
            children: [{ kind: "ellipse", name: "Disc", x: 40, y: 60, width: 280, height: 280, fill: "#F9ECD8" }] };
        const proposal = await call("execute", { document_id, request_id: name, label: name,
            source: "Insert(ink.page, " + JSON.stringify(frame) + ");" });
        if (proposal.committed !== false || !proposal.proposal) throw Error("Expected a preview");
    }
    console.log(JSON.stringify({ type: "result", session_id: "10000000-0000-4000-8000-000000000001", subtype: "success", result: "Two drafts are ready." }));
}
setTimeout(() => process.exit(1), 10000).unref();
preview().finally(() => adapter.stdin.end());
