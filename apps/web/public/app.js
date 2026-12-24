const page = document.querySelector('.page');
const status = document.getElementById('status');
const agents = { a: 'Claude', b: 'Codex', c: 'Cursor', d: 'OpenCode', e: 'T3 Code' };

function desktopPlatform({ userAgentData, platform, userAgent, maxTouchPoints = 0 }) {
  const os = userAgentData?.platform || platform || userAgent;
  if (userAgentData?.mobile || /Android|iPhone|iPad|iPod|Windows Phone/i.test(userAgent)) return;
  if (/^Win|Windows NT/i.test(os)) return 'windows';
  // iPadOS can identify itself as a Mac when requesting desktop sites.
  if (/Mac/i.test(os) && maxTouchPoints <= 1) return 'mac';
}

const downloads = document.getElementById('downloads');
const desktop = desktopPlatform(navigator);
for (const group of document.querySelectorAll('.download')) {
  const link = group.querySelector('a');
  const picker = group.querySelector('button');
  if (desktop) {
    const name = desktop === 'mac' ? 'Mac' : 'Windows';
    const label = group.querySelector('span');
    if (label) label.textContent = `Download for ${name}`;
    link.setAttribute('aria-label', desktop === 'mac' ? 'Download for Mac with Apple Silicon' : 'Download for Windows x64');
    link.href = document.getElementById(`${desktop}-installer`).href;
    link.querySelector('use').setAttribute('href', `#${desktop}`);
    picker.hidden = !downloads.showModal;
    picker.addEventListener('click', () => downloads.showModal());
  } else if (downloads.showModal) {
    link.setAttribute('aria-haspopup', 'dialog');
    link.addEventListener('click', event => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      downloads.showModal();
    });
  }
}
if (desktop) {
  document.getElementById('platform').textContent = desktop === 'mac'
    ? 'Apple Silicon · macOS 14+ · Experimental'
    : 'Windows x64 · Unsigned installer';
}

function setUndone(hand, undone) {
  page.classList.toggle(`off-${hand}`, undone);
  const button = document.querySelector(`[data-hand="${hand}"]`);
  button.classList.toggle('undone', undone);
  button.querySelector('span').textContent = `${undone ? 'Redo' : 'Undo'} ${agents[hand] ?? 'yours'}`;
}

function announce(hand, undone) {
  if (hand === 'you') {
    return undone ? 'Your line is undone.' : 'Your line is back.';
  }
  return `${agents[hand]}’s line is ${undone ? 'undone, all the way down the page' : 'back'}.`;
}

function change(hand, undone) {
  setUndone(hand, undone);
  status.textContent = announce(hand, undone);
  rideLines();
}

for (const button of document.querySelectorAll('[data-hand]')) {
  const { hand } = button.dataset;
  button.addEventListener('click', () => change(hand, !page.classList.contains(`off-${hand}`)));
}

// As in Ink, the shortcut only undoes your own work.
document.addEventListener('keydown', (event) => {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || !page.classList.contains('drawn')) return;
  const key = event.key.toLowerCase();
  if (key !== 'z' && key !== 'y') return;
  event.preventDefault();
  const undone = key === 'z' && !event.shiftKey;
  if (undone !== page.classList.contains('off-you')) change('you', undone);
});

// CSS moves the lines. Each hand follows the drawn end of its own.
const riders = [...document.querySelectorAll('.hero-art')].map((svg) => ({
  svg,
  hands: Object.keys(agents).map((key) => {
    const line = svg.querySelector(`.ln.${key}`);
    return { line, length: line.getTotalLength(), hand: svg.querySelector(`.hand.${key}`) };
  }),
}));
let frame;

