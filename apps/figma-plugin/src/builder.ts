// Makes the layers of a page that began in Ink, as crates/ink-pen/src/figma/full.rs describes them.

import { list, matrix, maybe, number, oneOf, record, string } from "./json";
import { inkId, keepFonts, keepInkId, keepKind } from "./names";
import { type FontFinder, setLayout, side, solid } from "./parts";

type Json = Record<string, unknown>;

type Made = FrameNode | ComponentNode | InstanceNode | RectangleNode | EllipseNode | PolygonNode | TextNode | VectorNode;

const BLENDS = [
  "NORMAL", "DARKEN", "MULTIPLY", "COLOR_BURN", "LIGHTEN", "SCREEN", "COLOR_DODGE", "OVERLAY", "SOFT_LIGHT",
  "HARD_LIGHT", "DIFFERENCE", "EXCLUSION", "HUE", "SATURATION", "COLOR", "LUMINOSITY", "LINEAR_BURN", "LINEAR_DODGE",
] as const;

function blend(value: unknown): BlendMode {
  return BLENDS.find((known) => known === value) ?? "NORMAL";
}

export class Builder {
  constructor(
    /** Figma's IDs of the new layers, by Ink's. */
    private readonly made: Map<string, string>,
    private readonly fonts: FontFinder,
    /** Figma's hashes of the images, by Ink's ID. */
    private readonly images: ReadonlyMap<string, string>,
  ) {}

  /** The components that the instances in a layer show, which Figma only finds ahead of time. */
  private readonly components = new Map<string, ComponentNode>();

  /** Loads what Figma wants to have before the first edit. */
  async prepare(layer: Json): Promise<void> {
    const text = maybe(layer.text, record);
    if (text) {
      await this.fonts.load(text, true);
      for (const span of list(text.spans)) await this.fonts.load(record(span), true);
    }
    const master = maybe(layer.master, string);
    // One that Figma has since an earlier sync. Those that come now are added as they are made.
    if (master !== null && !this.components.has(master)) {
      const made = figma.currentPage.findOne((node) => node.type === "COMPONENT" && inkId(node) === master);
      if (made?.type === "COMPONENT") this.components.set(master, made);
    }
    for (const child of list(layer.children ?? [])) await this.prepare(record(child));
  }

  /** Makes a layer with everything in it, or nothing when some of it goes wrong. */
  build(layer: Json, parent: BaseNode & ChildrenMixin, index: number): SceneNode {
    const isArranged = "layoutMode" in parent && parent.layoutMode !== "NONE";
    const node = layer.type === "GROUP" ? this.group(layer, parent, index) : this.single(layer, parent, index, isArranged);
    node.name = string(layer.name);
    if ("opacity" in node) {
      node.opacity = number(layer.opacity);
      const mode = blend(layer.blend);
      if (mode !== "NORMAL") node.blendMode = mode;
    }
    node.visible = layer.visible === true;
    node.locked = layer.locked === true;
    const id = maybe(layer.id, string);
    if (id !== null) {
      keepInkId(node, id);
      this.made.set(id, node.id);
      if (node.type === "COMPONENT") this.components.set(id, node);
    }
    return node;
  }

  /** Figma makes groups around layers that are there, so these start on the page in the group's own space. */
  private group(layer: Json, parent: BaseNode & ChildrenMixin, index: number): GroupNode {
    const children: SceneNode[] = [];
    try {
      for (const child of list(layer.children)) {
        children.push(this.build(record(child), figma.currentPage, figma.currentPage.children.length));
      }
      const node = figma.group(children, figma.currentPage);
      // The group starts at its first layer in Figma, and can have room before it in Ink.
      const { x, y } = node;
      parent.insertChild(index, node);
      const isArranged = "layoutMode" in parent && parent.layoutMode !== "NONE";
      const isAbsolute = isArranged && layer.absolute === true;
      if (isAbsolute) node.layoutPositioning = "ABSOLUTE";
      if (!isArranged || isAbsolute) {
        const [[a, c, left], [b, d, top]] = matrix(layer.transform);
        node.relativeTransform = [
          [a, c, a * x + c * y + left],
          [b, d, b * x + d * y + top],
        ];
      }
      return node;
    } catch (error) {
      for (const child of children) if (!child.removed) child.remove();
      throw error;
    }
  }

