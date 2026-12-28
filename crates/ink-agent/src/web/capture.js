// Gets a page ready for a picture. Runs in the same isolated world as page.js.
globalThis.inkCapture ??= (() => {
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const within = (promise, ms) => Promise.race([promise, wait(ms)]);
  const visible = (r) => r.bottom > 0 && r.top < innerHeight && r.width > 0 && r.height > 0;

  // Fonts, and the images that are on screen.
  const ready = async (ms) => {
    const images = [...document.images].filter((i) => !i.complete && visible(i.getBoundingClientRect()));
    const loaded = images.map((i) => new Promise((done) => {
      i.addEventListener("load", done, { once: true });
      i.addEventListener("error", done, { once: true });
    }));
    return (await within(Promise.all([document.fonts.ready, ...loaded]), ms)) !== undefined;
  };

  const step = (top) => {
    scrollTo({ top, behavior: "instant" });
    const height = document.documentElement.scrollHeight;
    return { top: scrollY, view: innerHeight, height, end: scrollY + innerHeight >= height - 1 };
  };

  // Waits until the page has the width it was given, and has drawn itself for it.
  const laidOut = async (width) => {
    const until = performance.now() + 2000;
    while (innerWidth !== width && performance.now() < until) await wait(30);
    const drawn = new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    await within(drawn, 500);
    // Many pages change more by script once they notice.
    await wait(200);
    return true;
  };

  const pinned = (el) => {
    for (; el; el = el.parentElement) {
      if (["fixed", "sticky"].includes(getComputedStyle(el).position)) return true;
    }
    return false;
  };

  // Where the page was before the capture, and what was on screen from the top down.
  let place = null;
  const mark = () => {
    const seen = new Map();
    const inner = [];
    for (let el = document.elementFromPoint(innerWidth / 2, innerHeight / 2); el; el = el.parentElement) {
      if (el.scrollTop > 0 && el !== document.scrollingElement) inner.push({ el, top: el.scrollTop });
    }
    if (scrollY > 0 || inner.length) {
      for (let y = 10; y < innerHeight; y += 30) {
        const el = document.elementsFromPoint(innerWidth / 2, y)
          .find((el) => el.getBoundingClientRect().height < innerHeight && !pinned(el));
        if (el && !seen.has(el)) {
          seen.set(el, { el, text: el.textContent.trim().slice(0, 500), top: el.getBoundingClientRect().top });
        }
      }
    }
    const room = document.documentElement.scrollHeight - innerHeight;
    place = { x: scrollX, y: scrollY, part: scrollY / Math.max(1, room), inner, seen: [...seen.values()] };
    return true;
  };

  // Brings the same part of the page back on screen after its width changed.
  const bring = async () => {
    if (!place.seen.length && !place.y) return true;
    const shown = (el) => el.isConnected && el.getClientRects().length > 0;
    // Some pages build other elements for another width.
    const twin = ({ el, text }) => text && [...document.getElementsByTagName(el.tagName)]
      .find((other) => shown(other) && other.textContent.trim().slice(0, 500) === text);
    const old = place.seen.find(({ el }) => shown(el));
    let el = old?.el, top = old?.top;
    for (const one of old ? [] : place.seen) {
      el = twin(one);
      top = one.top;
      if (el) break;
    }
    // Effects that follow the scroll position can move it once more.
    for (let i = 0; i < 2; i++) {
      const by = el ? el.getBoundingClientRect().top - Math.max(0, top) : 0;
      const box = place.inner[0]?.el;
      if (box) box.scrollTop += by;
      else if (el) step(scrollY + by);
      else step(place.part * (document.documentElement.scrollHeight - innerHeight));
      await wait(200);
    }
    return true;
  };

  const back = () => {
    if (!place) return true;
    scrollTo({ left: place.x, top: place.y, behavior: "instant" });
    for (const { el, top } of place.inner) el.scrollTop = top;
    place = null;
    return true;
  };

  const lasting = (a) => {
    const end = a.effect?.getComputedTiming().endTime;
    // An animation tied to the scroll position never ends by itself.
    return a.timeline !== document.timeline || !Number.isFinite(end) || end > 20000;
  };
  const running = () => document.getAnimations().filter((a) => a.playState === "running");

  // Lets entrances and transitions end by themselves. False when some are still going.
  const finish = async (ms) => {
    const until = performance.now() + ms;
    while (running().some((a) => !lasting(a))) {
      if (performance.now() > until) return false;
      await wait(60);
    }
    return true;
  };

  let held = null;
  const hold = () => {
    release();
    const loops = running().filter(lasting);
    const videos = [...document.querySelectorAll("video")].filter((v) => !v.paused);
    for (const a of loops) if (a.timeline === document.timeline) a.pause();
    for (const v of videos) v.pause();
    held = { loops, videos };
    return true;
  };
  const release = () => {
    uncover();
    if (!held) return true;
    for (const a of held.loops) if (a.playState === "paused") a.play();
    for (const v of held.videos) v.play().catch(() => {});
    held = null;
    return true;
  };

  const clear = (el) => Number(getComputedStyle(el).opacity) < 0.05;
  let missing = [];
  let covers = [];

  // The part of the page that stays in place around an element while a taller one scrolls by.
  const scene = (el) => {
    for (; el?.parentElement; el = el.parentElement) {
      const [own, track] = [el, el.parentElement].map((el) => el.getBoundingClientRect().height);
      if (getComputedStyle(el).position === "sticky" && own > innerHeight / 2 && track > own + 8) return el;
    }
    return null;
  };

  // The outermost faded-out parts of the page that contain something to see.
  const hidden = () => {
    const found = [];
    covers = [];
    const walk = (el) => {
      const css = getComputedStyle(el);
      if (css.display === "none" || css.visibility === "hidden") return;
      if (css.position === "fixed") return void covers.push([el, el.style.visibility]);
      if (Number(css.opacity) < 0.05) {
        const r = el.getBoundingClientRect();
        const media = el.matches("img, video") || el.querySelector("img, svg, video, canvas");
        // A small icon is decoration that comes and goes.
        const content = el.textContent.trim() || (media && r.width > 60 && r.height > 60);
        if (content && r.width > 8 && r.height > 8 && !el.closest("[aria-hidden=true]")) found.push(el);
        return;
      }
      for (const child of el.children) walk(child);
    };
    walk(document.body);
    // What floats over the page belongs to one place in the picture, which has it already.
    for (const [el] of covers) el.style.visibility = "hidden";
    // Neighbors appear together, so one look can cover several.
    missing = [];
    const scenes = new Map();
    for (const el of found) {
      const around = scene(el);
      if (around) {
        if (!scenes.has(around)) {
          scenes.set(around, { scene: around, top: around.getBoundingClientRect().top + scrollY, els: [] });
        }
        scenes.get(around).els.push(el);
        continue;
      }
      const r = el.getBoundingClientRect();
      const [top, bottom] = [r.top + scrollY, r.bottom + scrollY];
      const last = missing.at(-1);
      if (last && top >= last.top - 1 && Math.max(bottom, last.bottom) - last.top < innerHeight * 0.8) {
        last.els.push(el);
        last.bottom = Math.max(bottom, last.bottom);
      } else {
        missing.push({ top, bottom, els: [el] });
      }
    }
    missing.push(...scenes.values());
    return missing.length;
  };
  const uncover = () => {
    for (const [el, visibility] of covers) el.style.visibility = visibility;
    covers = [];
  };

  // Goes to where most of a scene has appeared, which is usually its end.
  const play = async ({ scene, top, els }) => {
    let best = { shown: 0, at: 0 };
    const go = async (at) => {
      step(at);
      await wait(300);
      await finish(1000);
      return els.filter((el) => el.isConnected && Number(getComputedStyle(el).opacity) > 0.5).length;
    };
    for (const part of [1, 0.75, 0.5, 0.25]) {
      const track = scene.parentElement.getBoundingClientRect();
      const at = track.top + scrollY + (track.height - innerHeight) * part;
      const shown = await go(at);
      if (shown > best.shown) best = { shown, at };
      if (shown === els.length) break;
    }
    if (!best.shown) return null;
    if (best.shown < els.length) await go(best.at);
    const r = scene.getBoundingClientRect();
    const [y0, y1] = [Math.max(0, r.top), Math.min(innerHeight, r.bottom)];
    if (y1 <= y0) return null;
    // It goes where the scene begins, so the picture shows it once.
    return { x: 0, y: y0 + scrollY, width: document.documentElement.clientWidth, height: y1 - y0, to: top + y0 - r.top };
  };

  // Brings one of them on screen. Returns the area to picture if it appeared, and where in the
  // picture it goes.
  const reveal = async (index) => {
    if (missing[index].scene) return play(missing[index]);
    const { top, bottom, els } = missing[index];
    step(Math.max(0, (top + bottom - innerHeight) / 2));
    const until = performance.now() + 1500;
    while (els.every(clear) && performance.now() < until) await wait(60);
    await wait(200);
    await finish(1500);
    const shown = els.filter((el) => el.isConnected && !clear(el)).map((el) => el.getBoundingClientRect());
    if (!shown.length) return null;
    const y0 = Math.max(0, Math.min(...shown.map((r) => r.top)) - 8);
    const y1 = Math.min(innerHeight, Math.max(...shown.map((r) => r.bottom)) + 8);
    if (y1 <= y0) return null;
    const y = y0 + scrollY;
    return { x: 0, y, width: document.documentElement.clientWidth, height: y1 - y0, to: y };
  };

  // The page's icon as a small PNG. The page's own rules can refuse this, which is fine.
  const icon = () => {
    const links = [...document.querySelectorAll("link[rel~=icon]")];
    const dark = matchMedia("(prefers-color-scheme: dark)").matches;
    const fit = links.filter((l) => !l.media || matchMedia(l.media).matches);
    return (fit.at(-1) ?? links.at(dark ? -1 : 0))?.href ?? new URL("/favicon.ico", location.href).href;
  };
  const draw = async (url) => {
    const image = new Image(32, 32);
    image.src = url;
    await within(image.decode(), 1000);
    const canvas = Object.assign(document.createElement("canvas"), { width: 32, height: 32 });
    canvas.getContext("2d").drawImage(image, 0, 0, 32, 32);
    return canvas.toDataURL("image/png").split(",")[1];
  };

  return { ready, step, laidOut, mark, bring, back, finish, hold, release, hidden, reveal, icon, draw };
})();
