// Makes the edits that Ink worked out, in crates/ink-pen/src/figma/outgoing.rs. A layer that
// someone changed in Figma meanwhile is left alone, because other people work in the same file.

import { list, matrix, maybe, number, oneOf, record, string } from "./json";
import { type Settled, describe } from "./messages";
import { keepInkId } from "./names";

type Json = Record<string, unknown>;

interface Edit {
  id: string;
  /** Figma's ID of the layer, unless it is new. */
  node: string | null;
  name: string;
  part: string;
  value: Json;
}

function edit(value: unknown): Edit {
  const { id, node, name, part, value: details } = record(value);
  return { id: string(id), node: maybe(node, string), name: string(name), part: string(part), value: record(details) };
}

export class Writer {
  /** Figma's IDs of the new layers, by Ink's. */
  private readonly made = new Map<string, string>();
  private readonly fonts = new Map<string, FontName>();

  constructor(
    private readonly pageId: string,
    /** Whether a layer is still the way Ink knows it. */
    private readonly isSame: (node: SceneNode) => boolean,
  ) {}

  /** The layers it put directly on the page. */
  readonly roots: string[] = [];

  async apply(sent: unknown[]): Promise<Settled> {
    const settled: Settled = { done: [], failed: [] };
    const ready: { edit: Edit; node: SceneNode | null }[] = [];
    for (const value of sent) {
      const next = edit(value);
      try {
        // Fonts take a moment to load, so they come before the look at what changed meanwhile.
        const node = next.node === null ? null : await this.find(next.node);
        if (node?.type === "TEXT" && next.part !== "position") await loadFonts(node);
        if (next.part === "new") await this.loadFonts(record(next.value.layer));
        ready.push({ edit: next, node });
      } catch (error) {
        settled.failed.push({ name: next.name, what: describe(error) });
      }
    }
    const changed = new Set(ready.filter(({ node }) => node && !this.isSame(node)).map(({ node }) => node?.id));
    for (const { edit, node } of ready) {
      try {
        if (node && changed.has(node.id)) throw new Error("someone just changed it in Figma, so sync again");
        if (edit.part === "new") await this.create(edit.value);
        else if (node) await this.set(node, edit.part, edit.value);
        else throw new Error("Ink didn’t say which layer it means");
        settled.done.push({ id: edit.id, part: edit.part });
      } catch (error) {
        settled.failed.push({ name: edit.name, what: describe(error) });
      }
    }
    return settled;
  }

  private async find(id: string): Promise<SceneNode> {
    const node = await figma.getNodeByIdAsync(id);
    if (!node || node.removed || node.type === "PAGE" || node.type === "DOCUMENT") {
      throw new Error("not in Figma any more");
    }
    return node;
  }

  private async set(node: SceneNode, part: string, value: Json) {
    switch (part) {
      case "text":
        return setText(node, string(value.was), string(value.now));
      case "fill":
        if (!("fills" in node) || node.fills === figma.mixed) throw new Error("its fill can’t change in Figma");
        return node.setFillsAsync(paints(node.fills, value));
      case "stroke":
        if (!("strokes" in node)) throw new Error("its stroke can’t change in Figma");
        return node.setStrokesAsync(paints(node.strokes, value));
      case "spacing":
        return setSpacing(node, value);
      case "size":
        refuseFixed(node);
        return setSize(node, maybe(value.width, number), maybe(value.height, number));
      case "position": {
        refuseFixed(node);
        if (!("relativeTransform" in node)) throw new Error("it can’t move in Figma");
        // The coordinates only mean something in the frame that Ink has the layer in.
        if (frameAround(node)?.id !== (maybe(value.in, string) ?? this.pageId)) {
          throw new Error("it is in another frame in Figma");
        }
        node.relativeTransform = matrix(value.transform);
        return;
      }
      default:
        throw new Error("this plugin doesn’t know that edit, so update it");
    }
  }

  // New layers

