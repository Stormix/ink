// Turns images from Ink into ones that Figma takes. It reads no WebP, and nothing larger than 4096
// pixels on a side.

import { type Picture, isRecord } from "./messages";

const LONGEST = 4096;
const READABLE = ["image/png", "image/jpeg"];

export async function pictures(sent: unknown): Promise<Picture[]> {
  if (!isRecord(sent)) return [];
  const made = Object.entries(sent).map(async ([id, image]) => {
    if (!isRecord(image) || typeof image.mime !== "string" || typeof image.data !== "string") return undefined;
    const bytes = Uint8Array.from(atob(image.data), (letter) => letter.charCodeAt(0));
    try {
      return { id, bytes: await fit(bytes, image.mime) };
    } catch {
      // Figma names the layer that misses it.
      return undefined;
    }
  });
  return (await Promise.all(made)).filter((picture) => picture !== undefined);
}

async function fit(bytes: Uint8Array<ArrayBuffer>, mime: string): Promise<Uint8Array> {
  const bitmap = await createImageBitmap(new Blob([bytes], { type: mime }));
  const scale = Math.min(1, LONGEST / Math.max(bitmap.width, bitmap.height));
  if (scale === 1 && READABLE.includes(mime)) return bytes;
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  const context = canvas.getContext("2d");
  if (!context) throw new Error("This window can’t draw");
  context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("The image is too large");
  return new Uint8Array(await blob.arrayBuffer());
}