function rideLines() {
  cancelAnimationFrame(frame);
  const { svg, hands } = riders.find((rider) => rider.svg.getClientRects().length);
  for (const { line, length, hand } of hands) {
    const drawn = Math.min(1, Math.max(0, 1 - parseFloat(getComputedStyle(line).strokeDashoffset)));
    const { x, y } = line.getPointAtLength(length * drawn);
    hand.setAttribute('transform', `translate(${x.toFixed(1)} ${y.toFixed(1)})`);
  }
  if (svg.getAnimations({ subtree: true }).length) frame = requestAnimationFrame(rideLines);
}
rideLines();
matchMedia('(max-width: 760px)').addEventListener('change', rideLines);

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
const petals = document.querySelector('.petals').ownerSVGElement;
[...petals.querySelectorAll('.petals use')].forEach((petal, i) => petal.style.setProperty('--i', i));

if (!reducedMotion.matches) {
  const arrivals = new IntersectionObserver((entries) => {
    for (const { isIntersecting, target } of entries) {
      if (!isIntersecting) continue;
      target.classList.replace('waiting', 'arriving');
      arrivals.unobserve(target);
    }
  }, { rootMargin: '0px 0px -25% 0px' });
  for (const svg of [petals, ...document.querySelectorAll('.shot svg, .tools svg, .finale')]) {
    svg.classList.add('waiting');
    arrivals.observe(svg);
  }
}

document.getElementById('undo-fifty').addEventListener('click', ({ currentTarget }) => {
  petals.classList.remove('waiting', 'arriving');
  const undone = petals.classList.toggle('undone');
  currentTarget.classList.toggle('undone', undone);
  currentTarget.querySelector('span').textContent = `${undone ? 'Redo' : 'Undo'} 50 strokes`;
});

// The visitor's name tag. The cursor itself is a CSS one, so it never lags.
const badge = document.querySelector('.badge');
document.addEventListener('pointermove', ({ pointerType, clientX, clientY }) => {
  if (pointerType === 'touch') return;
  badge.style.transform = `translate(${clientX}px, ${clientY}px)`;
  badge.classList.add('here');
});
document.documentElement.addEventListener('pointerleave', () => badge.classList.remove('here'));

const undoKey = /Mac/.test(navigator.platform) ? '⌘Z' : 'Ctrl+Z';
const shortcut = matchMedia('(any-hover: hover)').matches ? ` ${undoKey} works too.` : '';
let stopDrawing = () => {};

function startDrawing(event) {
  if (event.button) return;
  stopDrawing();
  const svg = event.currentTarget;
  const mine = svg.querySelector('.mine');
  const cursor = svg.querySelector('.you');
  const toArtwork = ({ clientX, clientY }) => {
    const box = svg.getBoundingClientRect();
    const { width, height } = svg.viewBox.baseVal;
    return [((clientX - box.left) / box.width) * width, ((clientY - box.top) / box.height) * height];
  };
  const point = (x, y) => `${x.toFixed(1)} ${y.toFixed(1)}`;

  let last = toArtwork(event);
  let d = `M${point(...last)}`;
  let path;

  const move = (moved) => {
    if (moved.pointerId !== event.pointerId) return;
    const next = toArtwork(moved);
    if (Math.hypot(next[0] - last[0], next[1] - last[1]) < 5) return;
    if (!path) {
      if (page.classList.contains('off-you')) {
        for (const lines of document.querySelectorAll('.mine')) lines.replaceChildren();
      }
      path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      mine.append(path);
      page.classList.add('drawn', 'drawing');
      document.querySelector('[data-hand="you"]').hidden = false;
      setUndone('you', false);
      status.textContent = `That line is yours, with its own undo button.${shortcut}`;
    }
    d += `Q${point(...last)} ${point((last[0] + next[0]) / 2, (last[1] + next[1]) / 2)}`;
    last = next;
    path.setAttribute('d', `${d}L${point(...next)}`);
    cursor.setAttribute('transform', `translate(${point(...next)})`);
  };

  const controller = new AbortController();
  const { signal } = controller;
  stopDrawing = () => {
    controller.abort();
    page.classList.remove('drawing');
  };
  const end = (ended) => {
    if (ended.pointerId === event.pointerId) stopDrawing();
  };
  window.addEventListener('pointermove', move, { signal });
  window.addEventListener('pointerup', end, { signal });
  window.addEventListener('pointercancel', end, { signal });
}

