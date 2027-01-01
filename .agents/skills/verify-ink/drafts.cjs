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
async function request(method, params, refusable) {
    send({ id: ++id, method, params });
    while (true) {
        const { value, done } = await lines.next();
        if (done) throw Error("Adapter closed");
        const response = JSON.parse(value);
        if (response.id !== id) continue;
        if (response.error || (response.result.isError && !refusable)) throw Error(method);
        return response.result;
    }
}
async function call(name, args) {
    const result = await request("tools/call", { name, arguments: args });
    return result.structuredContent ?? JSON.parse(result.content[0].text);
}
// Ink refuses a new top-level frame that states no direction.
const direction = idea => ({ audience: "Someone choosing a record for the evening", idea, outline: ["A cover that fills the screen"] });
async function direct(document_id) {
    const source = `const id = Insert(ink.page, { kind: "frame", name: "Direct", x: 420, y: 0, width: 360, height: 624, fill: "#151413" });
        AddPage("Notes"); return id;`;
    const made = await call("execute", { document_id, request_id: "direct", label: "Draw Direct", scope: "document",
        direction: direction("Direct"), source });
    const seen = await request("tools/call", { name: "capture", arguments: { document_id, node_id: made.result } });
    return `Committed ${made.committed}, seen ${seen.content.some(item => item.type === "image")}.`;
}
// Writes one execute call the way Claude Code streams it, a few characters at a time, then runs it.
async function stream(document_id, how) {
    const session_id = "10000000-0000-4000-8000-000000000001";
    const event = event => console.log(JSON.stringify({ type: "stream_event", session_id, parent_tool_use_id: null, event }));
    const section = (name, fill) => `{ kind: "frame", name: "${name}", width: 328, height: 132, fill: "${fill}", layout: { direction: "column", padding: [16, 16, 16, 16] },
            children: [{ kind: "text", text: "${name}", font_size: 24, fill: "#151413" }] }`;
    const sections = [["Hero", "#FF562E"], ["Features", "#F9ECD8"], ["Pricing", "#E8D9C0"], ["Footer", "#CDBB9E"]];
    const source = (how === "stream-clash" ? `Update(Find({ name: "Cover" })[0].id, { x: 60 });\n` : "")
        + `const page = Insert(ink.page, { kind: "frame", name: "Landing", x: 420, y: 0, width: 360, fill: "#151413",
        layout: { direction: "column", gap: 8, padding: [16, 16, 16, 16] }, children: [
            ${sections.map(([name, fill]) => section(name, fill)).join(",\n            ")},
        ] });
        ${how === "stream-fail" ? 'throw new Error("Stopped on purpose");' : ""}
        return page;`;
    const args = { document_id, request_id: how, label: "Landing page", direction: direction("Landing"), source };
    const text = JSON.stringify(args);
    event({ type: "message_start", message: {} });
    event({ type: "content_block_start", index: 0, content_block: { type: "tool_use", id: "stream-1", name: "mcp__ink__execute", input: {} } });
    for (let at = 0; at < text.length; at += 12) {
        event({ type: "content_block_delta", index: 0, delta: { type: "input_json_delta", partial_json: text.slice(at, at + 12) } });
        await new Promise(resolve => setTimeout(resolve, 80));
    }
    event({ type: "content_block_stop", index: 0 });
    const answer = await request("tools/call", { name: "execute", arguments: args }, true);
    const result = JSON.parse(answer.content[0].text);
    const code = result.error?.code ?? result.code ?? (result.committed ? "committed" : "failed");
    console.log(JSON.stringify({ type: "user", session_id, message: { content: [
        { type: "tool_result", tool_use_id: "stream-1", content: code, is_error: code !== "committed" }] } }));
    return `Stream ${code}.`;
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
    const how = process.argv[3];
    const result = await (how === "direct" ? direct(document_id) : stream(document_id, how));
    console.log(JSON.stringify({ type: "result", session_id: "10000000-0000-4000-8000-000000000001", subtype: "success", result }));
}
setTimeout(() => process.exit(1), process.argv[3]?.startsWith("stream") ? 40000 : 10000).unref();
preview().finally(() => adapter.stdin.end());
