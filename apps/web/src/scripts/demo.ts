// The three-step session in the hero. It plays once, when it scrolls into view.
type Scene = {
  who: string;
  ask: string;
  log: string[];
  count: string;
  sel: string;
  w: string;
  h: string;
  x: string;
  y: string;
  fill: string;
};

const scenes: Record<number, Scene> = {
  '1': {
    who: 'Claude Code',
    ask: 'Design a booking screen for Somna, our night train app.',
    log: ['Read the open file', 'Drew Booking', 'Checked the screen'],
    count: '1 agent',
    sel: 'Booking',
    w: '320',
    h: '660',
    x: '0',
    y: '0',
    fill: '#10143C',
  },
  '2': {
    who: 'Claude Code and Codex',
    ask: 'Show me two more directions. Make them really different.',
    log: ['Found space next to Booking', 'Claude drew Night', 'Codex drew Cabin'],
    count: '2 agents',
    sel: 'Night',
    w: '320',
    h: '660',
    x: '352',
    y: '0',
    fill: '#0F1444',
  },
  '3': {
    who: 'You',
    ask: 'I like the first one. I’ll change the button myself.',
    log: ['Selected Book couchette', 'Changed its colour'],
    count: '2 agents',
    sel: 'Book couchette',
    w: '280',
    h: '56',
    x: '20',
    y: '574',
    fill: '#F08F8F',
  },
};

const part = (name: string) => document.querySelector<HTMLElement>(`[data-demo="${name}"]`)!;
const buttons = [...document.querySelectorAll<HTMLButtonElement>('[data-step]')];
const stage = part('window');
let timers: number[] = [];
let plays = 0;

function show(step: number) {
  const scene = scenes[step]!;
  // Switching between two identical animations restarts the drawing.
  if (step === 1) stage.style.setProperty('--an', plays++ % 2 ? 'bb' : 'ba');
  stage.className = stage.className.replace(/\bs[123]\b/, `s${step}`);
  for (const key of ['who', 'ask', 'count', 'sel', 'w', 'h', 'x', 'y', 'fill'] as const)
    part(key).textContent = scene[key];
  const log = part('log');
  const line = log.firstElementChild!;
  log.classList.toggle('by-hand', step === 3);
  log.replaceChildren(
    ...scene.log.map((text) => {
      const next = line.cloneNode(true) as HTMLElement;
      next.textContent = text;
      return next;
    }),
  );
  for (const button of buttons) {
    const on = Number(button.dataset.step) === step;
    button.setAttribute('aria-pressed', String(on));
  }
}

const stopPlayback = () => {
  timers.forEach(clearTimeout);
  timers = [];
};

for (const button of buttons) {
  button.addEventListener('click', () => {
    watcher?.disconnect();
    stopPlayback();
    show(Number(button.dataset.step));
  });
}

let watcher: IntersectionObserver | undefined;
if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
  watcher = new IntersectionObserver(
    ([entry]) => {
      if (!entry?.isIntersecting) return;
      watcher!.disconnect();
      show(1);
      timers = [window.setTimeout(() => show(2), 6500), window.setTimeout(() => show(3), 14000)];
    },
    { threshold: 0.35 },
  );
  watcher.observe(stage);
}
