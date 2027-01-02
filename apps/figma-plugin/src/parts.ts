// What every new layer needs, whether it is a simple one or part of a whole page from Ink.

import { list, maybe, number, oneOf, record, string } from "./json";

type Json = Record<string, unknown>;

/** Figma has no layers without a size, apart from lines. */
export function side(value: unknown): number {
  return Math.max(0.01, number(value));
}

export function setPadding(node: FrameNode | ComponentNode | ComponentSetNode | InstanceNode, value: unknown) {
  const [top = 0, right = 0, bottom = 0, left = 0] = list(value).map(number);
  node.paddingTop = top;
  node.paddingRight = right;
  node.paddingBottom = bottom;
  node.paddingLeft = left;
}

export function setLayout(node: FrameNode | ComponentNode, layout: Json) {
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

export function solid(value: unknown): SolidPaint {
  const { color, opacity, visible } = record(value);
  const { r, g, b } = record(color);
  return {
    type: "SOLID",
    color: { r: number(r), g: number(g), b: number(b) },
    opacity: number(opacity),
    visible: visible === true,
  };
}

// Fonts

let known: Promise<Font[]> | undefined;

function fontKey(text: Json): string {
  return JSON.stringify([text.family, text.weight, text.italic]);
}

/** Finds the fonts that new texts need. */
export class FontFinder {
  private readonly found = new Map<string, FontName>();
  /** What a text gets in place of a font that Figma doesn't have. */
  readonly replaced = new Map<string, string>();

  get(text: Json): FontName {
    const found = this.found.get(fontKey(text));
    if (!found) throw new Error(`Figma doesn’t have the font ${string(text.family)}`);
    return found;
  }

  async load(text: Json, isReplaceable: boolean) {
    const key = fontKey(text);
    if (this.found.has(key)) return;
    const family = string(text.family);
    const [weight, italic] = [number(text.weight), text.italic === true];
    let font: FontName;
    try {
      font = await pick(family, weight, italic, isReplaceable);
    } catch (error) {
      if (!isReplaceable) throw error;
      font = await pick("Inter", weight, italic, true);
      this.replaced.set(family, font.family);
    }
    await figma.loadFontAsync(font);
    this.found.set(key, font);
  }
}

/** The font of a family with the weight and slant that Ink asks for, or the nearest when that will do. */
async function pick(family: string, weight: number, italic: boolean, isNearFine: boolean): Promise<FontName> {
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
  if (!best || (best.off > 50 && !isNearFine)) throw new Error(`Figma doesn’t have ${family} in ${weight}${italic ? " italic" : ""}`);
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