  private async create(value: Json) {
    const layer = record(value.layer);
    const into = maybe(value.into, string);
    const parent = await figma.getNodeByIdAsync(into ?? this.pageId);
    if (!parent || !("insertChild" in parent) || parent.type === "DOCUMENT" || parent.type === "INSTANCE") {
      throw new Error("Figma can’t put layers there");
    }
    if (parent.type !== "PAGE") refuseFixed(parent);
    let index = 0;
    for (const below of list(value.above).map(string)) {
      const id = this.made.get(below) ?? below;
      const at = parent.children.findIndex((child) => child.id === id);
      if (at < 0) continue;
      index = at + 1;
      break;
    }
    const node = this.build(layer, parent, index);
    if (parent.type === "PAGE") this.roots.push(node.id);
  }

  /** Makes a layer with everything in it, or nothing when some of it goes wrong. */
  private build(layer: Json, parent: BaseNode & ChildrenMixin, index: number): SceneNode {
    const node = make(oneOf(layer.type, ["FRAME", "RECTANGLE", "ELLIPSE", "TEXT"]));
    try {
      parent.insertChild(index, node);
      this.fill(node, layer, "layoutMode" in parent && parent.layoutMode !== "NONE");
    } catch (error) {
      node.remove();
      throw error;
    }
    const id = string(layer.id);
    keepInkId(node, id);
    this.made.set(id, node.id);
    return node;
  }

  private fill(node: ReturnType<typeof make>, layer: Json, isArranged: boolean) {
    node.name = string(layer.name);
    node.visible = layer.visible === true;
    node.fills = list(layer.fills).map(solid);
    if (node.type === "FRAME") {
      node.clipsContent = layer.clip === true;
      const layout = maybe(layer.layout, record);
      if (layout) setLayout(node, layout);
    }
    if (node.type === "FRAME" || node.type === "RECTANGLE") {
      const [topLeft = 0, topRight = 0, bottomRight = 0, bottomLeft = 0] = list(layer.corners).map(number);
      node.topLeftRadius = topLeft;
      node.topRightRadius = topRight;
      node.bottomRightRadius = bottomRight;
      node.bottomLeftRadius = bottomLeft;
    }
    const text = maybe(layer.text, record);
    if (node.type === "TEXT" && text) {
      node.fontName = this.font(text);
      node.characters = string(text.characters);
      node.fontSize = Math.max(1, number(text.size));
      const lines = maybe(text.lineHeight, number);
      node.lineHeight = lines === null ? { unit: "AUTO" } : { unit: "PERCENT", value: lines * 100 };
      node.textAlignHorizontal = oneOf(text.align, ["LEFT", "CENTER", "RIGHT", "JUSTIFIED"]);
      node.textAlignVertical = oneOf(text.verticalAlign, ["TOP", "CENTER", "BOTTOM"]);
    }
    const isAbsolute = isArranged && layer.absolute === true;
    if (isAbsolute) node.layoutPositioning = "ABSOLUTE";
    node.resizeWithoutConstraints(side(layer.width), side(layer.height));
    if (node.type === "TEXT" && text) {
      node.textAutoResize = oneOf(text.resize, ["WIDTH_AND_HEIGHT", "HEIGHT", "NONE"]);
    }
    if (node.type === "FRAME") {
      list(layer.children).forEach((child, index) => this.build(record(child), node, index));
    }
    // Only layers in a layout, and frames that have one, can size themselves.
    const [across, down] = list(layer.sizing).map((mode) => oneOf(mode, ["FIXED", "HUG", "FILL"]));
    const isOwn = node.type === "FRAME" && node.layoutMode !== "NONE";
    const can = (mode: "FIXED" | "HUG" | "FILL" | undefined) =>
      (mode === "FILL" && isArranged && !isAbsolute) || (mode === "HUG" && isOwn);
    if (across && can(across)) node.layoutSizingHorizontal = across;
    if (down && can(down)) node.layoutSizingVertical = down;
    if (!isArranged || isAbsolute) node.relativeTransform = matrix(layer.transform);
  }

  // Fonts

  private font(text: Json): FontName {
    const found = this.fonts.get(fontKey(text));
    if (!found) throw new Error(`Figma doesn’t have the font ${string(text.family)}`);
    return found;
  }

