// What the two halves of the plugin say to each other. Only the main half can read the design, and
// only the page can reach Ink.

/** Goes up together with `VERSION` in crates/ink-pen/src/figma/live.rs. */
export const VERSION = 3;

/** What the plugin made of the edits from Ink. */
export interface Settled {
  done: { id: string; part: string }[];
  /** What Figma refused, by the name of the layer. */
  failed: { name: string; what: string }[];
}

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
}

export type FromMain =
  | { type: "start"; token: string | null }
  | { type: "selection"; count: number }
  | { type: "design"; design: Design }
  | { type: "failed"; message: string };

export type FromPage = { type: "ready" } | { type: "read" } | { type: "write"; edits: unknown[] } | { type: "token"; token: string | null };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
