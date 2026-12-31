// Reads what Ink sent without trusting it.

import { isRecord } from "./messages";

type Json = Record<string, unknown>;

export function record(value: unknown): Json {
  if (!isRecord(value)) throw new Error("Ink sent an edit without its details");
  return value;
}

export function list(value: unknown): unknown[] {
  if (!Array.isArray(value)) throw new Error("Ink sent an edit without a list");
  return value;
}

export function number(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error("Ink sent an edit without a number");
  return value;
}

export function string(value: unknown): string {
  if (typeof value !== "string") throw new Error("Ink sent an edit without its text");
  return value;
}

export function maybe<T>(value: unknown, read: (value: unknown) => T): T | null {
  return value === null || value === undefined ? null : read(value);
}

export function oneOf<const T extends string>(value: unknown, known: readonly T[]): T {
  const found = known.find((option) => option === value);
  if (found === undefined) throw new Error(`Ink sent ${String(value)}, which this plugin does not know`);
  return found;
}

export function matrix(value: unknown): Transform {
  const [first, second] = list(value).map((row) => list(row).map(number));
  const [a = 1, c = 0, x = 0] = first ?? [];
  const [b = 0, d = 1, y = 0] = second ?? [];
  return [
    [a, c, x],
    [b, d, y],
  ];
}
