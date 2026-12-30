import { Reader } from "./layers";
import { type Design, type FromMain, type FromPage, VERSION, describe, isRecord } from "./messages";

const TOKEN = "token";
const FILE = "file";

function send(message: FromMain) {
  figma.ui.postMessage(message);
}

function isFromPage(value: unknown): value is FromPage {
  if (!isRecord(value)) return false;
  switch (value.type) {
    case "ready":
    case "read":
      return true;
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

async function read(): Promise<Design> {
  // Someone can go to another page while the images load.
  const page = figma.currentPage;
  const nodes = chosen();
  const about = {
    file: figma.root.name,
    fileId: fileId(),
    page: page.name,
    pageId: page.id,
    order: nodes.length < page.children.length ? page.children.map((node) => node.id) : undefined,
  };
  const reader = new Reader();
  const layers = nodes.map((node) => reader.read(node));
  const images: Record<string, string> = {};
  await Promise.all(
    [...reader.images].map(async (hash) => {
      const image = figma.getImageByHash(hash);
      // Ink names the layers whose image is missing.
      if (image) images[hash] = figma.base64Encode(await image.getBytesAsync());
    }),
  );
  return { version: VERSION, ...about, layers, images };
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
    case "read":
      return send({ type: "design", design: await read() });
    case "token":
      return figma.clientStorage.setAsync(TOKEN, message.token);
  }
}

figma.showUI(__html__, { width: 280, height: 232, themeColors: true });
figma.on("selectionchange", selected);
figma.on("currentpagechange", selected);
figma.ui.onmessage = (message: unknown) => {
  if (!isFromPage(message)) return;
  handle(message).catch((error: unknown) => send({ type: "failed", message: describe(error) }));
};