  private single(layer: Json, parent: BaseNode & ChildrenMixin, index: number, isArranged: boolean): Made {
    const node = this.make(layer);
    try {
      parent.insertChild(index, node);
      const isCopy = node.type === "INSTANCE";
      const keeps = isCopy ? "INSTANCE" : maybe(layer.keeps, string);
      if (keeps !== null && layer.id !== null) keepKind(node, keeps);
      if (layer.type === "DRAWING" && (node.type === "FRAME" || node.type === "COMPONENT")) this.draw(node, layer);
      else if (layer.type === "VECTOR") this.vector(node, layer);
      else if (!isCopy) this.look(node, layer);
      const layout = isCopy ? null : maybe(layer.layout, record);
      if (layout && (node.type === "FRAME" || node.type === "COMPONENT")) setLayout(node, layout);
      const text = maybe(layer.text, record);
      if (node.type === "TEXT" && text) this.write(node, text);

      const isAbsolute = isArranged && layer.absolute === true;
      if (isAbsolute) node.layoutPositioning = "ABSOLUTE";
      // A drawn path already has its size, and another would only bend it by what is rounded.
      if (node.type !== "VECTOR") this.resize(node, side(layer.width), side(layer.height));
      if (node.type === "TEXT" && text) {
        node.textAutoResize = oneOf(text.resize, ["WIDTH_AND_HEIGHT", "HEIGHT", "NONE"]);
      }
      if ((node.type === "FRAME" || node.type === "COMPONENT") && layer.children !== undefined) {
        for (const child of list(layer.children)) this.build(record(child), node, node.children.length);
      }
      if (node.type === "INSTANCE") this.adjust(node, layer);
      this.size(node, layer, isArranged, isAbsolute);
      if (!isArranged || isAbsolute) node.relativeTransform = matrix(layer.transform);
    } catch (error) {
      node.remove();
      throw error;
    }
    return node;
  }

  private make(layer: Json): Made {
    const master = maybe(layer.master, string);
    const component = master === null ? undefined : this.components.get(master);
    if (component && !component.removed) return component.createInstance();
    switch (oneOf(layer.type, ["FRAME", "DRAWING", "RECTANGLE", "ELLIPSE", "POLYGON", "TEXT", "VECTOR"])) {
      case "FRAME":
        return layer.component === true ? figma.createComponent() : figma.createFrame();
      case "DRAWING":
        return figma.createFrame();
      case "RECTANGLE":
        return figma.createRectangle();
      case "ELLIPSE":
        return figma.createEllipse();
      case "POLYGON":
        return figma.createPolygon();
      case "TEXT":
        return figma.createText();
      case "VECTOR":
        return layer.keeps === "ICON" ? figma.createFrame() : figma.createVector();
    }
  }

  private resize(node: Made, width: number, height: number) {
    if (Math.abs(node.width - width) > 0.001 || Math.abs(node.height - height) > 0.001) {
      node.resizeWithoutConstraints(width, height);
    }
  }

  private size(node: Made, layer: Json, isArranged: boolean, isAbsolute: boolean) {
    const [across, down] = list(layer.sizing).map((mode) => oneOf(mode, ["FIXED", "HUG", "FILL"]));
    const isOwn = "layoutMode" in node && node.layoutMode !== "NONE";
    // Only layers in a layout, and frames that have one, can size themselves.
    const can = (mode: "FIXED" | "HUG" | "FILL" | undefined) =>
      (mode === "FILL" && isArranged && !isAbsolute) || (mode === "HUG" && isOwn);
    if (isOwn || isArranged) {
      const limits = list(layer.limits).map((limit) => maybe(limit, number));
      const [minWidth = null, maxWidth = null, minHeight = null, maxHeight = null] = limits;
      if (minWidth !== null) node.minWidth = minWidth;
      if (maxWidth !== null) node.maxWidth = Math.max(0.01, maxWidth);
      if (minHeight !== null) node.minHeight = minHeight;
      if (maxHeight !== null) node.maxHeight = Math.max(0.01, maxHeight);
    }
    if (across && can(across)) node.layoutSizingHorizontal = across;
    if (down && can(down)) node.layoutSizingVertical = down;
  }

  // Looks

