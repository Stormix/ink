import { Reader } from "./layers";
import { type Design, type FromMain, type FromPage, type Live, VERSION, describe, isRecord } from "./messages";
import { inkId } from "./names";
import { Watcher } from "./watcher";
import { Writer } from "./writer";

const TOKEN = "token";
const FILE = "file";

function send(message: FromMain) {
  figma.ui.postMessage(message);
}

function isLive(value: unknown): value is Live | undefined {
  return value === undefined || value === "all" || value === "changed";
}

function isFromPage(value: unknown): value is FromPage {
  if (!isRecord(value)) return false;
  switch (value.type) {
    case "ready":
      return true;
    case "read":
      return isLive(value.live);
    case "write":
      return Array.isArray(value.edits) && isLive(value.live);
    case "token":
      return value.token === null || typeof value.token === "string";
    default:
      return false;
  }
}

/** Figma keeps the ID of a file to itself, so the plugin leaves one of its own in it. */
function fileId(): string {
  const known = figma.root.getPluginData(FILE);
  if (known) return known;
  const letters = "abcdefghijklmnopqrstuvwxyz0123456789";
  const made = Array.from({ length: 24 }, () => letters[Math.floor(Math.random() * letters.length)]).join("");
  figma.root.setPluginData(FILE, made);
  return made;
}

/** What is directly on the page and has something selected in it, or everything without a selection. */
function chosen(): readonly SceneNode[] {
  const { selection, children } = figma.currentPage;
  // A mask takes in the layers above it, so they only make sense together.
  if (selection.length === 0 || children.some((node) => "isMask" in node && node.isMask)) return children;
  const selected = new Set<string>();
  for (const node of selection) {
    let at: BaseNode = node;
    while (at.parent && at.parent.id !== figma.currentPage.id) at = at.parent;
    selected.add(at.id);
  }
  return children.filter((node) => selected.has(node.id));
}

/** What Ink got last. Its edits are about that. */
interface Last {
  page: PageNode;
  roots: string[];
  images: Record<string, string>;
  /** Each layer the way Ink knows it. */
  layers: Map<string, string>;
}

let last: Last | undefined;

/** What the button synced, and what stays the same from then on. */
interface Scope {
  page: PageNode;
  /** The layers directly on the page, or all of them, also later ones. */
  ids: ReadonlySet<string> | "all";
}

let scope: Scope | undefined;
/** How each layer directly on the page was sent last, to tell an edit from Ink's own echo. */
const sent = new Map<string, string>();
let sentOrder = "";
/** Base64 by Figma's image hash. Encoding them for every edit would take long. */
let encoded: Record<string, string> = {};
const watcher = new Watcher(() => send({ type: "changed" }));

function orderOf(page: PageNode): string {
  return page.children.map((node) => node.id).join();
}

async function read(page: PageNode, nodes: readonly SceneNode[], images: Record<string, string>): Promise<Design> {
  const about = {
    file: figma.root.name,
    fileId: fileId(),
    page: page.name,
    pageId: page.id,
    order: nodes.length < page.children.length ? page.children.map((node) => ({ id: node.id, ink: inkId(node) })) : undefined,
  };
  const reader = new Reader();
  const layers = nodes.map((node) => {
    const layer = reader.read(node);
    sent.set(node.id, JSON.stringify(layer));
    watcher.remember(node);
    return layer;
  });
  sentOrder = orderOf(page);
  const known = new Map<string, string>();
  const see = (node: SceneNode) => {
    known.set(node.id, JSON.stringify(reader.own(node)));
    if ("children" in node) node.children.forEach(see);
  };
  nodes.forEach(see);
  last = { page, roots: nodes.map((node) => node.id), images, layers: known };
  await Promise.all(
    [...reader.images].map(async (hash) => {
      if (hash in images) return;
      const known = encoded[hash];
      if (known !== undefined) {
        images[hash] = known;
        return;
      }
      const image = figma.getImageByHash(hash);
      // Ink names the layers whose image is missing.
      if (image) images[hash] = encoded[hash] = figma.base64Encode(await image.getBytesAsync());
    }),
  );
  return { version: VERSION, ...about, layers, images };
}

/** Reads what the button asks for, and keeps an eye on it from then on. */
async function start(): Promise<Design> {
  // Someone can go to another page while the images load.
  const page = figma.currentPage;
  const nodes = chosen();
  scope = { page, ids: nodes.length === page.children.length ? "all" : new Set(nodes.map((node) => node.id)) };
  sent.clear();
  encoded = {};
  watcher.follow(page);
  return read(page, nodes, {});
}

/** Reads what stays the same again. Nothing when it is as Ink knows it. */
async function again(live: Live): Promise<Design | undefined> {
  if (!scope) throw new Error("Sync again first");
  const { page, ids } = scope;
  if (page.removed) throw new Error("The page that was synced is gone");
  const changed = watcher.take();
  const nodes = page.children.filter((node) => ids === "all" || ids.has(node.id));
  if (nodes.length === 0) return undefined;
  if (live === "all") return { ...(await read(page, nodes, {})), live };
  const reader = new Reader();
  const isNew = (node: SceneNode) =>
    (changed === "all" || changed.has(node.id)) && sent.get(node.id) !== JSON.stringify(reader.read(node));
  const edited = nodes.filter(isNew);
  if (edited.length === 0 && sentOrder === orderOf(page)) return undefined;
  // Any layer will do when only the order is new, or when one is gone.
  return { ...(await read(page, edited.length > 0 ? edited : nodes.slice(0, 1), {})), live };
}

/** Makes the edits that Ink answered with, and reads the same layers again. */
async function write(edits: unknown[]): Promise<Design> {
  if (!last) throw new Error("Sync again first");
  const { page, roots, images, layers } = last;
  const reader = new Reader();
  const writer = new Writer(page.id, (node) => layers.get(node.id) === JSON.stringify(reader.own(node)));
  const settled = await writer.apply(edits);
  // All of it is one step to undo.
  if (settled.done.length > 0) figma.commitUndo();
  const ids = new Set([...roots, ...writer.roots]);
  const nodes = page.children.filter((node) => ids.has(node.id));
  return { ...(await read(page, nodes, images)), settled };
}

function selected() {
  send({ type: "selection", count: figma.currentPage.selection.length });
}

async function handle(message: FromPage) {
  switch (message.type) {
    case "ready": {
      const token: unknown = await figma.clientStorage.getAsync(TOKEN);
      send({ type: "start", token: typeof token === "string" ? token : null });
      return selected();
    }
    case "read": {
      const design = message.live ? await again(message.live) : await start();
      return send(design ? { type: "design", design } : { type: "same" });
    }
    case "write":
      return send({ type: "design", design: { ...(await write(message.edits)), live: message.live } });
    case "token":
      return figma.clientStorage.setAsync(TOKEN, message.token);
  }
}

figma.showUI(__html__, { width: 280, height: 272, themeColors: true });
figma.on("selectionchange", selected);
figma.on("currentpagechange", selected);
figma.ui.onmessage = (message: unknown) => {
  if (!isFromPage(message)) return;
  handle(message).catch((error: unknown) => send({ type: "failed", message: describe(error) }));
};
