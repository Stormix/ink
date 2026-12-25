import { agents, type Agent } from '../agents';

const tools = document.querySelectorAll<HTMLButtonElement>('[data-agent]');
const setupCode = document.getElementById('setup-code')!;

function showSnippet({ id, how, code }: Agent) {
  document.getElementById('setup-how')!.textContent = how;
  const shell = id === 'a' || id === 'b';
  const tokens = shell
    ? /(?<command>^\w+ mcp add)|(?<flag>--[\w-]*)|(?<string>'(?:''|[^'])*')/g
    : /(?<key>"(?:\\.|[^"\\])*")(?=\s*:)|(?<string>"(?:\\.|[^"\\])*")|(?<literal>\b(?:true|false)\b)/g;
  // Keep the T3 request plain and preserve every character between tokens for selection.
  if (!shell) tokens.lastIndex = code.indexOf('{');
  const fragment = document.createDocumentFragment();
  let end = 0;
  for (const match of code.matchAll(tokens)) {
    const span = document.createElement('span');
    const groups = match.groups!;
    span.className = Object.keys(groups).find(key => groups[key] !== undefined)!;
    span.textContent = match[0];
    fragment.append(code.slice(end, match.index), span);
    end = match.index + match[0].length;
  }
  fragment.append(code.slice(end));
  setupCode.replaceChildren(fragment);
}

for (const button of tools) {
  const agent = agents.find(({ tool }) => tool === button.dataset.agent);
  if (!agent) continue;
  if (button.getAttribute('aria-pressed') === 'true') showSnippet(agent);

  button.addEventListener('click', () => {
    for (const other of tools) other.setAttribute('aria-pressed', String(other === button));
    showSnippet(agent);
  });
}