  private look(node: Exclude<Made, InstanceNode>, layer: Json) {
    node.fills = list(layer.fills).map((paint) => this.paint(paint));
    this.stroke(node, layer);
    node.effects = list(layer.effects).map(effect);
    if (node.type === "FRAME" || node.type === "COMPONENT") node.clipsContent = layer.clip === true;
    if (node.type === "FRAME" || node.type === "COMPONENT" || node.type === "RECTANGLE") {
      const [topLeft = 0, topRight = 0, bottomRight = 0, bottomLeft = 0] = list(layer.corners).map(number);
      node.topLeftRadius = topLeft;
      node.topRightRadius = topRight;
      node.bottomRightRadius = bottomRight;
      node.bottomLeftRadius = bottomLeft;
      node.cornerSmoothing = number(layer.smoothing);
    }
    if (node.type === "POLYGON") {
      node.pointCount = number(layer.sides);
      node.cornerRadius = number(layer.radius);
    }
    const arc = maybe(layer.arc, record);
    if (node.type === "ELLIPSE" && arc) {
      node.arcData = {
        startingAngle: number(arc.startingAngle),
        endingAngle: number(arc.endingAngle),
        innerRadius: number(arc.innerRadius),
      };
    }
  }

  private stroke(node: Exclude<Made, InstanceNode>, layer: Json) {
    const stroke = maybe(layer.strokes, record);
    if (!stroke) {
      // Figma starts a path with a black one.
      node.strokes = [];
      return;
    }
    node.strokes = list(stroke.paints).map((paint) => this.paint(paint));
    node.strokeWeight = number(stroke.width);
    node.strokeAlign = oneOf(stroke.align, ["INSIDE", "CENTER", "OUTSIDE"]);
    node.strokeJoin = oneOf(stroke.join, ["MITER", "ROUND", "BEVEL"]);
    if (node.type !== "TEXT") node.strokeCap = oneOf(stroke.cap, ["NONE", "ROUND", "SQUARE"]);
    const dashes = list(stroke.dashes).map(number);
    if (dashes.length > 0) node.dashPattern = dashes;
    const sides = maybe(stroke.sides, list);
    if (sides && (node.type === "FRAME" || node.type === "COMPONENT" || node.type === "RECTANGLE")) {
      const [top = 0, right = 0, bottom = 0, left = 0] = sides.map(number);
      node.strokeTopWeight = top;
      node.strokeRightWeight = right;
      node.strokeBottomWeight = bottom;
      node.strokeLeftWeight = left;
    }
  }

  private paint(value: unknown): Paint {
    const paint = record(value);
    const mix = { opacity: number(paint.opacity), visible: paint.visible === true, blendMode: blend(paint.blend) };
    if (paint.type === undefined) return { ...solid(paint), blendMode: mix.blendMode };
    if (paint.type === "IMAGE") {
      const id = string(paint.asset);
      const imageHash = this.images.get(id);
      if (imageHash === undefined) throw new Error("Figma can’t read its image");
      const scaleMode = oneOf(paint.mode, ["FILL", "FIT", "CROP"]);
      const transform = maybe(paint.transform, matrix);
      return { type: "IMAGE", imageHash, scaleMode, ...(transform ? { imageTransform: transform } : {}), ...mix };
    }
    return {
      type: oneOf(paint.type, ["GRADIENT_LINEAR", "GRADIENT_RADIAL", "GRADIENT_ANGULAR", "GRADIENT_DIAMOND"]),
      gradientTransform: matrix(paint.transform),
      gradientStops: list(paint.stops).map((stop) => {
        const { position, color } = record(stop);
        return { position: number(position), color: rgba(color) };
      }),
      ...mix,
    };
  }

  private vector(node: Made, layer: Json) {
    const [x = 0, y = 0] = list(layer.at).map(number);
    const path = node.type === "VECTOR" ? node : figma.createVector();
    if (node.type === "FRAME") {
      // Figma fits a path to its outline, so the room around an icon is a frame.
      node.fills = [];
      node.clipsContent = false;
      node.appendChild(path);
      path.name = string(layer.name);
      path.constraints = { horizontal: "SCALE", vertical: "SCALE" };
    }
    path.vectorPaths = list(layer.paths).map((value) => {
      const { windingRule, data } = record(value);
      return { windingRule: oneOf(windingRule, ["NONZERO", "EVENODD"]), data: string(data) };
    });
    this.look(path, layer);
    if (node.type !== "FRAME") return;
    this.resize(node, side(layer.width), side(layer.height));
    path.x = x;
    path.y = y;
  }

  private draw(node: FrameNode | ComponentNode, layer: Json) {
    node.fills = [];
    node.clipsContent = false;
    this.resize(node, side(layer.width), side(layer.height));
    const drawing = figma.createNodeFromSvg(string(layer.svg));
    drawing.name = string(layer.name);
    drawing.clipsContent = false;
    node.appendChild(drawing);
    const [x = 0, y = 0] = list(layer.at).map(number);
    drawing.x = x;
    drawing.y = y;
  }

