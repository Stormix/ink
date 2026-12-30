(function (bridge, settings) {
  "use strict";
  const start = JSON.parse(settings);
  const parse = JSON.parse;
  const text = JSON.stringify;
  const call = (op, argument) => parse(bridge(op, argument === undefined ? "" : String(argument)));

  const line = () => {
    const match = /script\.js:(\d+)/.exec(new Error().stack || "");
    return match ? Number(match[1]) : null;
  };
  const deleted = new Set();
  let chosen = null;

  const edit = (command) => {
    bridge("edit", text({ command, line: line() }));
  };
  const idOf = (value, what) => {
    const id = value && typeof value === "object" ? value.id : value;
    if (typeof id !== "string" || !id) throw new TypeError(`${what || "This command"} needs a layer or its id`);
    return id;
  };
  // Kept here because asking Ink would apply the queued edits each time.
  const pages = new Set(start.pages);
  const isPage = (id) => pages.has(id);

  // What the program looked at, so Ink can show it to the user. A plain list of a page's top
  // level is how programs find their way, so Children leaves that out.
  const saw = (ids) => {
    if (ids.length) bridge("saw", text(ids.slice(0, 256)));
  };

  const OPS = ["union", "subtract", "intersect", "xor"];

  // Short forms that scripts may use in layer properties.
  const tidy = (properties) => {
    if (!properties || typeof properties !== "object" || Array.isArray(properties)) {
      throw new TypeError("Layer properties must be an object");
    }
    const out = {};
    for (const [key, value] of Object.entries(properties)) {
      if (value === undefined) continue;
      if (key === "type") out.kind = value;
      else if (key === "fill" && typeof value === "string") out.fill = { type: "solid", color: value };
      else if (key === "stroke" && typeof value === "string") out.stroke = { color: value, width: 1 };
      else if (key === "path" && typeof value === "string") out.path = Path(value);
      else if (key === "design") out.design = tidyStates(value);
      else out[key] = value;
    }
    return out;
  };

  // How a layer looks in a state takes the same short forms as the layer itself.
  const tidyStates = (design) => {
    const settings = design && design.prototype;
    if (!settings || typeof settings !== "object" || Array.isArray(settings)) return design;
    const entries = Object.entries(settings).map(([name, value]) =>
      name.startsWith("in:") && value && typeof value === "object" ? [name, tidy(value)] : [name, value]);
    return { ...design, prototype: Object.fromEntries(entries) };
  };

  const create = (parent, properties, index, depth, page) => {
    if (depth > 90) throw new RangeError("Layers are nested too deeply");
    const { children = [], ...node } = tidy(properties);
    if (!Array.isArray(children)) throw new TypeError("children must be an array");
    node.kind = node.kind || "rectangle";
    node.id = node.id || call("id", node.kind);
    node.name = node.name || (node.kind === "text" && node.text ? String(node.text).slice(0, 40) : node.kind[0].toUpperCase() + node.kind.slice(1));
    if (node.kind === "text") {
      if (node.width === undefined && node.width_mode === undefined) node.width_mode = "fit";
      if (node.height === undefined && node.height_mode === undefined) node.height_mode = "fit";
    }
    if (parent === null) node.page_id = page;
    edit({ op: "create", node, parent, index: index === undefined ? null : index });
    for (const child of children) create(node.id, child, undefined, depth + 1);
    return node.id;
  };

  // A destination is a frame or group, a page, or nothing for the current page.
  const place = (parent) => {
    if (parent === null || parent === undefined) return { parent: null, page: start.page };
    const id = idOf(parent, "The parent");
    return isPage(id) ? { parent: null, page: id } : { parent: id };
  };

  const describe = (node) =>
    Object.defineProperties(node, {
      bounds: { get: () => call("bounds", node.id) },
      box: { get: () => call("local", node.id) },
    });

  function Path(data) {
    return call("path", data);
  }

  const api = {
    ShaderPresets: () => call("shader_presets"),
    ShaderPreset: (id) => call("shader_preset", id),
    Pages: () => call("pages"),
    AddPage(name) {
      const id = call("id", "page");
      edit({ op: "create_page", id, name: String(name) });
      pages.add(id);
      return id;
    },
    Get(target) {
      if (Array.isArray(target)) return target.map(api.Get);
      const node = call("node", idOf(target, "Get"));
      if (node) saw([node.id]);
      return node && describe(node);
    },
    Bounds(target) {
      const id = idOf(target, "Bounds");
      saw([id]);
      return call("bounds", id);
    },
    Children: (target) => {
      const id = target === undefined ? start.page : idOf(target, "Children");
      if (!isPage(id)) saw([id]);
      return call("children", id).map(describe);
    },
    Find(match, root) {
      const test =
        typeof match === "function"
          ? match
          : (node) =>
              Object.entries(match || {}).every(([key, wanted]) => {
                const value = node[key === "type" ? "kind" : key];
                return wanted instanceof RegExp ? new RegExp(wanted.source, wanted.flags.replace(/[gy]/g, "")).test(String(value)) : value === wanted;
              });
      const id = root === undefined ? start.page : idOf(root, "Find");
      const found = call("tree", id)
        .map((entry) => describe(entry.node))
        .filter((node) => test(node));
      saw(isPage(id) ? found.map((node) => node.id) : [id]);
      return found;
    },
    Visit(root, visitor) {
      if (visitor === undefined) [root, visitor] = [start.page, root];
      const visit = typeof visitor === "function" ? { enter: visitor } : visitor;
      if (!visit || typeof visit !== "object") throw new TypeError("Visit needs a function or an object of functions");
      const entries = call("tree", idOf(root, "Visit"));
      saw(entries.filter((entry) => entry.depth === 0).map((entry) => entry.node.id));
      const open = [];
      let stopped = false;
      const leave = (depth) => {
        while (open.length && open[open.length - 1].depth >= depth) {
          const entry = open.pop();
          if (visit.leave && !stopped && !deleted.has(entry.node.id)) visit.leave(entry.node, entry.context);
        }
      };
      let skip = Infinity;
      for (const { depth, node } of entries) {
        if (depth > skip) continue;
        skip = Infinity;
        leave(depth);
        if (stopped) return;
        if (deleted.has(node.id)) {
          skip = depth;
          continue;
        }
        describe(node);
        const context = {
          depth,
          parent: open.length ? open[open.length - 1].node : null,
          ancestors: open.map((entry) => entry.node),
          stop: () => {
            stopped = true;
          },
        };
        let deeper = true;
        for (const handler of [visit.enter, visit[node.kind]]) {
          if (handler && !stopped && handler.call(visit, node, context) === false) deeper = false;
        }
        if (stopped) return;
        if (!deeper || deleted.has(node.id)) skip = depth;
        open.push({ depth, node, context });
      }
      leave(0);
    },
    Insert(parent, properties, index) {
      const { parent: into, page } = place(parent);
      if (Array.isArray(properties)) {
        return properties.map((item, offset) => create(into, item, index === undefined ? undefined : index + offset, 0, page));
      }
      return create(into, properties, index, 0, page);
    },
    Update(target, patch) {
      const targets = Array.isArray(target) ? target : [target];
      for (const item of targets) {
        const id = idOf(item, "Update");
        const change = typeof patch === "function" ? patch(api.Get(id)) : patch;
        if (change) edit({ op: "update", id, patch: tidy(change) });
      }
    },
    Copy(target, offset) {
      const id = idOf(target, "Copy");
      const copy = call("id", "copy");
      edit({ op: "duplicate", id, new_id: copy, offset: { x: 0, y: 0, ...offset } });
      return copy;
    },
    Move(target, parent, index) {
      const to = place(parent);
      if (to.parent === null && to.page !== start.page) throw new Error("Move cannot take a layer to another page. Insert it there instead");
      edit({ op: "reparent", id: idOf(target, "Move"), parent: to.parent, index: index === undefined ? null : index });
    },
    Reorder: (target, index) => edit({ op: "reorder", id: idOf(target, "Reorder"), index }),
    Delete(target) {
      for (const item of Array.isArray(target) ? target : [target]) {
        const id = idOf(item, "Delete");
        edit({ op: "delete", id });
        deleted.add(id);
      }
    },
    Combine(operation, targets, options) {
      if (!OPS.includes(operation)) throw new TypeError(`Combine takes ${OPS.join(", ")}`);
      const live = Boolean(options && options.live);
      const id = call("id", live ? "group" : "path");
      const ids = targets.map((item) => idOf(item, "Combine"));
      if (live) {
        edit({ op: "boolean_group", ids, operation, new_id: id });
        return id;
      }
      edit({ op: "boolean", ids, operation, new_id: id });
      ids.forEach((old) => deleted.add(old));
      return id;
    },
    Flatten(target) {
      const id = idOf(target, "Flatten");
      edit({ op: "flatten", id });
      return id;
    },
    EditPoints: (target, operations) => {
      bridge("points", text({ id: idOf(target, "EditPoints"), operations, line: line() }));
    },
    EditPath: (target, change) => edit({ op: "edit_path", id: idOf(target, "EditPath"), edit: change }),
    MakeComponent: (target) => edit({ op: "make_component", id: idOf(target, "MakeComponent") }),
    Instantiate(master, parent, properties) {
      const { parent: into, page } = place(parent);
      const { x = 0, y = 0, ...rest } = tidy(properties || {});
      const id = call("id", "instance");
      const source = idOf(master, "Instantiate");
      if (into === null && page !== start.page) throw new Error("Instantiate works on the current page or inside a frame");
      edit({ op: "instantiate", master: source, id, parent: into, x, y });
      if (Object.keys(rest).length) edit({ op: "update", id, patch: rest });
      return id;
    },
    Override: (instance, target, patch) =>
      edit({ op: "override", id: idOf(instance, "Override"), target: idOf(target, "Override"), patch: tidy(patch) }),
    Reset: (instance, target) =>
      edit({ op: "reset", id: idOf(instance, "Reset"), target: target === undefined ? null : idOf(target, "Reset") }),
    Design: (operation) => call("design", text({ operation, line: line() })),
    Check: (root) => call("check", root === undefined ? start.page : idOf(root, "Check")),
    Play(from, steps = []) {
      if (!Array.isArray(steps)) throw new TypeError("Play needs a list of steps");
      const inputs = steps.map((step) => {
        if (["back", "leave", "release", "outside"].includes(step)) return step;
        const [kind, ...others] = Object.keys(step || {});
        const value = others.length ? undefined : step?.[kind];
        if (["click", "hover", "press", "scroll"].includes(kind) && !others.length) {
          return { [kind]: idOf(value, `A ${kind}`) };
        }
        if (["click_at", "move_to", "key", "wait", "resize"].includes(kind) && !others.length) return step;
        if (kind === "fill" && value) return { fill: { layer: idOf(value.layer, "A fill"), text: String(value.text ?? "") } };
        if (kind === "drag" && value) return { drag: { layer: idOf(value.layer, "A drag"), by: value.by } };
        if (kind === "scroll_by" && value) return { scroll_by: { layer: idOf(value.layer, "A scroll"), by: value.by } };
        throw new TypeError(
          'A step is { click: layer }, { click_at: [x, y] }, { move_to: [x, y] }, { hover: layer }, { press: layer }, "release", { drag: { layer, by: [x, y] } }, "leave", "outside", { key: "Enter" }, { fill: { layer, text } }, { wait: ms }, { scroll: layer }, { scroll_by: { layer, by: [x, y] } }, { resize: [width, height] } or "back"',
        );
      });
      return call("play", text({ start: idOf(from, "Play"), steps: inputs }));
    },
    Replay: (from) => call("replay", from === undefined ? "" : idOf(from, "Replay")),
    Materials: (asset) => call("materials", String(asset)),
    Clips: (asset) => call("clips", String(asset)),
    Icons: (query, options) => call("icons", text({ query: query || "", ...options })),
    Icon(library, name, { size = 24, color = "#18181B", ...properties } = {}) {
      return { ...call("icon", text({ library, name, size, color })), ...properties };
    },
    Call(tool, args) {
      const reply = call("call", text({ tool: String(tool), arguments: args === undefined ? {} : args }));
      if (reply.error) throw Object.assign(new Error(`${tool}: ${reply.error.message}`), { code: reply.error.code });
      return reply.ok;
    },
    After: (tool, args) => {
      bridge("after", text({ tool: String(tool), arguments: args === undefined ? {} : args }));
    },
    Detach: (instance) => edit({ op: "detach", id: idOf(instance, "Detach") }),
    AddImage(mime, data) {
      const id = call("id", "image");
      edit({ op: "put_asset", id, asset: { mime, data } });
      return id;
    },
    Command(command) {
      const copy = parse(text(command));
      if (copy.op === "create" && !copy.parent) copy.node = { page_id: start.page, ...copy.node };
      edit(copy);
      if (copy.op === "create_page") pages.add(copy.id);
      if (copy.op === "duplicate_page") pages.add(copy.new_id);
      if (copy.op === "delete") deleted.add(copy.id);
    },
    Select(targets) {
      chosen = (Array.isArray(targets) ? targets : [targets]).map((item) => idOf(item, "Select"));
    },
    Path,
    Random(seed) {
      let state = Math.trunc(Number(seed)) >>> 0;
      return () => {
        state = (state + 0x6d2b79f5) >>> 0;
        let mixed = Math.imul(state ^ (state >>> 15), state | 1);
        mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), mixed | 61);
        return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
      };
    },
    Print(...values) {
      bridge("log", values.map((value) => (typeof value === "string" ? value : text(value) ?? String(value))).join(" "));
    },
  };

  // The same inputs should always draw the same picture.
  Math.random = api.Random(1);

  const define = (name, value) =>
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: false });
  for (const [name, value] of Object.entries(api)) define(name, value);
  define("console", { log: api.Print, info: api.Print, warn: api.Print, error: api.Print });
  define(
    "ink",
    Object.freeze({
      document: start.document,
      page: start.page,
      selection: Object.freeze(start.selection),
      input: Object.freeze(start.input),
      target: start.target,
      width: start.width,
      height: start.height,
    }),
  );
  // The engine has enumerable globals of its own, such as performance.
  const builtin = new Set(Object.keys(globalThis));
  for (const [name, value] of Object.entries(start.globals)) {
    if (!Object.hasOwn(globalThis, name)) globalThis[name] = value;
  }

  const count = (layers) =>
    layers.reduce((sum, layer) => sum + 1 + (Array.isArray(layer.children) ? count(layer.children) : 0), 0);

  // Puts the layers a script returned into their frame.
  const generate = (layers) => {
    if (count(layers) > start.maxGenerated) throw new RangeError(`A script can return up to ${start.maxGenerated} layers`);
    let frame = start.target;
    if (frame) {
      for (const child of api.Children(frame)) api.Delete(child);
      edit({ op: "update", id: frame, patch: { script: start.script } });
    } else {
      const at = start.at ?? call("beside");
      frame = create(
        null,
        { kind: "frame", name: start.script.name, ...at, width: start.width, height: start.height, script: start.script },
        undefined,
        0,
        start.page,
      );
    }
    for (const layer of layers) create(frame, layer, undefined, 1);
    chosen = chosen || [frame];
    return frame;
  };

  return (value) => {
    const isLayer = (item) => item && typeof item === "object" && (item.kind || item.type) && !("page_id" in item);
    let frame = null;
    if (Array.isArray(value) && (start.target ? value.every(isLayer) : value.length && value.every(isLayer))) {
      frame = generate(value);
      value = null;
    }
    const globals = {};
    for (const name of Object.keys(globalThis)) {
      if (builtin.has(name)) continue;
      try {
        const kept = text(globalThis[name]);
        if (kept !== undefined && kept.length < 65536) globals[name] = parse(kept);
      } catch {
        // A value that is not plain data stays behind.
      }
    }
    const result = text(value === undefined ? null : value);
    return text({ result: result === undefined ? null : parse(result), selection: chosen, frame, globals });
  };
});
