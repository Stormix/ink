// Keep these in step with crates/ink-desktop/src/settings/connect.rs.
const adapter = 'C:\\Users\\you\\AppData\\Local\\Programs\\Ink\\ink-mcp.exe';
const server = JSON.stringify({ command: adapter, args: [] });
const openCode = JSON.stringify({ type: 'local', command: [adapter], enabled: true });

export const agents = [
  {
    id: 'a',
    tool: 'Claude Code',
    how: 'Run this in your project folder.',
    detail: 'It only applies to that project.',
    code: `claude mcp add --scope local ink -- '${adapter}'`,
  },
  {
    id: 'b',
    tool: 'Codex',
    how: 'Run this to add Ink to your Codex user settings.',
    code: `codex mcp add ink -- '${adapter}'`,
  },
  {
    id: 'c',
    tool: 'Cursor',
    how: 'Merge into your project’s .cursor/mcp.json, then enable Ink in Cursor’s MCP settings.',
    code: `{\n  "mcpServers": {\n    "ink": ${server}\n  }\n}`,
  },
  {
    id: 'd',
    tool: 'OpenCode',
    how: 'Merge into opencode.json at your project root.',
    code: `{\n  "mcp": {\n    "ink": ${openCode}\n  }\n}`,
  },
  {
    id: 'e',
    tool: 'T3 Code',
    how: 'Paste into a T3 Code thread in your project.',
    code: `Add a project MCP server named ink using t3_mcp_server_update with this stdio configuration. Keep all other servers unchanged.\n${server}`,
  },
] as const;

export type Agent = (typeof agents)[number];