  /** Gives an instance the words, fills and visibility that it has of its own. */
  private adjust(node: InstanceNode, layer: Json) {
    const visit = (own: SceneNode, wanted: Json) => {
      if (own !== node && own.visible !== (wanted.visible === true)) own.visible = wanted.visible === true;
      const text = maybe(wanted.text, record);
      if (own.type === "TEXT" && text && own.characters !== text.characters) own.characters = string(text.characters);
      if ("fills" in own && wanted.type !== "DRAWING" && wanted.type !== "VECTOR" && own.fills !== figma.mixed) {
        const fills = list(wanted.fills ?? []).map((paint) => this.paint(paint));
        if (!isSame(own.fills, fills)) own.fills = fills;
      }
      if (wanted.children === undefined || !("children" in own)) return;
      list(wanted.children).forEach((child, index) => {
        const next = own.children[index];
        if (next) visit(next, record(child));
      });
    };
    visit(node, layer);
  }

  // Text

  private write(node: TextNode, text: Json) {
    const families = new Set([text, ...list(text.spans).map(record)].map((part) => string(part.family)));
    const others = new Map([...this.fonts.replaced].filter(([family]) => families.has(family)));
    if (others.size > 0) keepFonts(node, others);
    node.fontName = this.fonts.get(text);
    node.characters = string(text.characters);
    node.fontSize = Math.max(1, number(text.size));
    const lines = maybe(text.lineHeight, number);
    node.lineHeight = lines === null ? { unit: "AUTO" } : { unit: "PERCENT", value: lines * 100 };
    node.letterSpacing = { unit: "PIXELS", value: number(text.spacing) };
    node.textDecoration = decoration(text.decoration);
    node.paragraphSpacing = number(text.paragraphs);
    node.textAlignHorizontal = oneOf(text.align, ["LEFT", "CENTER", "RIGHT", "JUSTIFIED"]);
    node.textAlignVertical = oneOf(text.verticalAlign, ["TOP", "CENTER", "BOTTOM"]);
    const most = node.characters.length;
    const reach = (value: Json): [number, number] => [number(value.start), Math.min(most, number(value.end))];
    for (const value of list(text.spans)) {
      const span = record(value);
      const [start, end] = reach(span);
      if (start >= end) continue;
      node.setRangeFontName(start, end, this.fonts.get(span));
      node.setRangeFontSize(start, end, Math.max(1, number(span.size)));
      node.setRangeLetterSpacing(start, end, { unit: "PIXELS", value: number(span.spacing) });
      node.setRangeTextDecoration(start, end, decoration(span.decoration));
      const fill = maybe(span.fill, solid);
      if (fill) node.setRangeFills(start, end, [fill]);
    }
    for (const value of list(text.lists)) {
      const own = record(value);
      const [start, end] = reach(own);
      if (start >= end) continue;
      node.setRangeListOptions(start, end, { type: oneOf(own.type, ["ORDERED", "UNORDERED"]) });
      node.setRangeIndentation(start, end, number(own.level));
    }
    const link = maybe(text.link, string);
    if (link !== null && most > 0) node.setRangeHyperlink(0, most, { type: "URL", value: link });
  }
}

function decoration(value: unknown): TextDecoration {
  return oneOf(value, ["NONE", "UNDERLINE", "STRIKETHROUGH"]);
}

function rgba(value: unknown): RGBA {
  const { r, g, b, a } = record(value);
  return { r: number(r), g: number(g), b: number(b), a: number(a) };
}

function effect(value: unknown): Effect {
  const own = record(value);
  const visible = own.visible === true;
  const radius = number(own.radius);
  const type = oneOf(own.type, ["DROP_SHADOW", "INNER_SHADOW", "LAYER_BLUR", "BACKGROUND_BLUR"]);
  if (type === "LAYER_BLUR" || type === "BACKGROUND_BLUR") return { type, blurType: "NORMAL", visible, radius };
  const { x, y } = record(own.offset);
  const offset = { x: number(x), y: number(y) };
  return { type, visible, radius, offset, color: rgba(own.color), spread: number(own.spread), blendMode: blend(own.blend) };
}

/** Whether fills look alike. Setting equal ones would still count as a change in an instance. */
function isSame(own: readonly Paint[], wanted: readonly Paint[]): boolean {
  const near = (a: unknown, b: unknown): boolean => {
    if (typeof a === "number" && typeof b === "number") return Math.abs(a - b) < 1e-4;
    if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return a === b;
    const other = record(b);
    return Object.entries(a).every(([key, value]) => !(key in other) || near(value, other[key]));
  };
  return own.length === wanted.length && wanted.every((paint, index) => near(paint, own[index]));
}