  private async loadFonts(layer: Json) {
    const text = maybe(layer.text, record);
    if (text) {
      const font = await pick(string(text.family), number(text.weight), text.italic === true);
      await figma.loadFontAsync(font);
      this.fonts.set(fontKey(text), font);
    }
    for (const child of list(layer.children)) await this.loadFonts(record(child));
  }
}

function make(type: "FRAME" | "RECTANGLE" | "ELLIPSE" | "TEXT") {
  switch (type) {
    case "FRAME":
      return figma.createFrame();
    case "RECTANGLE":
      return figma.createRectangle();
    case "ELLIPSE":
      return figma.createEllipse();
    case "TEXT":
      return figma.createText();
  }
}

/** Figma has no layers without a size, apart from lines. */
function side(value: unknown): number {
  return Math.max(0.01, number(value));
}

/** Some layers get their place from something that Ink doesn't have. */
function refuseFixed(node: BaseNode) {
  if ("isMask" in node && node.isMask) throw new Error("only Figma can change a mask");
  for (let at = node.parent; at; at = at.parent) {
    if (at.type === "INSTANCE") throw new Error("it is part of a component in Figma");
  }
}

function frameAround(node: SceneNode): BaseNode | null {
  let at = node.parent;
  while (at?.type === "GROUP") at = at.parent;
  return at;
}

function setSize(node: SceneNode, width: number | null, height: number | null) {
  if (!("resizeWithoutConstraints" in node)) throw new Error("its size can’t change in Figma");
  const fits = node.type === "TEXT" ? node.textAutoResize : null;
  const least = node.type === "LINE" ? 0 : 0.01;
  node.resizeWithoutConstraints(Math.max(0.01, width ?? node.width), Math.max(least, height ?? node.height));
  // A new width should not stop a text from growing with its words.
  if (node.type === "TEXT" && fits !== null && node.textAutoResize !== fits) node.textAutoResize = fits;
}

// Layout

function setPadding(node: FrameNode | ComponentNode | ComponentSetNode | InstanceNode, value: unknown) {
  const [top = 0, right = 0, bottom = 0, left = 0] = list(value).map(number);
  node.paddingTop = top;
  node.paddingRight = right;
  node.paddingBottom = bottom;
  node.paddingLeft = left;
}

function setSpacing(node: SceneNode, value: Json) {
  const isFrame =
    node.type === "FRAME" || node.type === "COMPONENT" || node.type === "COMPONENT_SET" || node.type === "INSTANCE";
  if (!isFrame || node.layoutMode === "NONE") throw new Error("it has no auto layout in Figma");
  const gap = maybe(value.gap, number);
  const lines = maybe(value.lines, number);
  if (node.layoutMode === "GRID") {
    if (gap !== null) node.gridColumnGap = Math.max(0, gap);
    if (lines !== null) node.gridRowGap = Math.max(0, lines);
  } else {
    if (gap !== null) node.itemSpacing = gap;
    if ("lines" in value) node.counterAxisSpacing = lines;
  }
  if ("padding" in value) setPadding(node, value.padding);
}

function setLayout(node: FrameNode, layout: Json) {
  node.layoutMode = oneOf(layout.mode, ["HORIZONTAL", "VERTICAL"]);
  node.layoutSizingHorizontal = "FIXED";
  node.layoutSizingVertical = "FIXED";
  node.itemSpacing = number(layout.gap);
  setPadding(node, layout.padding);
  // Figma turns this on for new frames.
  node.strokesIncludedInLayout = layout.strokes === true;
  node.primaryAxisAlignItems = oneOf(layout.justify, ["MIN", "CENTER", "MAX", "SPACE_BETWEEN"]);
  node.counterAxisAlignItems = layout.align === "SPACE_BETWEEN" ? "MIN" : oneOf(layout.align, ["MIN", "CENTER", "MAX"]);
  // Only rows can wrap in Figma.
  if (layout.wrap === true && node.layoutMode === "HORIZONTAL") {
    node.layoutWrap = "WRAP";
    node.counterAxisSpacing = maybe(layout.lines, number);
  }
}

// Colors

