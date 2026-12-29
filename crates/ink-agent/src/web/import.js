// Gets a page ready for an import and reads what its styles say. Runs in the same isolated world as
// page.js.
globalThis.inkImport ??= (() => {
  const pause = (ms) => new Promise((done) => setTimeout(done, ms));
  const UNSTUCK = "data-ink-unstuck";
  let prepared = null;

  // Ends what plays once, such as an entrance. What loops or follows the scroll position is left.
  const finish = () => {
    for (const a of document.getAnimations()) {
      const end = a.effect?.getComputedTiming().endTime;
      const once = a.timeline === document.timeline && Number.isFinite(end) && end <= 20000;
      if (once && a.playState === "running" && a.playbackRate !== 0) {
        try {
          a.finish();
        } catch {}
      }
    }
  };

  // Goes down the page a screen at a time, so that what loads or appears on the way is there.
  // Returns the height to stop at when the page turned out to have no end.
  const sweep = async () => {
    const root = document.scrollingElement ?? document.documentElement;
    const start = root.scrollHeight;
    const until = performance.now() + 8000;
    if (start <= innerHeight + 1) return null;
    let top = 0;
    for (let steps = 0; steps < 40 && performance.now() < until; steps++) {
      scrollTo({ top, behavior: "instant" });
      await pause(120);
      const height = root.scrollHeight;
      if (height > start * 2) return start;
      if (scrollY + innerHeight >= height - 1) {
        // What loads at the end of a page can make it longer.
        await pause(400);
        finish();
        if (root.scrollHeight <= height + 1) break;
      }
      const stride = Math.max(innerHeight * 0.8, (height - innerHeight) / 30);
      top = Math.min(scrollY + stride, root.scrollHeight - innerHeight);
    }
    return null;
  };

  // `sweep` visits the whole page first and goes back to the top. `unstick` puts what sticks to an
  // edge of the window where it stands on the page.
  const prepare = async (options) => {
    tidy();
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(`
      html, body {
        scroll-behavior: auto !important; scroll-snap-type: none !important; overflow-anchor: none !important;
      }
      [${UNSTUCK}] { position: relative !important; inset: auto !important; }
    `);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    prepared = { sheet, marked: [], place: options.sweep ? [scrollX, scrollY] : null };
    const result = { stop: null, images: 0, fonts: false };
    if (options.sweep) {
      result.stop = await sweep();
      scrollTo({ left: 0, top: 0, behavior: "instant" });
      await pause(150);
    }
    if (options.unstick) {
      for (const el of document.querySelectorAll("*")) {
        if (getComputedStyle(el).position === "sticky") {
          el.setAttribute(UNSTUCK, "");
          prepared.marked.push(el);
        }
      }
    }
    const seen = (el) => {
      const r = el.getBoundingClientRect();
      return r.bottom > 0 && r.top < innerHeight && r.width > 0 && r.height > 0;
    };
    // Images further down that load only when they are scrolled to would be waited for in vain.
    const loading = () =>
      [...document.images].filter((i) => !i.complete && (i.currentSrc || i.src) && (options.sweep || seen(i)));
    const until = performance.now() + 4000;
    for (;;) {
      finish();
      if ((document.fonts.status !== "loading" && !loading().length) || performance.now() > until) break;
      await pause(80);
    }
    result.images = loading().length;
    result.fonts = document.fonts.status === "loading";
    await Promise.race([new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))), pause(500)]);
    finish();
    return result;
  };

  const tidy = () => {
    if (!prepared) return true;
    for (const el of prepared.marked) el.removeAttribute(UNSTUCK);
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter((sheet) => sheet !== prepared.sheet);
    if (prepared.place) scrollTo({ left: prepared.place[0], top: prepared.place[1], behavior: "instant" });
    prepared = null;
    return true;
  };

  const COLORS = [
    "-webkit-text-fill-color", "background-color", "border-top-color", "border-right-color", "border-bottom-color", "border-left-color",
  ];
  const LENGTHS = [
    "row-gap", "column-gap", "padding-top", "padding-right", "padding-bottom", "padding-left",
    "border-top-left-radius", "border-top-right-radius", "border-bottom-left-radius", "border-bottom-right-radius", "font-size",
  ];
  const SHRINKS = /^(IMG|VIDEO|CANVAS|svg|IFRAME|INPUT|SELECT|TEXTAREA|BUTTON|OBJECT|EMBED)$/;

  // What the styles say before the browser works out sizes, by each element's place among the
  // elements: `0.1.3` is the fourth element in the second in the first under <html>. Also which
  // variable of the page a color or length comes from.
  //
  // Change each variable twice while transitions are off. Only properties that track both
  // changes can follow the variable in Ink.
  const styles = () => {
    const root = document.documentElement;
    const own = getComputedStyle(root);
    const rem = parseFloat(own.fontSize) || 16;
    const variables = {};
    const probes = [];
    for (const name of own) {
      if (!name.startsWith("--") || probes.length >= 300) continue;
      const value = own.getPropertyValue(name).trim();
      const length = /^(-?\d*\.?\d+)(px|rem)$/.exec(value);
      const plain = !/^(inherit|initial|unset|revert|currentcolor|transparent)/i.test(value);
      if (length) {
        variables[name] = { number: Number(length[1]) * (length[2] === "rem" ? rem : 1) };
        const index = probes.length;
        probes.push({ name, value: `${30000 + index}px`, check: `${7000 + (index * index) % 1009}px` });
      } else if (value && plain && CSS.supports("color", value)) {
        variables[name] = { color: ink.colors([value])[value] };
        const index = probes.length;
        probes.push({
          name,
          value: `rgb(${index % 256}, ${(index >> 8) + 1}, 254)`,
          check: `rgb(17, ${255 - index % 256}, ${(index >> 8) + 31})`,
        });
      }
    }

    const found = [];
    const walk = (el, path) => {
      const css = getComputedStyle(el);
      if (css.display === "none" || found.length >= 20000) return;
      const map = el.computedStyleMap();
      const said = (name) => String(map.get(name) ?? "");
      const sized = (name) => {
        const value = said(name);
        if (value === "auto") return "auto";
        if (value === "100%") return "fill";
        if (/^-?[\d.]+px$/.test(value)) return "px";
        return /content/.test(value) ? "content" : "other";
      };
      const hint = {};
      const shrinks = SHRINKS.test(el.tagName) || /^inline|^table/.test(css.display) || css.float !== "none" ||
        css.position === "absolute" || css.position === "fixed";
      const width = sized("width");
      const height = sized("height");
      hint.w = width === "auto" && shrinks ? "content" : width;
      hint.h = height;
      const grow = Number(css.flexGrow);
      if (grow > 0) {
        hint.grow = grow;
        const basis = /^([\d.]+)px$/.exec(said("flex-basis"));
        if (basis) hint.basis = Number(basis[1]);
      }
      if (/grid/.test(css.display)) {
        const columns = said("grid-template-columns");
        // The snapshot only has used pixel widths. Never send a partial track list.
        if (columns.length <= 4096) hint.columns = columns;
      }
      found.push({ path, css, hint });
      [...el.children].forEach((child, index) => walk(child, path ? `${path}.${index}` : `${index}`));
    };
    walk(root, "");

    if (probes.length) {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync("*, *::before, *::after { transition: none !important; }");
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
      const kept = probes.map(({ name }) => [name, root.style.getPropertyValue(name), root.style.getPropertyPriority(name)]);
      const styled = root.hasAttribute("style");
      const byValue = new Map(probes.map((probe) => [probe.value, probe]));
      const properties = [...COLORS, ...LENGTHS];
      const matches = [];
      try {
        for (const { name, value } of probes) root.style.setProperty(name, value, "important");
        for (const { css, hint } of found) {
          for (const property of properties) {
            const probe = byValue.get(css.getPropertyValue(property));
            if (probe) matches.push({ css, hint, property, probe });
          }
        }
        // A literal or a calculation can happen to match one probe.
        for (const { name, check } of probes) root.style.setProperty(name, check, "important");
        for (const { css, hint, property, probe } of matches) {
          if (css.getPropertyValue(property) === probe.check) (hint.links ??= {})[property] = probe.name;
        }
      } finally {
        for (const [name, value, priority] of kept) {
          if (value) root.style.setProperty(name, value, priority);
          else root.style.removeProperty(name);
        }
        if (!styled) root.removeAttribute("style");
        // Works the styles out again while transitions are still off, so that none starts.
        void getComputedStyle(root).color;
        document.adoptedStyleSheets = document.adoptedStyleSheets.filter((other) => other !== sheet);
      }
    }
    const elements = {};
    for (const { path, hint } of found) elements[path] = hint;
    return { variables, elements };
  };

  return { prepare, tidy, styles };
})();
