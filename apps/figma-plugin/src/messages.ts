// What the two halves of the plugin say to each other. Only the main half can read the design, and
// only the page can reach Ink.

/** Goes up together with `VERSION` in crates/ink-pen/src/figma/live.rs. */
export const VERSION = 5;

/** What the plugin made of the edits from Ink. */
export interface Settled {
  done: { id: string; part: string }[];
  /** What Figma refused, by the name of the layer. */
  failed: { name: string; what: string }[];
}

/** What a sync that nobody pressed the button for reads: all that stays the same, or what changed in it. */
export type Live = "all" | "changed";

export interface Design {
  version: typeof VERSION;
  file: string;
  /** The same for every design from this file. */
  fileId: string;
  page: string;
  pageId: string;
  /** Ink's ID of a page that began there. */
  pageInk?: string;
  layers: object[];
  /** Every layer directly on the page, from back to front, when `layers` has only some of them. */
  order?: { id: string; ink?: string }[];
  /** Base64 by Figma's image hash. */
  images: Record<string, string>;
  /** Ink's IDs of the images that came from there, by Figma's hash. */
  imageNames: Record<string, string>;
  /** What the page shows in place of the fonts from Ink that Figma doesn't have, by their names. */
  fonts: Record<string, string>;
  /** Only when Ink answered the last one with edits, and the plugin is done with them. */
  settled?: Settled;
  live?: Live;
}

/** An image from Ink in a form that Figma can read. */
export interface Picture {
  id: string;
  bytes: Uint8Array;
}

export type FromMain =
  /** What Ink has to know about the file before it gives a page to it. */
  | { type: "file"; file: string; fileId: string; pages: string[] }
  | { type: "start"; token: string | null }
  | { type: "selection"; count: number }
  | { type: "design"; design: Design }
  /** Someone edited the page that was synced last. */
  | { type: "changed" }
  /** There was nothing new to read after all. */
  | { type: "same" }
  | { type: "failed"; message: string };

export type FromPage =
  | { type: "ready" }
  | { type: "read"; live?: Live }
  /** Someone wants the page that is open in Ink. */
  | { type: "get" }
  /** Shows the page that Ink's one goes to, and reads it. */
  | { type: "open"; page: string; name: string; isNew: boolean }
  | { type: "write"; edits: unknown[]; images: Picture[]; live?: Live }
  | { type: "token"; token: string | null };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/** What the list says of a font that Figma doesn't have. */
export function otherFont(shown: string): string {
  return `Figma doesn’t have this font and shows ${shown}`;
}

export function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