for (const svg of document.querySelectorAll('.hero-art')) {
  svg.addEventListener('pointerdown', startDrawing);
}

// Keep these in step with crates/ink-desktop/src/settings/connect.rs.
const adapter = 'C:\\Users\\you\\AppData\\Local\\Programs\\Ink\\ink-mcp.exe';
const server = JSON.stringify({ command: adapter, args: [] });
const openCode = JSON.stringify({ type: 'local', command: [adapter], enabled: true });
const setups = {
  a: [
    'Run this command in your project folder. It adds Ink to Claude Code for this project only.',
    `claude mcp add --scope local ink -- '${adapter}'`,
  ],
  b: ['Run this command to add Ink to your Codex user configuration.', `codex mcp add ink -- '${adapter}'`],
  c: [
    'Merge this entry into .cursor/mcp.json in your project, then enable Ink in Cursor’s MCP settings.',
    `{\n  "mcpServers": {\n    "ink": ${server}\n  }\n}`,
  ],
  d: [
    'Merge this entry into opencode.json at the root of your project.',
    `{\n  "mcp": {\n    "ink": ${openCode}\n  }\n}`,
  ],
  e: [
    'Paste this request into a T3 Code thread in the project where you want to use Ink.',
    `Add a project MCP server named ink using t3_mcp_server_update with this stdio configuration. Keep all other servers unchanged.\n${server}`,
  ],
};
const setup = document.getElementById('setup');
const tools = document.querySelectorAll('[data-tool]');
const setupCode = document.getElementById('setup-code');

function showSnippet(tool) {
  const [how, code] = setups[tool];
  document.getElementById('setup-how').textContent = how;
  const shell = tool === 'a' || tool === 'b';
  const tokens = shell
    ? /(?<command>^\w+ mcp add)|(?<flag>--[\w-]*)|(?<string>'(?:''|[^'])*')/g
    : /(?<key>"(?:\\.|[^"\\])*")(?=\s*:)|(?<string>"(?:\\.|[^"\\])*")|(?<literal>\b(?:true|false)\b)/g;
  // Keep the T3 request plain and preserve every character between tokens for selection.
  if (!shell) tokens.lastIndex = code.indexOf('{');
  const fragment = document.createDocumentFragment();
  let end = 0;
  for (const match of code.matchAll(tokens)) {
    const span = document.createElement('span');
    span.className = Object.keys(match.groups).find(key => match.groups[key] !== undefined);
    span.textContent = match[0];
    fragment.append(code.slice(end, match.index), span);
    end = match.index + match[0].length;
  }
  fragment.append(code.slice(end));
  setupCode.replaceChildren(fragment);
}

showSnippet(setup.querySelector('[aria-pressed="true"]')?.dataset.tool ?? 'a');

// Draws the chosen agent's line in from the page edge and plugs it into the name.
function plugIn(tool) {
  if (reducedMotion.matches || page.classList.contains(`off-${tool}`)) return;
  const dot = document.querySelector(`.tools circle.${tool}`);
  const end = 2700;
  const offscreen = Math.max(0, end - innerWidth) / (end - dot.cx.baseVal.value);
  const easing = 'cubic-bezier(.16, 1, .3, 1)';
  document.querySelector(`.tools .ln.${tool}`).animate(
    { strokeDashoffset: [1 - offscreen, 0] },
    { duration: 700, easing },
  );
  dot.animate({ transform: ['scale(0)', 'scale(1)'] }, { delay: 350, duration: 350, easing, fill: 'backwards' });
}

for (const button of tools) {
  button.addEventListener('click', () => {
    const { tool } = button.dataset;
    for (const other of tools) other.setAttribute('aria-pressed', String(other === button));
    setup.classList.remove(...Object.keys(setups));
    setup.classList.add(tool);
    plugIn(tool);
    showSnippet(tool);
  });
}
