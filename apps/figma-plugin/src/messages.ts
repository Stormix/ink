// What the two halves of the plugin say to each other. Only the main half can read the design, and
// only the page can reach Ink.

/** Goes up together with `VERSION` in crates/ink-pen/src/figma/live.rs. */
export const VERSION = 4;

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
  layers: object[];
  /** Every layer directly on the page, from back to front, when `layers` has only some of them. */
  order?: { id: string; ink?: string }[];
  /** Base64 by Figma's image hash. */
  images: Record<string, string>;
  /** Only when Ink answered the last one with edits, and the plugin is done with them. */
  settled?: Settled;
  live?: Live;
}

export type FromMain =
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
  | { type: "write"; edits: unknown[]; live?: Live }
  | { type: "token"; token: string | null };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
