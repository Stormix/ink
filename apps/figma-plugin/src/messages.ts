// What the two halves of the plugin say to each other. Only the main half can read the design, and
// only the page can reach Ink.

/** Goes up together with `VERSION` in crates/ink-pen/src/figma/live.rs. */
export const VERSION = 2;

export interface Design {
  version: typeof VERSION;
  file: string;
  /** The same for every design from this file. */
  fileId: string;
  page: string;
  pageId: string;
  layers: object[];
  /** Every layer directly on the page, from back to front, when `layers` has only some of them. */
  order?: string[];
  /** Base64 by Figma's image hash. */
  images: Record<string, string>;
}

export type FromMain =
  | { type: "start"; token: string | null }
  | { type: "selection"; count: number }
  | { type: "design"; design: Design }
  | { type: "failed"; message: string };

export type FromPage = { type: "ready" } | { type: "read" } | { type: "token"; token: string | null };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
