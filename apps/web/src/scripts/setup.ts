import { agents, type Agent } from '../agents';

const tools = document.querySelectorAll<HTMLButtonElement>('[data-agent]');
const setupCode = document.getElementById('setup-code')!;
const copy = document.querySelector<HTMLButtonElement>('#copy-setup')!;
const label = copy.querySelector('span')!;
const status = document.getElementById('copy-status')!;
let resetTimer: number | undefined;
let revision = 0;

function resetCopy() {
  revision++;
  clearTimeout(resetTimer);
  copy.classList.remove('copied');
  label.textContent = 'Copy';
  status.textContent = '';
}

copy.hidden = false;
copy.addEventListener('click', async () => {
  resetCopy();
  const request = revision;
  try {
    await navigator.clipboard.writeText(setupCode.textContent!);
  } catch {
    if (request !== revision) return;
    window.getSelection()?.selectAllChildren(setupCode);
    status.textContent = 'Clipboard unavailable. Use your device’s Copy command on the selected text.';
    return;
  }
  if (request !== revision) return;
  copy.classList.add('copied');
  label.textContent = 'Copied';
  status.textContent = 'Setup example copied to clipboard.';
  resetTimer = window.setTimeout(resetCopy, 2000);
});

function showSnippet(agent: Agent) {
  const { id, how, code } = agent;
  document.querySelector('#setup-how span')!.textContent = how;
  document.querySelector('.scope-detail')!.textContent = 'detail' in agent ? agent.detail : '';
  if (id === 'a' || id === 'b') {
    setupCode.textContent = code;
    return;
  }
  const tokens = /(?<key>"(?:\\.|[^"\\])*")(?=\s*:)|(?<string>"(?:\\.|[^"\\])*")|(?<literal>\b(?:true|false)\b)/g;
  // Keep the T3 request plain and preserve every character between tokens for selection.
  tokens.lastIndex = code.indexOf('{');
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
    resetCopy();
    for (const other of tools) other.setAttribute('aria-pressed', String(other === button));
    showSnippet(agent);
  });
}
