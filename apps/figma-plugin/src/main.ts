import { Reader } from "./layers";
import { type Design, type FromMain, type FromPage, VERSION, describe, isRecord } from "./messages";

const TOKEN = "token";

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

/** The selection from back to front, or everything on the page without one. */
function chosen(): readonly SceneNode[] {
  const { selection, children } = figma.currentPage;
  if (selection.length === 0) return children;
  const parent = selection[0]?.parent;
  if (!parent || selection.some((node) => node.parent !== parent)) return selection;
  const order = new Map(parent.children.map((node, index) => [node.id, index]));
  return [...selection].sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
}

async function read(): Promise<Design> {
  const file = figma.root.name;
  const page = figma.currentPage.name;
  const reader = new Reader();
  const layers = chosen().map((node) => reader.read(node));
  const images: Record<string, string> = {};
  await Promise.all(
    [...reader.images].map(async (hash) => {
      const image = figma.getImageByHash(hash);
      // Ink names the layers whose image is missing.
      if (image) images[hash] = figma.base64Encode(await image.getBytesAsync());
    }),
  );
  return { version: VERSION, file, page, layers, images };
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