function solid(value: unknown): SolidPaint {
  const { color, opacity, visible } = record(value);
  const { r, g, b } = record(color);
  return {
    type: "SOLID",
    color: { r: number(r), g: number(g), b: number(b) },
    opacity: number(opacity),
    visible: visible === true,
  };
}

function paints(own: readonly Paint[], value: Json): Paint[] {
  // Ink leaves out the kinds of paint it doesn't know, and counting would then go wrong.
  if (own.length !== number(value.count)) throw new Error("it has a paint in Figma that Ink doesn’t know");
  return list(value.paints).map((item) => {
    const kept = own[maybe(record(item).keep, number) ?? -1];
    return kept ?? solid(item);
  });
}

// Text

/** Figma only lets a plugin change a text once it has the fonts in it. */
async function loadFonts(node: TextNode) {
  const { fontName, characters } = node;
  const used =
    characters.length > 0 ? node.getRangeAllFontNames(0, characters.length) : fontName === figma.mixed ? [] : [fontName];
  await Promise.all(used.map((font) => figma.loadFontAsync(font)));
}

/** Changes only the words that are different, so the others keep their looks. */
function setText(node: SceneNode, was: string, now: string) {
  if (node.type !== "TEXT") throw new Error("it is no text in Figma");
  // Ink has the usual line break where Figma has its own.
  if (node.characters.replace(/\u2028/g, "\n") !== was) throw new Error("Figma shows its words in other letters");
  if (was.length === 0) {
    node.characters = now;
    return;
  }
  const most = Math.min(was.length, now.length);
  let start = 0;
  while (start < most && was[start] === now[start]) start++;
  let same = 0;
  while (same < most - start && was[was.length - 1 - same] === now[now.length - 1 - same]) same++;
  // Emoji are two characters that have to stay together.
  if (start > 0 && /[\uD800-\uDBFF]/.test(was[start - 1] ?? "")) start--;
  if (same > 0 && /[\uDC00-\uDFFF]/.test(was[was.length - same] ?? "")) same--;
  const [old, added] = [was.length - same, now.slice(start, now.length - same)];
  // New words look like the ones they replace, or else like the ones before them.
  if (added) node.insertCharacters(start, added, old > start || start === 0 ? "AFTER" : "BEFORE");
  if (old > start) node.deleteCharacters(start + added.length, old + added.length);
}

let known: Promise<Font[]> | undefined;

function fontKey(text: Json): string {
  return JSON.stringify([text.family, text.weight, text.italic]);
}

/** The font of a family with the weight and slant that Ink asks for. */
async function pick(family: string, weight: number, italic: boolean): Promise<FontName> {
  known ??= figma.listAvailableFontsAsync();
  const own = (await known).filter(({ fontName }) => fontName.family.toLowerCase() === family.toLowerCase());
  if (own.length === 0) throw new Error(`Figma doesn’t have the font ${family}`);
  const rated = own
    .map(({ fontName }) => {
      const style = face(fontName.style);
      return { fontName, off: Math.abs(style.weight - weight) + (style.italic === italic ? 0 : 1000) };
    })
    // Of equal ones, the shortest name is the plain one, not a condensed or display cut.
    .sort((a, b) => a.off - b.off || a.fontName.style.length - b.fontName.style.length);
  const best = rated[0];
  if (!best || best.off > 50) throw new Error(`Figma doesn’t have ${family} in ${weight}${italic ? " italic" : ""}`);
  return best.fontName;
}

/** Reads a style name such as `Semi Bold Italic` the way Ink does. */
function face(style: string): { weight: number; italic: boolean } {
  const name = style.toLowerCase().replace(/[^a-z0-9]/g, "");
  const weights: [string, number][] = [
    ["extralight", 200],
    ["ultralight", 200],
    ["extrabold", 800],
    ["ultrabold", 800],
    ["semibold", 600],
    ["demibold", 600],
    ["thin", 100],
    ["hairline", 100],
    ["light", 300],
    ["medium", 500],
    ["bold", 700],
    ["black", 900],
    ["heavy", 900],
  ];
  const weight = weights.find(([word]) => name.includes(word))?.[1] ?? 400;
  return { weight, italic: name.includes("italic") || name.includes("oblique") };
}
