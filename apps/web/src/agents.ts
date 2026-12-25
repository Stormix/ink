// Keep these in step with crates/ink-desktop/src/settings/connect.rs.
const adapter = 'C:\\Users\\you\\AppData\\Local\\Programs\\Ink\\ink-mcp.exe';
const server = JSON.stringify({ command: adapter, args: [] });
const openCode = JSON.stringify({ type: 'local', command: [adapter], enabled: true });

export const agents = [
  {
    id: 'a',
    tool: 'Claude Code',
    how: 'Run this command in your project folder. It adds Ink to Claude Code for this project only.',
    code: `claude mcp add --scope local ink -- '${adapter}'`,
  },
  {
    id: 'b',
    tool: 'Codex',
    how: 'Run this command to add Ink to your Codex user configuration.',
    code: `codex mcp add ink -- '${adapter}'`,
  },
  {
    id: 'c',
    tool: 'Cursor',
    how: 'Merge this entry into .cursor/mcp.json in your project, then enable Ink in Cursor’s MCP settings.',
    code: `{\n  "mcpServers": {\n    "ink": ${server}\n  }\n}`,
  },
  {
    id: 'd',
    tool: 'OpenCode',
    how: 'Merge this entry into opencode.json at the root of your project.',
    code: `{\n  "mcp": {\n    "ink": ${openCode}\n  }\n}`,
  },
  {
    id: 'e',
    tool: 'T3 Code',
    how: 'Paste this request into a T3 Code thread in the project where you want to use Ink.',
    code: `Add a project MCP server named ink using t3_mcp_server_update with this stdio configuration. Keep all other servers unchanged.\n${server}`,
  },
] as const;

export type Agent = (typeof agents)[number];
