// Runs in an isolated world of the page, so scripts on the page cannot see or change it.
globalThis.ink ??= (() => {
  const refs = new Map();
  const names = new WeakMap();
  let next = 1;

  const refOf = (el) => {
    if (!names.has(el)) {
      const ref = `e${next++}`;
      names.set(el, ref);
      refs.set(ref, new WeakRef(el));
    }
    return names.get(el);
  };

  const find = (target) => {
    if (/^e\d+$/.test(target)) {
      const el = refs.get(target)?.deref();
      if (!el?.isConnected) throw new Error(`${target} is no longer on the page; call web_inspect again`);
      return el;
    }
    let el;
    try {
      el = document.querySelector(target);
    } catch {
      throw new Error(`'${target}' is not an element ref or a valid CSS selector`);
    }
    if (!el) throw new Error(`nothing on the page matches '${target}'`);
    return el;
  };

  const squeeze = (text, limit) => {
    text = (text ?? "").replace(/\s+/g, " ").trim();
    return text.length > limit ? `${text.slice(0, limit - 1)}…` : text;
  };

  const place = (el) => {
    const r = el.getBoundingClientRect();
    return { x: r.left + scrollX, y: r.top + scrollY, width: r.width, height: r.height };
  };

  const secret = (el) =>
    el.matches?.("input[type=password], input[type=file]") ||
    /password|one-time-code|cc-|username/.test(el.getAttribute?.("autocomplete") ?? "");

  const ROLES = {
    A: "link", BUTTON: "button", SELECT: "select", TEXTAREA: "textbox", IMG: "image", svg: "vector",
    CANVAS: "canvas", VIDEO: "video", IFRAME: "frame", NAV: "navigation", MAIN: "main", HEADER: "header",
    FOOTER: "footer", ASIDE: "aside", SECTION: "section", ARTICLE: "article", FORM: "form", DIALOG: "dialog",
    UL: "list", OL: "list", LI: "item", TABLE: "table", H1: "heading 1", H2: "heading 2", H3: "heading 3",
    H4: "heading 4", H5: "heading 5", H6: "heading 6", P: "paragraph",
  };

  const roleOf = (el) => {
    const role = el.getAttribute("role");
    if (role) return role;
    if (el.tagName !== "INPUT") return ROLES[el.tagName];
    if (["submit", "button", "reset", "image"].includes(el.type)) return "button";
    return ["checkbox", "radio", "range", "color", "date", "file", "password"].includes(el.type)
      ? el.type
      : "textbox";
  };

  const ownText = (el) =>
    squeeze([...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data).join(" "), 120);

  const childrenOf = (el) => {
    if (el.shadowRoot) return [...el.shadowRoot.children];
    if (el.tagName === "SLOT") {
      const assigned = el.assignedElements();
      if (assigned.length) return assigned;
    }
    return [...el.children];
  };

  const inspect = ({ target, limit, styles }) => {
    const root = target ? find(target) : document.body ?? document.documentElement;
    const lines = [];
    let omitted = 0;
    const colors = new Map();
    const fonts = new Map();
    const count = (map, key) => map.set(key, (map.get(key) ?? 0) + 1);

    const walk = (el, depth) => {
      const css = getComputedStyle(el);
      if (css.display === "none") return;
      const box = place(el);
      const shown = css.visibility === "visible" && css.opacity !== "0" && box.width > 0 && box.height > 0;
      const text = ownText(el);
      if (shown && styles) {
        if (text) {
          count(colors, css.color);
          count(fonts, `${css.fontWeight} ${css.fontSize}/${css.lineHeight} ${css.fontFamily}`);
        }
        if (!/^rgba\(.*, 0\)$|^transparent$/.test(css.backgroundColor)) count(colors, css.backgroundColor);
      }
      const role = roleOf(el);
      let inner = depth;
      if (shown && (role || text || el === root || el.id)) {
        if (lines.length < limit) {
          const label = squeeze(
            el.getAttribute("aria-label") || el.alt || text || (el.matches("a, button") ? el.textContent : "") ||
              (secret(el) ? "" : el.value && typeof el.value === "string" ? el.value : el.placeholder),
            120,
          );
          const parts = [refOf(el), role ?? el.tagName.toLowerCase()];
          if (el.id) parts.push(`#${squeeze(el.id, 60)}`);
          if (label) parts.push(JSON.stringify(label));
          parts.push(`[${[box.x, box.y, box.width, box.height].map(Math.round).join(" ")}]`);
          if (el.tagName === "A" && el.href) parts.push(`-> ${squeeze(el.href, 200)}`);
          lines.push("  ".repeat(Math.min(depth, 20)) + parts.join(" "));
        } else {
          omitted++;
        }
        inner++;
      }
      if (el.tagName !== "svg") for (const child of childrenOf(el)) walk(child, inner);
    };
    walk(root, 0);

    const ranked = (map) =>
      [...map].sort((a, b) => b[1] - a[1]).slice(0, 40).map(([value, uses]) => ({ value, uses }));
    const result = { outline: lines.join("\n"), omitted };
    if (styles) {
      const variables = {};
      const computed = getComputedStyle(document.documentElement);
      for (const name of computed) {
        if (name.startsWith("--") && Object.keys(variables).length < 300) {
          variables[name] = squeeze(computed.getPropertyValue(name), 200);
        }
      }
      result.styles = { colors: ranked(colors), fonts: ranked(fonts), variables };
    }
    return result;
  };

  const page = () => ({
    url: location.href,
    title: squeeze(document.title, 300),
    viewport: { width: innerWidth, height: innerHeight, scroll_x: scrollX, scroll_y: scrollY },
    size: {
      width: document.documentElement.scrollWidth,
      height: document.documentElement.scrollHeight,
    },
  });

  // Scrolls to an element and returns the point to press.
  const aim = (target) => {
    const el = find(target);
    if (el.disabled) throw new Error("that element is disabled");
    el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
    const r = el.getClientRects()[0] ?? el.getBoundingClientRect();
    if (!r.width || !r.height) throw new Error("that element is not visible");
    const x = Math.min(Math.max(r.left + r.width / 2, 0), innerWidth - 1);
    const y = Math.min(Math.max(r.top + r.height / 2, 0), innerHeight - 1);
    let hit = document.elementFromPoint(x, y);
    while (hit?.shadowRoot && hit !== el) {
      const deeper = hit.shadowRoot.elementFromPoint(x, y);
      if (!deeper || deeper === hit) break;
      hit = deeper;
    }
    if (hit && hit !== el && !el.contains(hit) && !hit.contains(el)) {
      throw new Error(`that element is covered by ${refOf(hit)} (${hit.tagName.toLowerCase()})`);
    }
    // There is only one tab, so links that ask for another open here.
    const opener = (hit ?? el).closest?.("a[target], area[target], form[target]");
    if (opener) opener.target = "_self";
    return { x, y };
  };

  const edit = (target) => {
    const el = find(target);
    if (secret(el)) throw new Error("web tools do not enter passwords, user names, payment details or files");
    if (!el.isContentEditable && !el.matches("input, textarea")) throw new Error("that element does not take text");
    if (el.disabled || el.readOnly) throw new Error("that element is read-only");
    el.scrollIntoView({ block: "center", behavior: "instant" });
    el.focus();
    if (el.select) el.select();
    else getSelection().selectAllChildren(el);
    return true;
  };

  const settle = async () => {
    const wait = (ms) => new Promise((done) => setTimeout(done, ms));
    await Promise.race([document.fonts.ready, wait(3000)]);
    const frame = () => new Promise((done) => requestAnimationFrame(done));
    await Promise.race([frame().then(frame), wait(500)]);
    return true;
  };

  const canvas = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
  const color = (css) => {
    canvas.clearRect(0, 0, 1, 1);
    canvas.fillStyle = "#000";
    canvas.fillStyle = css;
    canvas.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = canvas.getImageData(0, 0, 1, 1).data;
    const hex = (values) => `#${values.map((v) => v.toString(16).padStart(2, "0")).join("")}`.toUpperCase();
    return hex(a === 255 ? [r, g, b] : [r, g, b, a]);
  };
  const colors = (list) => Object.fromEntries(list.map((css) => [css, color(css)]));

  const MARK = "data-ink-isolated";
  let shown = null;

  // Hides everything except one element, so a capture of its area contains nothing else.
  const isolate = (el, contents) => {
    restore();
    const sheet = new CSSStyleSheet();
    const keep = contents ? `:not([${MARK}=self], [${MARK}=self] *)` : `:not([${MARK}=self])`;
    sheet.replaceSync(`
      *${keep}, *${keep}::before, *${keep}::after { visibility: hidden !important; }
      *, *::before, *::after { transition: none !important; }
      [${MARK}] { opacity: 1 !important; mix-blend-mode: normal !important; }
      /* The page paints the background of <html> or <body> even when they are hidden. */
      [${MARK}=up] { filter: none !important; background: none !important; }
      [${MARK}=self] { visibility: visible !important; }
      ${contents ? "" : `
        [${MARK}=self]::before, [${MARK}=self]::after, [${MARK}=self]::marker { visibility: hidden !important; }
        [${MARK}=self] {
          color: transparent !important; -webkit-text-fill-color: transparent !important;
          text-shadow: none !important; border-color: transparent !important;
          box-shadow: none !important; outline: none !important;
        }`}
    `);
    const marked = [];
    const roots = new Set([document]);
    for (let at = el; at; at = at.parentNode ?? at.host) {
      if (at instanceof ShadowRoot) roots.add(at);
      if (!(at instanceof Element)) continue;
      at.setAttribute(MARK, at === el ? "self" : "up");
      marked.push(at);
    }
    for (const root of roots) root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
    shown = { marked, roots, sheet };
    return true;
  };

  const restore = () => {
    if (!shown) return;
    for (const el of shown.marked) el.removeAttribute(MARK);
    for (const root of shown.roots) {
      root.adoptedStyleSheets = root.adoptedStyleSheets.filter((sheet) => sheet !== shown.sheet);
    }
    shown = null;
  };

  const outline = (el) => {
    const n = (name) => el[name].baseVal.value;
    switch (el.tagName) {
      case "path": {
        const css = getComputedStyle(el).d;
        return /^path\("/.test(css) ? css.slice(6, -2) : el.getAttribute("d") ?? "";
      }
      case "line":
        return `M${n("x1")} ${n("y1")}L${n("x2")} ${n("y2")}`;
      case "polyline":
      case "polygon": {
        const points = [...el.points].map((p) => `${p.x} ${p.y}`);
        return points.length ? `M${points.join("L")}${el.tagName === "polygon" ? "Z" : ""}` : "";
      }
      case "circle":
      case "ellipse": {
        const css = getComputedStyle(el);
        const [cx, cy] = [n("cx"), n("cy")];
        const rx = el.tagName === "circle" ? n("r") : css.rx === "auto" ? n("ry") : n("rx");
        const ry = el.tagName === "circle" ? rx : css.ry === "auto" ? n("rx") : n("ry");
        return `M${cx - rx} ${cy}A${rx} ${ry} 0 1 1 ${cx + rx} ${cy}A${rx} ${ry} 0 1 1 ${cx - rx} ${cy}Z`;
      }
      case "rect": {
        const css = getComputedStyle(el);
        const [x, y, w, h] = [n("x"), n("y"), n("width"), n("height")];
        let rx = css.rx === "auto" ? (css.ry === "auto" ? 0 : n("ry")) : n("rx");
        let ry = css.ry === "auto" ? rx : n("ry");
        rx = Math.min(rx, w / 2);
        ry = Math.min(ry, h / 2);
        if (!rx || !ry) return `M${x} ${y}h${w}v${h}h${-w}Z`;
        const arc = (dx, dy) => `a${rx} ${ry} 0 0 1 ${dx} ${dy}`;
        return `M${x + rx} ${y}h${w - 2 * rx}${arc(rx, ry)}v${h - 2 * ry}${arc(-rx, ry)}h${2 * rx - w}${arc(-rx, -ry)}v${2 * ry - h}${arc(rx, -ry)}Z`;
      }
    }
    return null;
  };

  // The shapes of an inline SVG in page coordinates, or the reason it cannot be drawn with paths.
  const vectors = (svg) => {
    const shapes = [];
    const refuse = (reason) => ({ reason });
    const walk = (el, opacity) => {
      const css = getComputedStyle(el);
      if (css.display === "none") return null;
      const tag = el.tagName;
      if (["defs", "title", "desc", "metadata", "style", "script", "symbol", "linearGradient", "radialGradient", "clipPath", "mask", "filter", "pattern", "marker"].includes(tag)) return null;
      if (el !== svg) {
        if (css.filter !== "none") return "a filter";
        if (css.maskImage !== "none" || el.getAttribute("mask")) return "a mask";
        if (css.mixBlendMode !== "normal") return "a blend mode";
        opacity *= Number(css.opacity);
      }
      if (css.clipPath !== "none") return "a clip path";
      if (["svg", "g", "a"].includes(tag)) {
        // Overlapping shapes under one opacity would show through each other.
        if (el !== svg && Number(css.opacity) < 1 && el.children.length > 1) return "group opacity";
        for (const child of el.children) {
          const reason = walk(child, opacity);
          if (reason) return reason;
        }
        return null;
      }
      const d = outline(el);
      if (d === null) return `<${tag}>`;
      if (css.visibility !== "visible" || opacity === 0 || !d) return null;
      if ([css.markerStart, css.markerMid, css.markerEnd].some((m) => m && m !== "none")) return "markers";
      if (/url\(/.test(css.fill) || /url\(/.test(css.stroke)) return "a gradient or pattern";
      if (css.vectorEffect !== "none") return "a non-scaling stroke";
      const m = el.getScreenCTM();
      if (!m) return null;
      const scale = Math.sqrt(Math.abs(m.a * m.d - m.b * m.c));
      const width = parseFloat(css.strokeWidth) * scale;
      const fill = css.fill === "none" ? null : color(css.fill);
      const stroke = css.stroke === "none" || !(width > 0) ? null : color(css.stroke);
      if (!fill && !stroke) return null;
      shapes.push({
        d,
        matrix: [m.a, m.b, m.c, m.d, m.e + scrollX, m.f + scrollY],
        name: el.id || tag,
        opacity,
        fill,
        fill_opacity: Number(css.fillOpacity),
        even_odd: css.fillRule === "evenodd",
        stroke,
        stroke_opacity: Number(css.strokeOpacity),
        stroke_width: width,
        cap: css.strokeLinecap,
        join: css.strokeLinejoin,
        miter: Number(css.strokeMiterlimit),
        dashes: css.strokeDasharray === "none" ? [] : css.strokeDasharray.split(/[ ,]+/).map((v) => parseFloat(v) * scale),
        dash_offset: parseFloat(css.strokeDashoffset) * scale || 0,
      });
      return shapes.length > 500 ? "more than 500 shapes" : null;
    };
    const reason = walk(svg, 1);
    return reason ? refuse(reason) : { shapes };
  };

  // A selector that finds the element again on a later visit, or nothing for one in a shadow tree.
  const pathOf = (el) => {
    const parts = [];
    const only = (selector) => document.querySelectorAll(selector).length === 1;
    for (let at = el; at?.nodeType === 1 && at !== document.documentElement; at = at.parentElement) {
      const test = at.getAttribute("data-testid");
      const own = [at.id && `#${CSS.escape(at.id)}`, test && `[data-testid="${CSS.escape(test)}"]`]
        .find((selector) => selector && only(selector));
      if (own) {
        parts.unshift(own);
        break;
      }
      const alike = [...(at.parentElement?.children ?? [])].filter((other) => other.localName === at.localName);
      const name = CSS.escape(at.localName);
      parts.unshift(alike.length > 1 ? `${name}:nth-of-type(${alike.indexOf(at) + 1})` : name);
    }
    const path = parts.join(" > ");
    try {
      return document.querySelector(path) === el ? path : "";
    } catch {
      return "";
    }
  };

  const picked = (el) => {
    const rect = el.getBoundingClientRect();
    return { id: refOf(el), name: squeeze(el.getAttribute("aria-label") || roleOf(el) || el.localName, 48),
      x: rect.x, y: rect.y, width: rect.width, height: rect.height, parent: !!el.parentElement,
      selector: pathOf(el) };
  };

  const pick = (x, y, parent) => {
    let el = parent ? find(parent).parentElement : document.elementFromPoint(x, y);
    if (!parent) {
      while (el?.shadowRoot) {
        const child = el.shadowRoot.elementFromPoint(x, y);
        if (!child || child === el) break;
        el = child;
      }
    }
    return el ? picked(el) : null;
  };

  // The element before, after or inside a picked one, or the same one when there is none.
  const step = (from, to) => {
    const el = find(from);
    const shown = (other) => {
      const rect = other.getBoundingClientRect();
      return rect.width > 0 && rect.height > 0;
    };
    if (to === "child") return picked(childrenOf(el).find(shown) ?? el);
    const beside = el.parentElement ? childrenOf(el.parentElement).filter(shown) : [];
    return picked(beside[beside.indexOf(el) + (to === "after" ? 1 : -1)] ?? el);
  };

  const changed = (el) => {
    if (el.localName === "select") {
      const options = [...el.options];
      if (el.multiple) return options.some((option) => option.selected !== option.defaultSelected);
      const first = Math.max(options.findIndex((option) => option.defaultSelected), 0);
      return options.length > 0 && el.selectedIndex !== first;
    }
    if (["checkbox", "radio"].includes(el.type)) return el.checked !== el.defaultChecked;
    if (["hidden", "submit", "button", "reset", "image", "file"].includes(el.type)) return false;
    return el.value !== el.defaultValue;
  };

  // Where the page is scrolled to, and how many of its fields were changed. Nothing they hold.
  const where = () => {
    const unsaved = [...document.querySelectorAll("input, textarea, select")].filter(changed).length;
    const inner = [];
    for (const el of document.querySelectorAll("*")) {
      if (inner.length === 6) break;
      const own = el === document.scrollingElement || el === document.body;
      if (own || (el.scrollTop === 0 && el.scrollLeft === 0)) continue;
      const path = pathOf(el);
      if (path) inner.push({ path, x: el.scrollLeft, y: el.scrollTop });
    }
    return { x: scrollX, y: scrollY, unsaved, inner };
  };

  // Scrolls to where `where` found the page. False while the page is too short for that.
  const back = (place) => {
    const near = (a, b) => Math.abs(a - b) <= 2;
    scrollTo({ left: place.x, top: place.y, behavior: "instant" });
    let reached = near(scrollX, place.x) && near(scrollY, place.y);
    for (const { path, x, y } of place.inner ?? []) {
      let el = null;
      try {
        el = document.querySelector(path);
      } catch {}
      el?.scrollTo({ left: x, top: y, behavior: "instant" });
      reached &&= !!el && near(el.scrollLeft, x) && near(el.scrollTop, y);
    }
    return reached;
  };
  const canType = () => {
    let el = document.activeElement;
    while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    return !!el && !secret(el) && !el.matches("iframe, frame, object, embed");
  };

  // What is selected. Nothing from fields that hold something private.
  const selection = () => {
    let el = document.activeElement;
    while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    if (el?.matches("input, textarea")) {
      if (secret(el)) return "";
      if (el.selectionStart !== null) return el.value.slice(el.selectionStart, el.selectionEnd);
    }
    return String(el?.getRootNode().getSelection?.() ?? getSelection());
  };

  // The pointer's shape at a point of the screen.
  const cursor = (x, y) => {
    let el = document.elementFromPoint(x, y);
    while (el?.shadowRoot) {
      const child = el.shadowRoot.elementFromPoint(x, y);
      if (!child || child === el) break;
      el = child;
    }
    if (!el) return "default";
    const css = getComputedStyle(el);
    const named = css.cursor.split(",").pop().trim();
    if (named !== "auto") return named;
    if (el.isContentEditable) return "text";
    if (css.userSelect === "none") return "default";
    const caret = document.caretRangeFromPoint(x, y);
    const text = caret?.startContainer;
    if (text?.nodeType !== 3 || !el.contains(text)) return "default";
    caret.setStart(text, Math.max(caret.startOffset - 1, 0));
    caret.setEnd(text, Math.min(caret.endOffset + 1, text.length));
    const over = (r) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    return [...caret.getClientRects()].some(over) ? "text" : "default";
  };
  return { pick, step, where, back, canType, selection, cursor, find, place, inspect, page, aim, edit, settle, colors, isolate, restore, vectors };
})();
