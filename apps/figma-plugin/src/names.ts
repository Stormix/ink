// Layers that came from Ink keep the ID they have there, in the plugin's own data on the layer.

const KEY = "ink";
const KIND = "kind";
const FONTS = "fonts";
const IMAGES = "images";

function keep(node: PageNode | SceneNode, key: string, value: string) {
  // Copies of the layer take the data along, so it says whose it is.
  node.setPluginData(key, `${node.id} ${value}`);
}

function kept(node: PageNode | SceneNode, key: string): string | undefined {
  const [owner, ...rest] = node.getPluginData(key).split(" ");
  return owner === node.id && rest.length > 0 ? rest.join(" ") : undefined;
}

export function keepInkId(node: PageNode | SceneNode, id: string) {
  keep(node, KEY, id);
}

export function inkId(node: PageNode | SceneNode): string | undefined {
  return kept(node, KEY);
}

/** Makes a layer or page one of Figma's own. */
export function forgetInk(node: PageNode | SceneNode) {
  for (const key of [KEY, KIND, FONTS]) node.setPluginData(key, "");
}

/** Remembers that Ink has something else for a layer, such as an instance or an icon. */
export function keepKind(node: SceneNode, kind: string) {
  keep(node, KIND, kind);
}

export function inkKind(node: SceneNode): string | undefined {
  return kept(node, KIND);
}

/** Remembers which fonts a text has in place of the ones from Ink, by the names in Ink. */
export function keepFonts(node: TextNode, fonts: ReadonlyMap<string, string>) {
  keep(node, FONTS, [...fonts].map(([wanted, shown]) => `${shown}\t${wanted}`).join("\n"));
}

/** The fonts from Ink that texts on a page still have another one for. */
export function replacedFonts(page: PageNode): Map<string, string> {
  const fonts = new Map<string, string>();
  for (const node of page.findAllWithCriteria({ types: ["TEXT"], pluginData: { keys: [FONTS] } })) {
    const used = new Set(node.getStyledTextSegments(["fontName"]).map(({ fontName }) => fontName.family));
    for (const line of (kept(node, FONTS) ?? "").split("\n")) {
      const [shown, wanted] = line.split("\t");
      // Someone can give the text another font in Figma since.
      if (shown && wanted && used.has(shown)) fonts.set(wanted, shown);
    }
  }
  return fonts;
}

/** Ink's IDs of the images that came from there, by Figma's hash. */
export function imageNames(): Map<string, string> {
  const names = new Map<string, string>();
  for (const line of figma.root.getPluginData(IMAGES).split("\n")) {
    const [hash, ...id] = line.split(" ");
    if (hash && id.length > 0) names.set(hash, id.join(" "));
  }
  return names;
}

export function keepImageNames(names: ReadonlyMap<string, string>) {
  figma.root.setPluginData(IMAGES, [...names].map(([hash, id]) => `${hash} ${id}`).join("\n"));
}
