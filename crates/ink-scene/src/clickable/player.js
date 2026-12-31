// Plays an exported prototype. The rules are those of play.rs, so both answer a click alike.
(() => {
  'use strict';

  /** Reads JSON into objects that hold nothing else, since a layer or value can have any name. */
  const parse = (json) => JSON.parse(json, (_, value) =>
    (value && typeof value === 'object' && !Array.isArray(value) ? Object.assign(Object.create(null), value) : value));

  const DATA = parse(document.getElementById('ink-data').textContent);
  const MOST_ROUNDS = 8;
  const MOST_TURNS = 6;
  const MOST_VISITS = 1000;
  const SHORTEST_DELAY = 16;
  /** Milliseconds that delays catch up when the browser was busy or asleep. */
  const MOST_LATE = 100;
  const KEYS = ['Enter', 'Escape', 'Backspace', 'Delete', 'ArrowLeft', 'ArrowRight', 'ArrowUp',
    'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown'];
  const SIDES = { left: [-1, 0], right: [1, 0], top: [0, -1], bottom: [0, 1] };
  const CURVES = {
    linear: 'linear',
    ease_in: 'cubic-bezier(.32,0,.67,0)',
    ease_out: 'cubic-bezier(.33,1,.68,1)',
    ease_in_out: 'cubic-bezier(.65,0,.35,1)',
  };
  const STYLE = `
    html,body{margin:0;height:100%;overflow:hidden}
    .ink-stage{position:fixed;inset:0;overflow:hidden;overflow:clip;touch-action:manipulation;
      user-select:none;-webkit-user-select:none;-webkit-tap-highlight-color:transparent}
    .ink-lane{position:absolute;overflow:hidden;overflow:clip;transform-origin:0 0;isolation:isolate}
    .ink-lane>section{position:absolute!important;margin:0;padding:0;isolation:isolate;scrollbar-width:none}
    .ink-shade{position:absolute;inset:0}
    [data-scroll]{scrollbar-width:none;overscroll-behavior:none}
    .ink-lane ::-webkit-scrollbar,section::-webkit-scrollbar{display:none}
    .ink-pinned{position:absolute;inset:0;overflow:hidden;pointer-events:none}
    .ink-pinned>*{pointer-events:auto}
    .ink-field{position:absolute;margin:0;padding:0;border:0;outline:0;background:none;
      border-radius:0;box-sizing:border-box;resize:none;overflow:hidden;appearance:none;
      user-select:text;-webkit-user-select:text}
    .ink-ghost,.ink-ghost *{pointer-events:none!important}
    .ink-attic,[data-off]{display:none!important}`;

  const make = (name, kind = 'div') => Object.assign(document.createElement(kind), { className: name });
  const all = (root, query) => [...root.querySelectorAll(query)];
  const clamp = (value, low, high) => Math.min(Math.max(value, low), high);
  const px = (value) => `${value}px`;
  const sorted = (map) => [...map].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const isIn = (inner, outer) => inner === outer || inner.startsWith(`${outer}/`);
  const isNear = (one, other) => isIn(one, other) || isIn(other, one);
  const valueKey = (owner, name) => `${owner}\n${name}`;

  // ---- The page

  const screens = new Map(DATA.screens.map((screen) => [screen.id, screen]));
  const sections = new Map();
  /** Every element of a layer. Looks repeat a layer, and at most one of them shows. */
  const byPath = new Map();
  const groups = [];
  const anchors = [];
  const ports = [];
  const fields = new Map();
  /** What texts that show values hold when those are empty. */
  const drawn = new Map();
  const formulas = new Map();
  const shades = new Map();
  const stage = make('ink-stage');
  const lane = make('ink-lane');
  const attic = make('ink-attic');
  /** Layers with settings that depend on values or the pointer. */
  let settled = [];

  const entryOf = (el) => (el.inkEntry ??= {
    ...DATA.layers[el.dataset.id], ...(el.dataset.own ? parse(el.dataset.own) : {}),
  });
  /** A layer in a variant that only shows for a moment stands for the one that rests there. */
  const pathOf = (el) => now?.stands.get(el) ?? el.dataset.id;
  const isOff = (el) => el.closest('[data-off]') !== null;
  const isShown = (el) => el.closest('[data-off],[hidden]') === null;
  const find = (path) => now.alias.get(path)
    ?? (byPath.get(path) ?? []).find((el) => lane.contains(el) && !isOff(el));
  const has = (path) => path.startsWith('\0') || find(path) !== undefined;
  const frameOf = (el) => el.closest('section[data-screen]')?.dataset.screen;

  function* around(el) {
    for (let next = el.closest('[data-id]'); next; next = next.parentElement?.closest('[data-id]')) {
      yield next;
    }
  }

  function setUp() {
    document.head.append(Object.assign(document.createElement('style'), { textContent: STYLE }));
    for (const section of all(document, 'section[data-screen]')) {
      sections.set(section.dataset.screen, section);
      section.hidden = false;
      attic.append(section);
    }
    stage.append(lane);
    document.body.append(stage, attic);
    const layers = all(attic, '[data-id]');
    for (const el of layers) {
      const path = el.dataset.id;
      byPath.set(path, [...(byPath.get(path) ?? []), el]);
      if (el.dataset.look !== undefined) group(el);
    }
    all(attic, '[data-scroll]').forEach(port);
    for (const box of all(attic, '[data-text]')) drawn.set(box, [...box.childNodes]);
    for (const box of all(attic, '[data-formulas]')) formulas.set(box, parse(box.dataset.formulas));
    const live = ['input', 'shows', 'tie', 'visible', 'states'];
    settled = layers.filter((el) => live.some((name) => name in (entryOf(el).prototype ?? {})));
    for (const el of layers) {
      if (!entryOf(el).interactions?.click || entryOf(el).prototype?.input) continue;
      el.setAttribute('role', 'button');
      // One with words in it is called what they say.
      if (!el.textContent.trim()) el.setAttribute('aria-label', entryOf(el).name || 'Button');
    }
    for (const link of all(attic, 'a[href]')) {
      const text = link.parentElement.parentElement;
      const clicks = text.dataset.id !== undefined && acts(text, 'click');
      if (!clicks && /^(https?|mailto):/i.test(link.getAttribute('href'))) {
        anchors.push(link);
        link.rel = 'noopener noreferrer';
      } else {
        link.removeAttribute('href');
      }
    }
  }

  /** Puts the elements that are looks of one layer together. The first one shows at first. */
  function group(el) {
    const { look, of = '' } = el.dataset;
    const isState = look.startsWith('state:');
    el.hidden = el.hidden && 'visible' in (entryOf(el).prototype ?? {});
    Object.assign(el, { inkComponent: isState ? of : look, inkState: isState ? look.slice(6) : '' });
    const other = byPath.get(el.dataset.id).find((other) => other.inkGroup && other.parentElement === el.parentElement);
    if (other) other.inkGroup.els.push(el);
    else groups.push({ els: [el] });
    el.inkGroup = other?.inkGroup ?? groups.at(-1);
  }

  /** Where a layer is in the one around it. */
  function drawnBox({ style: { left, top, width, height, transform } }) {
    const moved = /matrix\(([^)]*)\)/.exec(transform)?.[1].split(',').map(Number) ?? [];
    return {
      at: [(parseFloat(left) || 0) + (moved[4] || 0), (parseFloat(top) || 0) + (moved[5] || 0)],
      size: [parseFloat(width) || 0, parseFloat(height) || 0],
    };
  }

  /** Lets a frame scroll. What stays in place goes in front of what moves. */
  function port(scroller) {
    const el = scroller.closest('[data-id]');
    const pinned = make('ink-pinned');
    const own = { el, scroller, axes: scroller.dataset.scroll, size: drawnBox(el).size, fixed: [], range: [0, 0] };
    const [wide, high] = drawnBox(scroller.firstElementChild).size;
    pinned.style.borderRadius = scroller.style.borderRadius;
    Object.assign(scroller.style, { display: 'grid', gridTemplate: `${high}px/${wide}px` });
    scroller.tabIndex = -1;
    scroller.after(pinned);
    for (const child of [...scroller.children].filter((child) => child.dataset.pin)) {
      const { at, size } = drawnBox(child);
      if (child.dataset.pin === 'fixed') {
        pinned.append(child);
        own.fixed.push({ child, at, size });
        continue;
      }
      child.style.transform = child.style.transform.replace(/,[^,]*,[^,]*\)$/, ',0,0)');
      Object.assign(child.style, { position: 'sticky', left: '0', top: '0', gridArea: '1/1',
        placeSelf: 'start', marginLeft: px(at[0]), marginTop: px(at[1]) });
    }
    scroller.addEventListener('scroll', () => scrolled(own), { passive: true });
    ports.push(own);
  }

  // ---- What happened so far

  const session = {};

  function restart() {
    Object.assign(session, {
      screen: DATA.start,
      back: [],
      /** The component that instances show until a restart, by frame. */
      lasting: new Map(),
      sheets: [],
      scroll: new Map(),
      values: new Map(),
      rounds: 0,
    });
    lift();
  }

  /** Takes the pointer off the screen, as when another one comes. */
  function lift() {
    Object.assign(session, {
      pointer: null, hovered: [], inside: [], pressed: null, focus: null, timers: new Map(), rounds: 0,
    });
  }

  /** What to show now, as one plain value that says whether two pictures are the same. */
  function shoot(hovered = session.hovered) {
    const holds = [...hovered.flatMap((own) => own.holds), ...(session.pressed?.holds ?? [])];
    const sheets = [...session.sheets];
    for (const { sheet } of holds.filter((hold) => hold.sheet)) {
      if (!sheets.some((open) => open.to === sheet.to)) sheets.push(sheet);
    }
    const looks = new Map();
    const scroll = new Map();
    const look = (path) => {
      if (!looks.has(path)) looks.set(path, {});
      return looks.get(path);
    };
    for (const frame of [session.screen, ...sheets.map((sheet) => sheet.to)]) {
      for (const [path, to] of session.lasting.get(frame) ?? []) look(path).lasting = to;
      for (const [path, to] of session.scroll.get(frame) ?? []) scroll.set(path, to);
    }
    const states = new Set();
    for (const { variant, state } of holds) {
      if (variant) look(variant.path).held = variant.to;
      if (state) states.add(JSON.stringify(state));
    }
    const shot = {
      screen: session.screen,
      looks: sorted(looks).map(([path, { lasting, held }]) => [path, { lasting, held }]),
      sheets,
      scroll: sorted(scroll),
      values: sorted(session.values),
      states: [...states].sort(),
      room: [document.documentElement.clientWidth, document.documentElement.clientHeight],
    };
    return { ...shot, key: JSON.stringify(shot) };
  }

  // ---- Showing a picture

  /** The picture the page is laid out as, which looking back at an earlier one changes for a while. */
  let now = null;
  let view = null;
  let busy = 0;

  /** A value as Ink writes it, which is without an exponent. */
  const text = (value) => {
    if (Object.is(value, -0)) return '-0';
    const plain = String(value);
    const parts = typeof value === 'number' && /^(-?)(\d)\.?(\d*)e([+-]\d+)$/.exec(plain);
    if (!parts) return plain;
    const [, sign, first, rest, power] = parts;
    const digits = first + rest;
    return sign + (power > 0 ? digits.padEnd(+power + 1, '0') : `0.${'0'.repeat(-power - 1)}${digits}`);
  };
  const number = (value) => {
    if (typeof value === 'number') return value;
    const plain = typeof value === 'string' ? value.trim() : '';
    return /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(plain) && Number.isFinite(+plain) ? +plain : null;
  };

  const firstOf = (owner, name) => DATA.values[owner]?.[name];

  /** A value from a layer outwards, then on what shows, then on any other screen. */
  function read(el, name, values = now.values) {
    const places = [...around(el)].map(pathOf).concat(now.frames);
    const holds = (owner) => firstOf(owner, name) !== undefined;
    const owner = places.find(holds)
      ?? DATA.roots.find((id) => holds(id) && values.has(valueKey(id, name)))
      ?? DATA.roots.find(holds);
    if (owner === undefined) return null;
    const key = valueKey(owner, name);
    return { key, value: values.has(key) ? values.get(key) : firstOf(owner, name) };
  }

  function passes({ value, is, than, length }, look) {
    let own = look(value);
    if (own === undefined) return false;
    if (length) own = [...text(own)].length;
    if (is === 'empty') return own === '';
    if (is === 'filled') return own !== '';
    const other = typeof than === 'object' && than !== null ? look(than.value) : than;
    if (other === undefined || other === null) return false;
    const [a, b] = [number(own), number(other)];
    const both = a !== null && b !== null;
    const equal = typeof own === typeof other && typeof own !== 'number' ? own === other : both && a === b;
    switch (is) {
      case 'equal': return equal;
      case 'not_equal': return !equal;
      case 'more': return both && a > b;
      case 'less': return both && a < b;
      case 'at_least': return both && a >= b;
      case 'at_most': return both && a <= b;
      case 'contains': return text(own).toLowerCase().includes(text(other).toLowerCase());
      default: return false;
    }
  }

  function pass({ tests = [], any }, el, values) {
    const look = (name) => read(el, name, values)?.value;
    return any ? tests.some((test) => passes(test, look)) : tests.every((test) => passes(test, look));
  }

  /** The variant that a tied instance shows, from the one it shows otherwise. */
  function tied(names, component, tie, on) {
    if (!names?.[component]) return undefined;
    const own = names[component];
    const wanted = on ? tie.on : tie.off;
    const shared = (id) => Object.keys(names[id]).filter((name) => names[id][name] === own[name]).length;
    const fits = Object.keys(names).filter((id) => names[id][tie.property] === wanted).sort();
    return fits.reduce((best, id) => (best !== undefined && shared(best) >= shared(id) ? best : id), undefined);
  }

  /** What a layer does and its settings. While a variant is held, those of the resting one count. */
  function own(el) {
    const { interactions: does = {}, prototype: settings = {} } = entryOf(el);
    if (!now?.resting.size) return { does, settings };
    let same = now.resting.get(el);
    for (const layer of around(el)) {
      const rest = layer === el ? undefined : now.resting.get(layer);
      const other = rest && byPath.get(pathOf(el))?.find((other) => other.closest('[data-off]') === rest);
      if (other) same = now.resting.get(other) ?? other;
    }
    if (!same) return { does, settings };
    const { interactions = {}, prototype = {} } = entryOf(same);
    return { does: now.resting.has(el) ? { ...interactions, ...does } : interactions, settings: prototype };
  }

  const acts = (el, trigger) => {
    const { does, settings } = own(el);
    return trigger in does
      || (trigger === 'click' && 'input' in settings)
      || ((trigger === 'hover' || trigger === 'press')
        && Object.values(settings.states ?? {}).some((state) => state.on === trigger));
  };
  const actsOn = (el, triggers) => triggers.some((trigger) => acts(el, trigger));

  /** The states a layer is in, as those of values, then of the pointer. Pressing includes hovering. */
  function activeStates(el, shot) {
    const states = entryOf(el).prototype?.states ?? {};
    const names = Object.keys(states).sort();
    const held = (on) => names.filter((name) =>
      states[name].on === on && shot.states.includes(JSON.stringify([pathOf(el), name])));
    const press = held('press');
    return [
      ...names.filter((name) => states[name].tests?.length && pass(states[name], el)),
      ...(press.length ? press : held('hover')),
    ];
  }

  /** Shows one look of each layer that has several. True when that changed something. */
  function pickLooks(shot, looks) {
    let changed = false;
    for (const map of [now.resting, now.lasting, now.stands, now.alias]) map.clear();
    for (const { els } of groups) {
      if (!lane.contains(els[0])) continue;
      const path = pathOf(els[0]);
      const { lasting, held } = looks.get(path) ?? {};
      const known = (component) => component && els.some((el) => el.inkComponent === component);
      const rest = known(lasting) ? lasting : els[0].inkComponent;
      const shows = known(held) ? held : rest;
      const mine = els.filter((el) => el.inkComponent === shows);
      const active = activeStates(mine[0], shot);
      const by = (state) => mine.find((el) => el.inkState === state);
      const el = by(active.join('|')) ?? active.toReversed().map(by).find(Boolean) ?? mine[0];
      for (const other of els) {
        changed ||= (other === el) === other.hasAttribute('data-off');
        other.toggleAttribute('data-off', other !== el);
      }
      if (rest) now.lasting.set(path, rest);
      if (rest === shows) continue;
      now.resting.set(el, els.find((other) => other.inkComponent === rest));
      for (const inner of all(el, '[data-rest]')) {
        const other = parse(inner.dataset.rest)[rest];
        if (!other) continue;
        now.stands.set(inner, other);
        if (!isOff(inner)) now.alias.set(other, inner);
      }
    }
    return changed;
  }

  const lastingOf = (el) => now.lasting.get(pathOf(el)) ?? entryOf(el).component ?? undefined;

  function follow(shot) {
    const looks = new Map(shot.looks);
    for (let turn = 0; turn < MOST_TURNS; turn += 1) {
      let changed = pickLooks(shot, looks);
      for (const el of settled) {
        const { tie } = lane.contains(el) && !isOff(el) ? own(el).settings : {};
        if (!tie) continue;
        const component = lastingOf(el);
        const to = tied(entryOf(el).names, component, tie, pass(tie, el));
        if (to === undefined || to === component) continue;
        looks.set(pathOf(el), { ...looks.get(pathOf(el)), lasting: to });
        changed = true;
      }
      if (!changed) return;
    }
  }

  function calculate(el, { raw, tokens }) {
    const direct = read(el, raw.trim());
    if (direct) return text(direct.value);
    const stack = [];
    for (const token of tokens) {
      if (typeof token === 'number') stack.push(token);
      else if (typeof token === 'object') {
        const n = number(read(el, token.value)?.value);
        if (n === null) return null;
        stack.push(n);
      } else if (token === '~') stack.push(-stack.pop());
      else {
        const b = stack.pop(), a = stack.pop();
        const result = token === '+' ? a + b : token === '-' ? a - b : token === '*' ? a * b : a / b;
        if (!Number.isFinite(result)) return null;
        stack.push(result);
      }
    }
    const rounded = Math.round(stack.pop() * 100) / 100;
    return Number.isFinite(rounded) ? String(rounded) : null;
  }

  function showValues() {
    for (const [box, [source, parts]] of formulas) {
      if (!lane.contains(box) || isOff(box)) continue;
      let start = 0, out = '';
      for (const part of parts) {
        const raw = '{' + part.raw + '}';
        const at = source.indexOf(raw, start);
        out += source.slice(start, at) + (calculate(box, part) ?? raw);
        start = at + raw.length;
      }
      const value = out + source.slice(start);
      if (value === source) box.replaceChildren(...drawn.get(box));
      else box.textContent = value;
    }
    const live = settled.filter((el) => lane.contains(el) && !isOff(el));
    for (const el of live) {
      const { visible } = own(el).settings;
      if (visible) el.hidden = !pass(visible, el);
    }
    for (const el of live) {
      const { input, shows } = own(el).settings;
      const name = (input ?? shows)?.value;
      const found = name === undefined ? null : read(el, name);
      const box = textIn(el);
      if (name === undefined || !box) continue;
      const shown = found ? text(found.value) : '';
      if (input && isShown(el)) fill(field(el, box), shown);
      write(box, shown);
    }
  }

  /** The element with the type of the first text in a layer. */
  const textIn = (el) => all(el, '[data-text]').find((inner) => !isOff(inner));

  function write(box, value) {
    if (value !== '') box.textContent = value;
    else box.replaceChildren(...drawn.get(box));
    // One that grows with its words does so to both sides, or to the left.
    const align = value !== '' && box.style.whiteSpace === 'pre' ? box.style.textAlign : '';
    box.style.right = align === 'center' ? 'auto' : '0';
    box.style.left = { center: '50%', right: 'auto' }[align] ?? '0';
    box.style.translate = align === 'center' ? '-50% 0' : '';
    if (fields.has(box)) box.style.visibility = fields.get(box).value ? 'hidden' : '';
  }

  /** A real text field in the place of a text, so that pasting and input methods work. */
  function field(el, box) {
    const known = fields.get(box);
    if (known) return known;
    const type = getComputedStyle(box);
    const words = drawn.get(box).map((node) => node.textContent).join(' ').trim();
    const home = box.parentElement;
    const fits = box.style.whiteSpace === 'pre';
    const size = parseFloat(type.fontSize);
    const long = box.querySelector('br') || (home.offsetHeight > size * 2.5 && !fits);
    const input = make('ink-field', long ? 'textarea' : 'input');
    for (const name of ['fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'letterSpacing',
      'lineHeight', 'textAlign', 'color']) input.style[name] = type[name];
    const extra = fits ? size * 8 : 0;
    Object.assign(input.style, {
      left: px(-({ center: extra / 2, right: extra }[type.textAlign] ?? 0)),
      width: px(home.offsetWidth + extra),
      top: px(box.offsetTop),
      height: px(long ? Math.max(home.offsetHeight - box.offsetTop, box.offsetHeight) : parseFloat(type.lineHeight)),
    });
    input.setAttribute('aria-label', entryOf(el).name || words || 'Text');
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.inkLayer = el;
    const typed = () => {
      const { value } = input;
      meanwhile(() => typeInto(pathOf(el), value));
    };
    input.addEventListener('input', (event) => {
      box.style.visibility = input.value ? 'hidden' : '';
      if (!event.isComposing) typed();
    });
    input.addEventListener('compositionstart', () => { input.inkComposing = true; });
    input.addEventListener('compositionend', () => {
      input.inkComposing = false;
      typed();
    });
    input.addEventListener('focus', () => { if (!busy) session.focus = pathOf(el); });
    input.addEventListener('blur', () => { if (!busy && session.focus === pathOf(el)) session.focus = null; });
    box.after(input);
    fields.set(box, input);
    return input;
  }

  function fill(input, value) {
    const same = number(value) !== null && number(value) === number(input.value);
    if (!input.inkComposing && input.value !== value && !same) input.value = value;
  }

  /** Lays the page out as a picture. Nothing happens when it is already. */
  function show(shot) {
    if (now?.key === shot.key) return;
    busy += 1;
    const { sheets } = shot;
    const frames = [shot.screen, ...sheets.map((sheet) => sheet.to)];
    now = { key: shot.key, shot, frames, values: new Map(shot.values),
      resting: new Map(), lasting: new Map(), stands: new Map(), alias: new Map(), ratio: 1, size: [0, 0] };
    const wanted = [sections.get(shot.screen)];
    for (const sheet of sheets) {
      if (sheet.dim || (!sheet.held && sheet.outside)) wanted.push(shade(sheet));
      wanted.push(sections.get(sheet.to));
    }
    wanted.forEach((el, at) => {
      if (lane.children[at] !== el) lane.insertBefore(el, lane.children[at] ?? null);
    });
    [...lane.children].slice(wanted.length).forEach((el) => {
      if (el.matches('section')) attic.append(el);
      else el.remove();
    });
    fit(shot);
    follow(shot);
    showValues();
    scrollAll(shot);
    for (const sheet of sheets) {
      const section = sections.get(sheet.to);
      const [left, top] = placeOf(sheet);
      Object.assign(section.style, { left: px(left), top: px(top) });
    }
    const usable = liveFrames();
    for (const section of lane.querySelectorAll('section')) {
      const live = usable.includes(section.dataset.screen);
      section.ariaHidden = live ? null : 'true';
      for (const el of all(section, '[role=button],.ink-field,a[href]')) el.tabIndex = live ? 0 : -1;
    }
    busy -= 1;
  }

  function shade(sheet) {
    if (!shades.has(sheet.to)) shades.set(sheet.to, make('ink-shade'));
    const el = shades.get(sheet.to);
    el.style.background = sheet.dim ? '#00000066' : '';
    el.style.pointerEvents = sheet.held ? 'none' : '';
    return el;
  }

  /** Scales the screen down to the window. One that scrolls only has to fit its width. */
  function fit({ screen, room: [across, down] }) {
    const { width, height, scroll, fold } = screens.get(screen);
    const cut = scroll === 'vertical' || scroll === 'both';
    const ratio = Math.max(Math.min(1, across / width, cut ? 1 : down / height), 0.01);
    const seen = cut ? Math.min(height, fold ?? height, Math.round(down / ratio)) : height;
    now.ratio = ratio;
    now.size = [width, seen];
    const middle = (all, own) => px(Math.max(0, (all - own * ratio) / 2));
    Object.assign(lane.style, {
      width: px(width),
      height: px(seen),
      left: middle(across, width),
      top: middle(down, seen),
      transform: ratio === 1 ? 'none' : `scale(${ratio})`,
    });
    for (const frame of now.frames) {
      const { width, height } = screens.get(frame);
      const { style } = sections.get(frame);
      Object.assign(style, { width: px(width), height: px(height) });
      if (frame === screen) Object.assign(style, { left: '0', top: '0' });
    }
  }

  function scrollAll(shot) {
    const wanted = new Map(shot.scroll);
    const high = now.size[1];
    for (const frame of now.frames) {
      const { width, height } = screens.get(frame);
      const section = sections.get(frame);
      const root = find(frame);
      const known = ports.some(({ el }) => el === root);
      const cut = height > high && !known;
      if (cut && !ports.some(({ el }) => el === section)) {
        const own = { el: section, scroller: section, axes: 'vertical', size: [width, height], fixed: [], range: [0, 0] };
        section.addEventListener('scroll', () => scrolled(own), { passive: true });
        ports.push(own);
      }
      if (cut) section.style.height = px(high);
      section.style.overflow = cut ? 'hidden auto' : 'visible';
    }
    for (const own of ports) {
      const { el, axes, scroller, size } = own;
      if (!lane.contains(el) || !isShown(el)) continue;
      const path = portPath(own);
      const seen = [size[0], now.frames.includes(path) ? Math.min(size[1], high) : size[1]];
      if (scroller !== el) {
        Object.assign(scroller.style, { bottom: 'auto', height: px(seen[1]) });
        // What the window cuts off can always be seen in full.
        if (axes === 'horizontal') scroller.style.overflowY = seen[1] < size[1] ? 'auto' : 'hidden';
      }
      own.range = [
        axes === 'vertical' ? 0 : Math.max(scroller.scrollWidth - seen[0], 0),
        axes === 'horizontal' && seen[1] === size[1] ? 0 : Math.max(scroller.scrollHeight - seen[1], 0),
      ];
      for (const { child, at, size: part } of own.fixed) {
        const by = [0, 1].map((axis) => {
          if (own.range[axis] === 0) return 0;
          // It keeps its distance to the edge it is drawn closer to.
          const far = at[axis] + part[axis] / 2 > size[axis] / 2;
          const to = far ? seen[axis] - (size[axis] - at[axis]) : at[axis];
          return clamp(to, 0, Math.max(seen[axis] - part[axis], 0)) - at[axis];
        });
        child.style.translate = by.map(px).join(' ');
      }
      const [left, top] = wanted.get(path) ?? [0, 0];
      if (Math.abs(scroller.scrollLeft - left) > 1) scroller.scrollLeft = left;
      if (Math.abs(scroller.scrollTop - top) > 1) scroller.scrollTop = top;
    }
  }

  const portPath = ({ el }) => el.dataset.screen ?? pathOf(el);

  /** Where something is in units of the screen. */
  function bounds(el) {
    const [own, origin] = [el, lane].map((part) => part.getBoundingClientRect());
    const from = [(own.left - origin.left) / now.ratio, (own.top - origin.top) / now.ratio];
    return { from, to: [from[0] + own.width / now.ratio, from[1] + own.height / now.ratio] };
  }

  function placeOf({ to, place, opener }) {
    const { width, height } = screens.get(to);
    const own = [width, height];
    const room = [0, 1].map((axis) => now.size[axis] - own[axis]);
    const middle = room.map((room) => room / 2);
    let at = middle;
    if (typeof place === 'string') {
      const pick = (axis, low, high) => (place.includes(low) ? 0 : place.includes(high) ? room[axis] : middle[axis]);
      at = [pick(0, 'left', 'right'), pick(1, 'top', 'bottom')];
    } else if (place?.beside && find(opener)) {
      const { side = 'bottom', align = 'start', gap = 4 } = place.beside;
      const area = bounds(find(opener));
      const axis = SIDES[side][0] ? 0 : 1;
      const free = (after) => (after ? now.size[axis] - area.to[axis] : area.from[axis]) - gap - own[axis];
      let after = SIDES[side][axis] > 0;
      if (free(after) < 0 && free(!after) > free(after)) after = !after;
      const across = 1 - axis;
      at = [];
      at[axis] = after ? area.to[axis] + gap : area.from[axis] - gap - own[axis];
      at[across] = {
        start: area.from[across],
        center: (area.from[across] + area.to[across] - own[across]) / 2,
        end: area.to[across] - own[across],
      }[align];
    }
    return at.map((at, axis) => clamp(at, 0, Math.max(room[axis], 0)));
  }

  // ---- What the pointer reaches. Points are in the window, so they stay when the screen scrolls.

  function under(frame, [x, y]) {
    const section = sections.get(frame);
    return document.elementsFromPoint(x, y)
      .filter((el) => section.contains(el) && !el.closest('.ink-field'));
  }

  /** Whether an element hides what is behind it. Text and what paints nothing do not. */
  function stops(el, [x, y]) {
    if (el.closest('[data-through]')) return false;
    for (let next = el; next && next !== lane; next = next.parentElement) {
      if (next.style.opacity === '0') return false;
    }
    if (el instanceof SVGElement) return el.tagName !== 'svg';
    const { backgroundColor, backgroundImage } = getComputedStyle(el);
    if (backgroundImage !== 'none' || !/^transparent$|,\s*0\)$|\/\s*0\)$/.test(backgroundColor)) return true;
    // A border lets the pointer through, so only its line counts here.
    return [...el.children].some((line) => {
      if (line.dataset?.id || !line.style.borderStyle) return false;
      const area = line.getBoundingClientRect();
      const { borderTopWidth, borderRightWidth, borderBottomWidth, borderLeftWidth } = getComputedStyle(line);
      const wide = (width) => parseFloat(width) * now.ratio;
      const isOver = x >= area.left && x <= area.right && y >= area.top && y <= area.bottom;
      return isOver && (x < area.left + wide(borderLeftWidth) || x > area.right - wide(borderRightWidth)
        || y < area.top + wide(borderTopWidth) || y > area.bottom - wide(borderBottomWidth));
    });
  }

  /** The web address of a text, which its whole layer opens unless a click does something else. */
  function addressOf(el) {
    const link = el.matches('a[href]') ? el : el.querySelector(':scope>a[href],:scope>div:not([data-id])>a[href]');
    const text = link?.parentElement.parentElement;
    return link && !(text.dataset.id !== undefined && acts(text, 'click')) ? link : null;
  }

  /** The first layer with one of these triggers from front to back, itself or around what is hit. */
  function target(frame, at, triggers) {
    let waiting = null;
    for (const el of under(frame, at)) {
      const direct = el.dataset?.id !== undefined && actsOn(el, triggers);
      const link = !direct && triggers.includes('click') && addressOf(el);
      if (link) return { link };
      const layer = [...around(el)].find((layer) => actsOn(layer, triggers));
      const stopped = direct || stops(el, at);
      if (waiting) {
        if (layer && layer !== waiting && waiting.contains(layer)) return { layer };
        if (stopped) break;
      } else if (layer) {
        if (stopped) return { layer };
        waiting = layer;
      } else if (stopped) {
        return {};
      }
    }
    return waiting ? { layer: waiting } : {};
  }

  /** The layers with one of these triggers under a point in a picture, from the outside in. */
  function reached(shot, at, triggers) {
    if (!at) return [];
    show(shot);
    const { on } = ground(shot, at);
    const { layer } = on ? target(on, at, triggers) : {};
    if (!layer) return [];
    return [...around(layer)].filter((el) => actsOn(el, triggers)).map(pathOf).reverse();
  }

  function clicked(shot, at) {
    show(shot);
    const { on } = ground(shot, at);
    const { layer, link } = on ? target(on, at, ['click']) : {};
    return link ? `\0${anchors.indexOf(link)}` : layer && pathOf(layer);
  }

  function isOn(frame, at) {
    return under(frame, at).some((el) => stops(el, at) || el.dataset.scroll || addressOf(el)
      || (el.dataset.id !== undefined && (Object.keys(own(el).does).length > 0 || actsOn(el, ['hover', 'press']))));
  }

  /** The frame a point is on, or how many frames a click there closes. */
  function ground(shot, at) {
    show(shot);
    let closing = 0;
    for (const sheet of shot.sheets.toReversed()) {
      if (isOn(sheet.to, at)) return closing ? { outside: closing } : { on: sheet.to };
      if (sheet.held) continue;
      if (sheet.outside) closing += 1;
      else if (sheet.dim) return { outside: closing };
    }
    return closing ? { outside: closing } : { on: shot.screen };
  }

  /** The frames that nothing on top keeps from being used, from the top down. */
  function liveFrames() {
    const open = [];
    for (const sheet of now.shot.sheets.toReversed()) {
      if (sheet.held) continue;
      open.push(sheet.to);
      if (sheet.outside || sheet.dim) return open;
    }
    return [...open, now.shot.screen];
  }

  function front(trigger) {
    const open = liveFrames();
    const el = all(lane, '[data-id]').findLast((el) => acts(el, trigger) && isShown(el) && open.includes(frameOf(el)));
    return el && pathOf(el);
  }

  /** Whether only what a layer itself shows differs between two pictures. */
  function turned(before, after, layer) {
    const same = ['scroll', 'values', 'room'];
    if (same.some((name) => JSON.stringify(before[name]) !== JSON.stringify(after[name]))) return false;
    show(before);
    const own = find(layer);
    const near = (path) => {
      const other = find(path);
      return isNear(layer, path) || Boolean(own && other && (own.contains(other) || other.contains(own)));
    };
    const pick = (shot, wanted) => JSON.stringify([
      shot.looks.filter(([path]) => near(path) === wanted),
      shot.states.filter((state) => near(JSON.parse(state)[0]) === wanted),
      shot.sheets.filter(({ opener }) => isNear(layer, opener) === wanted),
    ]);
    return pick(before, true) !== pick(after, true) && pick(before, false) === pick(after, false);
  }

  // ---- What events do. A step says what moved, and why nothing more happened.

  const both = (step, next) => ({
    moved: next.moved ? { ...next.moved, from: step.moved?.from ?? next.moved.from } : step.moved,
    shifted: next.shifted ?? step.shifted,
    failed: step.failed || next.failed,
  });
  const FAILED = { failed: true };

  /** Does something in a picture that may be an earlier one. */
  function fire(shot, path, trigger) {
    show(shot);
    const el = find(path);
    const entry = el && own(el).does[trigger];
    if (!entry) return {};
    return Array.isArray(entry.actions) ? run(shot, path, entry.actions) : FAILED;
  }

  function run(shot, path, actions) {
    let step = {};
    for (const action of actions) {
      step = both(step, perform(shot, path, action));
      if (step.failed) break;
    }
    return step;
  }

  function perform(shot, path, action) {
    show(shot);
    const isOpen = (to) => session.sheets.some((sheet) => sheet.to === to);
    switch (action.type) {
      case 'go': return go(action.to, motionOf(action.transition));
      case 'back': return back();
      case 'change': return change(path, action.to, action.transition);
      case 'open': return open(shot, path, action);
      case 'toggle': return isOpen(action.to) ? close(action.to) : open(shot, path, action);
      case 'close': {
        const frame = frameOf(find(path));
        const to = isOpen(frame) ? frame : session.sheets.at(-1)?.to;
        return to === undefined ? FAILED : close(to);
      }
      case 'set': return set(path, action);
      case 'when': {
        const met = pass(action, find(path), session.values);
        return run(shot, path, (met ? action.then : action.otherwise) ?? []);
      }
      default: return FAILED;
    }
  }

  const motionOf = (transition) => ({ kind: 'dissolve', from: 'right', ms: 200, easing: 'ease_out', ...transition });

  function go(to, transition) {
    if (!sections.has(to)) return FAILED;
    session.sheets = [];
    if (to === session.screen) return {};
    session.scroll.delete(to);
    const from = session.screen;
    session.screen = to;
    session.back = [...session.back, { screen: from, left: transition }].slice(-MOST_VISITS);
    lift();
    return { moved: { from, to, transition, reversed: false } };
  }

  function back() {
    while (session.back.length) {
      const { screen, left } = session.back.pop();
      if (screen === session.screen) continue;
      const from = session.screen;
      session.screen = screen;
      session.sheets = [];
      lift();
      return { moved: { from, to: screen, transition: left, reversed: true } };
    }
    return FAILED;
  }

  /** The nearest instance around a layer that can show a component. */
  function variable(path, to) {
    for (const el of around(find(path))) {
      const names = entryOf(el).names;
      if ((names && to in names) || el.inkGroup?.els.some((look) => look.inkComponent === to)) return el;
    }
    return undefined;
  }

  function change(path, to, transition) {
    const el = variable(path, to);
    if (!el) return FAILED;
    const instance = pathOf(el);
    if (lastingOf(el) === to) return {};
    if (transition) eased.set(instance, transition);
    const { tie } = own(el).settings;
    if (tie) {
      const names = entryOf(el).names;
      const on = [true, false].find((on) => tied(names, to, tie, on) === to);
      const answer = on === undefined ? undefined : answerOf(tie, on);
      const found = answer && read(el, answer.name, session.values);
      if (found) session.values.set(found.key, answer.be);
      return {};
    }
    const frame = frameOf(el);
    if (!session.lasting.has(frame)) session.lasting.set(frame, new Map());
    session.lasting.get(frame).set(instance, to);
    // The pointer is still there, so its triggers begin again from the new variant.
    session.hovered = session.hovered.filter(({ layer }) => !isIn(layer, instance));
    return {};
  }

  /** The value to set when someone switches a tied instance by hand, if there is just one answer. */
  function answerOf({ tests }, on) {
    const [test] = tests;
    const { than } = test ?? {};
    const single = tests.length === 1 && test.is === 'equal' && !test.length;
    if (!single || than === undefined || than === null || typeof than === 'object') return undefined;
    if (on) return { name: test.value, be: than };
    return typeof than === 'boolean' ? { name: test.value, be: !than } : undefined;
  }

  function sheetOf(path, { to, place, dismiss, dim, transition }, held) {
    const transitions = motionOf(transition);
    return { to, place: place ?? 'center', outside: dismiss !== 'never', dim: Boolean(dim), transition: transitions, opener: path, held };
  }

  function canOpen(shot, to) {
    show(shot);
    const el = find(to);
    return sections.has(to) && to !== session.screen && (!el || frameOf(el) === to);
  }

  function open(shot, path, overlay) {
    const { to } = overlay;
    if (!canOpen(shot, to)) return FAILED;
    if (overlay.dim) session.focus = null;
    const sheet = sheetOf(path, overlay, false);
    const others = session.sheets.filter((open) => open.to !== to);
    const known = others.length < session.sheets.length;
    session.sheets = [...others, sheet];
    return known ? {} : { shifted: { frame: to, transition: sheet.transition, reversed: false } };
  }

  /** Closes a frame and everything on top of it. */
  function close(frame) {
    const at = session.sheets.findIndex((sheet) => sheet.to === frame);
    if (at < 0) return FAILED;
    const [{ transition }] = session.sheets.splice(at);
    return { shifted: { frame, transition, reversed: true } };
  }

  function set(path, { value, be, add }) {
    const el = find(path);
    const found = read(el, value, session.values);
    if (!found) return FAILED;
    let next = be;
    if (typeof be === 'object' && be !== null) {
      const other = read(el, be.value, session.values);
      if (!other) return FAILED;
      next = other.value;
    } else if (add !== undefined && add !== null) {
      const sum = (number(found.value) ?? 0) + add;
      next = Number.isFinite(sum) ? sum : add;
    } else if (be === undefined || be === null) {
      next = found.value !== true;
    }
    session.values.set(found.key, next);
    return {};
  }

  function typeInto(path, typed) {
    session.rounds = 0;
    show(view);
    const el = find(path);
    const name = el && own(el).settings.input?.value;
    const found = name === undefined ? null : read(el, name, session.values);
    if (!found) return FAILED;
    session.focus = path;
    const next = typeof found.value === 'number' ? number(typed) ?? typed : typed;
    session.values.set(found.key, next);
    return fire(view, path, 'type');
  }

  /** What a layer shows while a trigger lasts. */
  function hold(path, trigger) {
    show(view);
    const { does, settings } = own(find(path));
    const holds = Object.entries(settings.states ?? {})
      .filter(([, state]) => state.on === trigger)
      .map(([name]) => ({ state: [path, name] }));
    for (const action of does[trigger]?.actions ?? []) {
      if (action.type === 'open') {
        if (!canOpen(view, action.to)) break;
        holds.push({ sheet: sheetOf(path, action, true) });
      } else {
        const el = action.type === 'change' && variable(path, action.to);
        if (!el) break;
        holds.push({ variant: { path: pathOf(el), to: action.to }, transition: action.transition });
      }
    }
    easing(holds);
    return holds;
  }

  /** Whether the screen still has what a hold is about. */
  function isThere({ variant, state }) {
    if (variant) return has(variant.path);
    // A variant that shows meanwhile can lack the layer.
    const el = state && find(state[0]);
    return !el || state[1] in (own(el).settings.states ?? {});
  }

  /** Notes how variants come or go that show while a trigger lasts. */
  function easing(holds) {
    for (const { variant, transition } of holds) if (variant && transition) eased.set(variant.path, transition);
  }

  function point(at) {
    session.rounds = 0;
    session.pointer = at;
    return meet();
  }

  /** Looks again at what is under the pointer in a new picture, and starts its delays. */
  function settle() {
    if (session.rounds === MOST_ROUNDS) return FAILED;
    watch();
    const step = meet();
    session.rounds = shoot().key === view.key ? 0 : session.rounds + 1;
    return step;
  }

  /** Runs what the pointer comes onto and goes from, and then what it hovers. */
  function meet() {
    const at = session.pointer;
    const crossing = ['enter', 'leave'];
    const found = reached(view, at, crossing);
    const wasOn = (since, layer) => reached(since, at, crossing).includes(layer);
    const stays = ({ layer, since }) => found.includes(layer) || (turned(since, view, layer) && wasOn(since, layer));
    const kept = session.inside.map((own) => [own, stays(own)]);
    let stay = kept.filter(([, stays]) => stays).map(([own]) => own);
    const gone = kept.filter(([, stays]) => !stays).map(([own]) => own);
    const isKnown = (layer) => stay.some((own) => own.layer === layer);
    const slid = (layer) => stay.some((own) =>
      !found.includes(own.layer) && !isNear(own.layer, layer) && !wasOn(own.since, layer));
    const mayCome = !session.pressed && shoot().key === view.key;
    const waits = mayCome && found.some((layer) => !isKnown(layer) && slid(layer));
    if (waits && shoot(stillOn()).key === view.key) {
      // Another layer hid or moved them, unless coming onto them changed something for good.
      const left = stay.filter(({ layer, since }) => !found.includes(layer) && lastingIn(since) === lastingIn(view));
      stay = stay.filter((own) => !left.includes(own));
      gone.push(...left);
    }
    const come = found.filter((layer) => mayCome && !isKnown(layer) && !slid(layer));
    session.inside = stay;
    let step = {};
    const { screen } = session;
    for (const { layer, since } of gone.reverse()) {
      show(view);
      step = both(step, fire(has(layer) ? view : since, layer, 'leave'));
      if (session.screen !== screen) return step;
    }
    for (const layer of come) {
      session.inside.push({ layer, since: view });
      step = both(step, fire(view, layer, 'enter'));
      if (session.screen !== screen) return step;
    }
    return both(step, hover(waits));
  }

  /** The variants that a layer and the instances around it rest at now, by path. */
  function restsAround(layer) {
    show(view);
    const el = find(layer);
    return new Map(el ? [...around(el)].map((el) => [pathOf(el), lastingOf(el)]) : []);
  }

  /** Whether values gave an instance around a layer another variant since the pointer came. */
  function switched({ layer, since, rests }) {
    return JSON.stringify(since.values) !== JSON.stringify(view.values)
      && [...restsAround(layer)].some(([path, rest]) => rest !== rests.get(path));
  }

  /** The variants and frames of a picture that stay when the pointer goes. */
  function lastingIn({ looks, sheets }) {
    return JSON.stringify([
      looks.filter(([, { lasting }]) => lasting).map(([path, { lasting }]) => [path, lasting]),
      sheets.filter((sheet) => !sheet.held),
    ]);
  }

  /** What is hovered and opened what the pointer is on, and what is around that. With `gap` also when it is on the way there. */
  function openers(gap) {
    const at = session.pointer;
    if (!at) return [];
    const { on } = ground(view, at);
    const isOn = ({ sheet }) => sheet
      && ((on !== undefined && cameFrom(on, sheet.to)) || (gap && isBetween(sheet, at)));
    const own = session.hovered.filter(({ holds }) => holds.some(isOn));
    return session.hovered.filter(({ layer }) => own.some(({ rests }) => rests.has(layer)));
  }

  /** What is hovered and still has the pointer on it, or on what it opened. */
  function stillOn() {
    const found = reached(view, session.pointer, ['hover']);
    const opened = openers(true);
    return session.hovered.filter((own) => found.includes(own.layer) || opened.includes(own));
  }

  /** Layers that moved under the pointer only because a hovered one moved away. That one would come back once they take over, and so on. */
  function slidIn(found) {
    const opened = openers(false);
    const before = session.hovered
      .filter((own) => !found.includes(own.layer) && !opened.includes(own))
      .map(({ layer, since }) => [layer, reached(since, session.pointer, ['hover'])]);
    return found.filter((layer) => !session.hovered.some((own) => own.layer === layer)
      && before.some(([gone, under]) => !isNear(gone, layer) && !under.includes(layer)));
  }

  /** Ends the hover of layers that the pointer would not be on without what they show themselves, because a layer around them hid or moved them. */
  function letGo() {
    const near = stillOn();
    const away = session.hovered.filter((own) => !near.includes(own));
    const rest = shoot(near);
    if (away.every(({ since }) => since.key === rest.key)) return;
    const found = reached(rest, session.pointer, ['hover']);
    const gone = away.filter(({ layer }) => !found.includes(layer));
    session.hovered = session.hovered.filter((own) => !gone.includes(own));
    for (const own of away) own.since = rest;
    easing(gone.flatMap(({ holds }) => holds));
  }

  /** `waits` says that a layer the pointer came onto waits for others to let go. */
  function hover(waits) {
    const at = session.pointer;
    const on = (shot) => reached(shot, at, ['hover']);
    const found = on(view);
    // Someone can move onto what their pointer opened.
    const opened = openers(true);
    // In another variant it begins again, because it can do something else now.
    const known = session.hovered.filter((own) => !switched(own));
    session.hovered = known.filter((own) => {
      const { layer, since, holds } = own;
      show(view);
      return holds.every(isThere)
        && (found.includes(layer) || opened.includes(own) || (turned(since, view, layer) && on(since).includes(layer)));
    });
    easing(known.filter((own) => !session.hovered.includes(own)).flatMap((own) => own.holds));
    // What ended can still show and push others around, so the next ones begin without it.
    if (session.pressed || shoot().key !== view.key) return {};
    if (waits || slidIn(found).length) {
      letGo();
      if (shoot().key !== view.key) return {};
    }
    const slid = slidIn(found);
    for (const layer of found) {
      if (slid.includes(layer) || session.hovered.some((own) => own.layer === layer)) continue;
      session.hovered.push({ layer, since: view, rests: restsAround(layer), holds: hold(layer, 'hover') });
    }
    return {};
  }

  /** Whether a frame on top was opened from another one, or from one that was, or is it. */
  function cameFrom(frame, other) {
    show(view);
    let next = frame;
    for (let turn = 0; next && turn <= view.sheets.length; turn += 1) {
      if (next === other) return true;
      const opener = view.sheets.find((sheet) => sheet.to === next)?.opener;
      const el = opener && find(opener);
      const from = el && frameOf(el);
      next = from === next ? undefined : from;
    }
    return false;
  }

  /** Whether a point is in the gap between a frame and the layer it opened next to. */
  function isBetween({ to, place }, [x, y]) {
    show(view);
    if (!place?.beside || !lane.contains(sections.get(to))) return false;
    const grow = (clamp(place.beside.gap ?? 4, 0, 40) + 1) * now.ratio;
    const area = sections.get(to).getBoundingClientRect();
    return x >= area.left - grow && x <= area.right + grow && y >= area.top - grow && y <= area.bottom + grow;
  }

  function press(at, inField) {
    session.pressed = null;
    session.pointer = at;
    if (!inField) session.focus = null;
    const { on, outside } = ground(view, at);
    if (on === undefined) {
      // The click is used up, so a menu button closes its menu instead of opening it again.
      const gone = session.sheets.filter((sheet) => sheet.outside).slice(-outside || Infinity);
      if (!gone.length) return {};
      session.sheets = session.sheets.filter((sheet) => !gone.includes(sheet));
      return { shifted: { frame: gone[0].to, transition: gone[0].transition, reversed: true } };
    }
    const click = clicked(view, at);
    const layers = reached(view, at, ['press']);
    if (click === undefined && !layers.length) return FAILED;
    session.pressed = { click, layers, since: view, holds: layers.flatMap((layer) => hold(layer, 'press')) };
    return {};
  }

  /** Lets go of what is pressed. That clicks it when the pointer is still there. */
  function release(at) {
    const { pressed, screen } = session;
    if (!pressed) return FAILED;
    session.pressed = null;
    easing(pressed.holds);
    const { click, layers, since } = pressed;
    const step = point(at);
    if (session.screen !== screen) return step;
    const here = clicked(view, at);
    const layer = click ?? (layers.includes(here) ? here : undefined);
    if (layer === undefined) return step;
    // While it is held, a layer can move away from the pointer by itself.
    if (here !== layer && !(turned(since, view, layer) && clicked(since, at) === layer)) return step;
    if (layer.startsWith('\0')) {
      window.open(anchors[+layer.slice(1)].href, '_blank', 'noopener,noreferrer');
      return step;
    }
    show(view);
    return both({ ...step, failed: false }, clickOn(has(layer) ? view : since, layer));
  }

  function clickOn(shot, layer) {
    show(shot);
    if (own(find(layer)).settings.input) session.focus = layer;
    return fire(shot, layer, 'click');
  }

  /** Where someone types gets a key first, then what is under the pointer, then what is in front. */
  function key(name) {
    session.rounds = 0;
    const trigger = `key:${name}`;
    const hovered = reached(view, session.pointer, [trigger]).at(-1);
    show(view);
    const field = session.focus && find(session.focus);
    const typing = field && liveFrames().includes(frameOf(field))
      ? [...around(field)].filter((el) => acts(el, trigger)).map(pathOf)[0]
      : undefined;
    const layer = typing ?? hovered ?? front(trigger);
    return layer === undefined ? FAILED : fire(view, layer, trigger);
  }

  // ---- Delays

  function watch() {
    show(view);
    const timers = new Map();
    for (const el of all(lane, '[data-id]')) {
      const entry = own(el).does.delay;
      if (!Array.isArray(entry?.actions) || !isShown(el)) continue;
      // What is held for a moment doesn't start it again, and a lasting change does.
      const id = JSON.stringify([pathOf(el), ...[...around(el)].map(lastingOf).filter(Boolean)]);
      timers.set(id, session.timers.get(id) ?? { path: pathOf(el), left: Math.max(entry.after_ms ?? 0, SHORTEST_DELAY) });
    }
    // Of two that end together, the first by name runs first.
    session.timers = new Map(sorted(timers));
  }

  let passed = performance.now();
  let alarm = 0;

  const due = () => Math.min(...[...session.timers.values()].filter((timer) => !timer.over).map((timer) => timer.left));

  function wait() {
    const time = performance.now();
    let left = Math.min(time - passed, Math.max(due(), 0) + MOST_LATE);
    passed = time;
    while (!running && due() <= left) {
      const ms = due();
      act(() => {
        session.rounds = 0;
        const timers = [...session.timers.values()].filter((timer) => !timer.over);
        timers.forEach((timer) => { timer.left -= ms; });
        const ended = timers.find((timer) => timer.left <= 0);
        ended.over = true;
        return fire(view, ended.path, 'delay');
      });
      left -= ms;
    }
    if (!running) for (const timer of session.timers.values()) timer.left -= left;
    plan();
  }

  function plan() {
    clearTimeout(alarm);
    if (!running && Number.isFinite(due())) alarm = setTimeout(wait, Math.max(due(), 0));
  }

  // ---- Moving from one picture to the next

  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  let pending = null;
  /** How variants change that someone changed since then, by path. */
  const eased = new Map();
  let running = null;
  /** The element each layer with several looks showed when the last event was over. */
  let painted = new Map();

  const plays = ({ kind, ms }) => !calm.matches && kind !== 'instant' && ms > 0;

  /** A copy of what shows, which stays as it is while the page changes. */
  function ghost(el) {
    const copy = el.cloneNode(true);
    copy.classList.add('ink-ghost');
    copy.inert = true;
    copy.setAttribute('aria-hidden', 'true');
    copy.removeAttribute('data-off');
    for (const part of [copy, ...all(copy, '*')]) {
      for (const name of ['data-id', 'data-text', 'role']) part.removeAttribute(name);
    }
    const scrolls = [el, ...all(el, '*')].map(({ scrollLeft, scrollTop }) => [scrollLeft, scrollTop]);
    // Scrolling has to wait until the copy is on the page.
    copy.inkPlace = () => [copy, ...all(copy, '*')].forEach((part, at) => {
      if (scrolls[at].some(Boolean)) part.scrollTo(...scrolls[at]);
    });
    return copy;
  }

  /** Keeps what has to move out of the way while it still shows. */
  function prepare(step, from) {
    if (step.moved) {
      const { transition, reversed } = step.moved;
      show(from);
      const copy = pending?.copy ?? (plays(transition) ? ghost(lane) : null);
      pending = { move: { transition, reversed }, copy };
    } else if (step.shifted && !pending?.move) {
      const { frame, transition, reversed } = step.shifted;
      const copies = [];
      if (reversed && plays(transition)) {
        show(from);
        const section = sections.get(frame);
        const before = section.previousElementSibling;
        for (let el = before?.matches('.ink-shade') ? before : section; el; el = el.nextElementSibling) {
          copies.push(ghost(el));
        }
      }
      pending = { ...pending, shift: { frame, transition, reversed }, copies };
    }
  }

  // Both screens use the same wave in stage coordinates, even at different scales.
  function inkFrames(box, [x, y], front, outside = false) {
    const depth = x ? stage.clientWidth : stage.clientHeight;
    const span = x ? stage.clientHeight : stage.clientWidth;
    const point = (u, distance) => {
      const d = x + y > 0 ? depth - distance : distance;
      const left = (x ? d : span * u) - box.left;
      const top = (x ? span * u : d) - box.top;
      return `${100 * left / Math.max(1, box.width)}% ${100 * top / Math.max(1, box.height)}%`;
    };
    const edge = outside ? depth : 0;
    return Array.from({ length: 41 }, (_, index) => {
      const t = index / 40;
      const part = front ? Math.min(1, t * 1.28) : Math.max(0, (t - 0.19) / 0.81);
      const along = depth * part * part * (3 - 2 * part);
      const amplitude = Math.min(38, depth * 0.05) * Math.sin(Math.PI * part);
      const phase = front ? t : t + 2;
      const points = [point(0, edge)];
      for (let i = 0; i <= 24; i++) {
        const u = i / 24;
        const wave = 0.6 * Math.sin(7 * u + 6 * phase) + 0.4 * Math.sin(13 * u - 9 * phase);
        points.push(point(u, along + amplitude * wave));
      }
      points.push(point(1, edge));
      return { clipPath: `polygon(${points.join(',')})` };
    });
  }

  function begin() {
    const { move, copy, copies = [], shift } = pending ?? {};
    pending = null;
    ease(Boolean(move));
    const { transition, reversed } = move ?? shift ?? {};
    if (!transition || !plays(transition)) return;
    const { kind, ms, from } = transition;
    const animations = [];
    const animate = (el, frames) => animations.push(el.animate(reversed ? frames.reverse() : frames, {
      duration: ms, easing: CURVES[transition.easing] ?? CURVES.ease_out, fill: 'both',
    }));
    const [x, y] = SIDES[from] ?? SIDES.right;
    const fade = [{ opacity: 0 }, { opacity: 1 }];
    let ghosts = copies;
    if (move) {
      if (!copy) return;
      ghosts = [copy];
      if (reversed) lane.after(copy);
      else lane.before(copy);
      const [lower, upper] = reversed ? [lane, copy] : [copy, lane];
      const moved = (el, by) => {
        const scale = el.style.transform;
        return { transform: `translate(${by * x * stage.clientWidth}px,${by * y * stage.clientHeight}px) ${scale === 'none' ? '' : scale}` };
      };
      if (kind === 'ink') {
        const band = make('ink-ghost');
        Object.assign(band.style, {
          position: 'absolute', inset: '0',
          background: 'linear-gradient(to bottom right,#0016a0,#0a2bff 62%,#2f6bff)',
        });
        const clip = make('ink-ghost');
        Object.assign(clip.style, { position: 'absolute', inset: '0' });
        clip.append(band);
        upper.before(clip);
        ghosts.push(clip);
        const rect = stage.getBoundingClientRect();
        animate(lower, inkFrames(lower.getBoundingClientRect(), [x, y], true, true));
        animate(clip, inkFrames(rect, [x, y], true));
        animate(band, inkFrames(rect, [x, y], false, true));
        animate(upper, inkFrames(upper.getBoundingClientRect(), [x, y], false));
      } else if (kind === 'push' || kind === 'slide') animate(upper, [moved(upper, 1), moved(upper, 0)]);
      else animate(upper, fade);
      if (kind === 'push') animate(lower, [moved(lower, 0), moved(lower, -1)]);
    } else {
      lane.append(...copies);
      const section = sections.get(shift.frame);
      const before = section.previousElementSibling;
      const parts = reversed ? copies : [before?.matches('.ink-shade') ? before : null, section].filter(Boolean);
      for (const part of parts) {
        const slides = kind === 'slide' && part.matches('section');
        const away = { transform: `translate(${x * now.size[0]}px,${y * now.size[1]}px)` };
        animate(part, slides ? [away, { transform: 'none' }] : fade);
      }
    }
    ghosts.forEach((part) => part.inkPlace?.());
    const mine = { animations, ghosts, navigating: Boolean(move) };
    running = mine;
    Promise.all(animations.map((animation) => animation.finished)).then(() => {
      if (running === mine) land();
    }, () => {});
  }

  /** Fades layers that show another look with a transition of their own. */
  function ease(moved) {
    const before = painted;
    painted = new Map();
    for (const own of groups) {
      const el = own.els.find((el) => !el.hasAttribute('data-off'));
      if (!lane.contains(el) || !isShown(el)) continue;
      painted.set(own, el);
      const last = before.get(own);
      if (moved || !last || last === el) continue;
      const states = entryOf(el).prototype?.states ?? {};
      const [was, is] = [last, el].map(({ inkState }) => states[inkState.split('|').at(-1)]);
      const chosen = eased.get(pathOf(el)) ?? (last.inkState === el.inkState ? null : (is ?? was)?.transition);
      const transition = chosen && motionOf(chosen);
      if (!transition || !plays(transition)) continue;
      const copy = ghost(last);
      el.before(copy);
      copy.inkPlace();
      const timing = { duration: transition.ms, easing: CURVES[transition.easing] ?? CURVES.ease_out, fill: 'backwards' };
      el.animate([{ opacity: 0 }, { opacity: getComputedStyle(el).opacity }], timing);
      const fading = copy.animate([{ opacity: getComputedStyle(copy).opacity }, { opacity: 0 }], { ...timing, fill: 'both' });
      fading.finished.finally(() => copy.remove());
    }
    eased.clear();
  }

  /** Ends a transition at once. */
  function finish() {
    if (!running) return;
    const { animations, ghosts } = running;
    running = null;
    animations.forEach((animation) => animation.cancel());
    ghosts.forEach((part) => part.remove());
    passed = performance.now();
  }

  /** The screen is there, and the pointer meets what is under it now. */
  function land() {
    finish();
    act(() => point(pointer));
  }

  // ---- Events

  /** The place of the pointer, which a new screen meets when it has arrived. */
  let pointer = null;

  function settleAll() {
    for (let shot = shoot(); view?.key !== shot.key; shot = shoot()) {
      view = shot;
      show(view);
      prepare(settle(), view);
    }
    show(view);
  }

  function act(event) {
    finish();
    settleAll();
    const from = view;
    prepare(event(), from);
    settleAll();
    const arrives = pending?.move;
    begin();
    keepFocus();
    stage.style.cursor = !running && pointer && (clicked(view, pointer) ?? reached(view, pointer, ['press'])[0]) !== undefined ? 'pointer' : '';
    if (arrives && !running) meetSoon();
    plan();
  }

  /** Puts the text cursor in the layer that takes typing, whatever that looks like now. */
  function keepFocus() {
    const el = session.focus === null ? undefined : find(session.focus);
    const field = el && isShown(el) ? fields.get(textIn(el)) : undefined;
    const active = document.activeElement;
    if (!field) session.focus = null;
    if (field === active) return;
    busy += 1;
    if (field) {
      const same = active?.inkLayer?.dataset.id === el.dataset.id;
      const range = same ? [active.selectionStart, active.selectionEnd] : [field.value.length, field.value.length];
      field.focus({ preventScroll: true });
      field.setSelectionRange(...range);
    } else if (active?.matches?.('.ink-field') || (lane.contains(active) && !isShown(active))) {
      active.blur();
    }
    busy -= 1;
  }

  /** Runs an event once the time until it has passed, so delays end in the right order. */
  function meanwhile(event) {
    wait();
    act(event);
  }

  let meeting = 0;

  /** Lets the pointer meet what is under it now. Screens can send each other on without an end, so this waits a frame. */
  function meetSoon() {
    cancelAnimationFrame(meeting);
    meeting = requestAnimationFrame(() => {
      if (!running) meanwhile(() => point(pointer));
    });
  }

  function scrolled(own) {
    if (busy || !lane.contains(own.el)) return;
    const { scroller } = own;
    const path = portPath(own);
    const frame = frameOf(own.el);
    const to = [scroller.scrollLeft, scroller.scrollTop];
    const known = session.scroll.get(frame)?.get(path) ?? [0, 0];
    if (isOff(own.el) || to.every((at, axis) => Math.abs(at - known[axis]) <= 1)) return;
    if (!session.scroll.has(frame)) session.scroll.set(frame, new Map());
    session.scroll.get(frame).set(path, to);
    meetSoon();
  }

  function keyName(event) {
    if (event.key === ' ') return event.shiftKey ? undefined : 'Space';
    if (KEYS.includes(event.key)) return event.shiftKey ? undefined : event.key;
    return [...event.key].length === 1 ? event.key.toLowerCase() : undefined;
  }

  /** Gives a key to the design. True when it does something with it. */
  function playKey(name) {
    show(view);
    if (name === undefined || front(`key:${name}`) === undefined) return false;
    if (!running) meanwhile(() => key(name));
    return true;
  }

  /** Closes the frame on top if a click outside would. */
  function closeTop() {
    const top = session.sheets.at(-1);
    return top?.outside ? close(top.to) : FAILED;
  }

  function dismiss() {
    if (!session.sheets.at(-1)?.outside) return false;
    finish();
    meanwhile(closeTop);
    return true;
  }

  function activate(el) {
    finish();
    meanwhile(() => {
      if (!lane.contains(el) || !isShown(el)) return FAILED;
      // One behind a frame on top can still have the focus.
      return liveFrames().includes(frameOf(el)) ? clickOn(view, pathOf(el)) : closeTop();
    });
  }

  function keyDown(event) {
    if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
    const active = document.activeElement;
    const used = () => event.preventDefault();
    const name = keyName(event);
    if (active?.matches?.('.ink-field')) {
      if (name === 'Escape') {
        session.focus = null;
        active.blur();
        used();
      } else if (name === 'Enter' && playKey(name)) {
        used();
      }
      return;
    }
    const button = active && lane.contains(active) && (active.matches('[role=button]') || active.matches('a[href]')) ? active : null;
    if (button && (name === 'Enter' || name === 'Space')) {
      if (button.matches('a[href]')) return;
      used();
      if (!event.repeat) activate(button);
    } else if (playKey(name) || (name === 'Escape' && dismiss()) || scrollBy(name)) {
      used();
    }
  }

  /** What scrolls around an element, from the inside out. */
  function portsAt(el) {
    const around = [];
    for (let next = el; next && next !== lane; next = next.parentElement) {
      around.push(...ports.filter((own) => own.el === next));
    }
    return around;
  }

  /** Keys that nothing uses scroll the frame in front. */
  function scrollBy(name) {
    const root = find(liveFrames()[0]);
    const own = root && portsAt(root)[0];
    if (!own?.range[1]) return false;
    const page = own.scroller.clientHeight * 0.9;
    const by = { ArrowUp: -40, ArrowDown: 40, PageUp: -page, PageDown: page, Space: page, Home: -Infinity, End: Infinity }[name];
    if (by === undefined) return false;
    own.scroller.scrollTop = clamp(own.scroller.scrollTop + by, 0, own.range[1]);
    return true;
  }

  function wheel(event) {
    if (event.ctrlKey) return;
    const at = [event.clientX, event.clientY];
    show(view);
    const { on } = ground(view, at);
    const isPort = (el) => ports.some(({ scroller }) => scroller === el);
    const hit = on && under(on, at).find((el) => isPort(el) || stops(el, at));
    const near = hit ? portsAt(hit) : [];
    const move = (own, by) => {
      const { scroller, range } = own;
      const to = clamp(scroller[by[1]] + by[0], 0, range[by[2]]);
      if (to === scroller[by[1]]) return false;
      scroller[by[1]] = to;
      return true;
    };
    const unit = [1, 16, now.size[1]][event.deltaMode];
    const down = event.deltaY * unit / now.ratio;
    // The browser scrolls the rest by itself, but not from a layer that stays in place.
    if (event.target.closest?.('.ink-pinned')) {
      if (near.some((own) => move(own, [down, 'scrollTop', 1]))) return;
    }
    const sideways = near.find((own) => own.range[0] > 0);
    if (sideways && !event.deltaX && !event.shiftKey && !near.some((own) => own.range[1] > 0)) {
      if (move(sideways, [down, 'scrollLeft', 0])) event.preventDefault();
    }
  }

  function listen() {
    const at = (event) => [event.clientX, event.clientY];
    const inField = (event) => event.target.matches?.('.ink-field') ?? false;
    let released = 0;
    stage.addEventListener('pointerdown', (event) => {
      if (!event.isPrimary || event.button !== 0) return;
      pointer = at(event);
      if (running?.navigating) return;
      finish();
      meanwhile(() => point(pointer));
      if (!running) act(() => press(pointer, inField(event)));
    });
    window.addEventListener('pointermove', (event) => {
      if (!event.isPrimary) return;
      pointer = at(event);
      // The browser can keep the end of a press to itself, as when it opens a menu.
      if (!(event.buttons & 1)) session.pressed = null;
      if (!running) meanwhile(() => point(pointer));
    });
    window.addEventListener('pointerup', (event) => {
      if (!event.isPrimary || event.button !== 0) return;
      released = event.timeStamp;
      pointer = at(event);
      if (session.pressed) meanwhile(() => release(pointer));
      if (event.pointerType === 'touch') leave();
    });
    const leave = () => {
      pointer = null;
      if (!running) meanwhile(() => point(null));
    };
    window.addEventListener('pointercancel', () => {
      session.pressed = null;
      leave();
    });
    document.documentElement.addEventListener('pointerleave', (event) => {
      if (event.pointerType !== 'touch') leave();
    });
    // Without this a press would move the focus or start to drag a picture.
    stage.addEventListener('mousedown', (event) => { if (!inField(event)) event.preventDefault(); });
    stage.addEventListener('dragstart', (event) => event.preventDefault());
    stage.addEventListener('click', (event) => {
      const pressed = event.timeStamp - released < 700 && event.detail > 0;
      const link = event.target.closest?.('a[href]');
      if (link && pressed) event.preventDefault();
      // Screen readers click without a pointer.
      const button = event.target.closest?.('[role=button]');
      if (event.detail === 0 && !link && button) activate(button);
    });
    stage.addEventListener('wheel', wheel, { passive: false });
    window.addEventListener('keydown', keyDown);
    window.addEventListener('resize', () => {
      finish();
      meanwhile(() => point(pointer));
    });
  }

  setUp();
  restart();
  meanwhile(() => ({}));
  listen();
})();
