import { type Design, type FromMain, type FromPage, describe, isRecord } from "./messages";

const INK = "http://localhost:47615";
/** How often to look whether someone pressed Allow. */
const LOOK = 500;

function element<T extends HTMLElement>(id: string, kind: { new (): T }): T {
  const found = document.getElementById(id);
  if (!(found instanceof kind)) throw new Error(`The page has no ${id}`);
  return found;
}

const title = element("title", HTMLParagraphElement);
const number = element("number", HTMLParagraphElement);
const hint = element("hint", HTMLParagraphElement);
const stays = element("stays", HTMLUListElement);
const more = element("more", HTMLParagraphElement);
const notes = element("notes", HTMLUListElement);
const button = element("send", HTMLButtonElement);

let token: string | null = null;
let selected = 0;

/** An answer from Ink that is not a success. */
class Refused extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

function send(message: FromPage) {
  parent.postMessage({ pluginMessage: message }, "*");
}

interface View {
  title: string;
  hint?: string;
  number?: number;
  /** What the hint introduces. */
  stays?: string[];
  more?: string;
  notes?: string[];
  isError?: boolean;
  isBusy?: boolean;
}

function fill(list: HTMLUListElement, lines: string[] = []) {
  list.replaceChildren(
    ...lines.map((line) => {
      const item = document.createElement("li");
      item.textContent = line;
      return item;
    }),
  );
}

function show(view: View) {
  title.textContent = view.title;
  title.classList.toggle("error", view.isError ?? false);
  hint.textContent = view.hint ?? "";
  number.textContent = view.number === undefined ? "" : String(view.number);
  fill(stays, view.stays);
  more.textContent = view.more ?? "";
  fill(notes, view.notes);
  button.disabled = view.isBusy ?? false;
}

function count(number: number, thing: string): string {
  return `${number} ${thing}${number === 1 ? "" : "s"}`;
}

function showSelection() {
  show({
    title: selected === 0 ? "Whole page" : `${count(selected, "layer")} selected`,
    hint: selected === 0 ? "Changes go both ways. Select layers to sync only their frames." : "Syncs the whole frames around them, both ways.",
  });
}

async function ask(path: string, body?: object): Promise<Record<string, unknown>> {
  let response: Response;
  try {
    response = await fetch(INK + path, {
      method: body ? "POST" : "GET",
      headers: token === null ? {} : { Authorization: `Bearer ${token}` },
      body: body && JSON.stringify(body),
    });
  } catch {
    // The browser does not say more than that nobody answered.
    throw new Error("Ink didn’t answer. Open Ink and try again.");
  }
  const answer: unknown = await response.json();
  if (!isRecord(answer)) throw new Error("Ink gave an answer that this plugin can’t read");
  if (!response.ok) {
    const reason = typeof answer.error === "string" ? answer.error : `Ink answered ${response.status}`;
    throw new Refused(response.status, reason);
  }
  return answer;
}

function keep(next: string | null) {
  token = next;
  send({ type: "token", token });
}

function fail(error: unknown) {
  // Someone disconnected the plugin in Ink, so the next try asks again.
  if (error instanceof Refused && error.status === 401) keep(null);
  show({ title: describe(error), isError: true });
}

/** Asks Ink once whether this plugin may send. Later the token answers that. */
async function pair(file: string) {
  if (token !== null) {
    const { connected } = await ask("/status");
    if (connected === true) return;
    keep(null);
  }
  const { request, number: shown } = await ask("/ask", { file });
  if (typeof request !== "string" || typeof shown !== "number") {
    throw new Error("Ink gave an answer that this plugin can’t read");
  }
  show({ title: "Check the number in Ink", number: shown, hint: "Press Allow only if the numbers match.", isBusy: true });
  while (token === null) {
    await new Promise((resolve) => setTimeout(resolve, LOOK));
    const answer = await ask("/connect", { request });
    if (answer.waiting === true) continue;
    if (typeof answer.token !== "string") throw new Error("Ink gave an answer that this plugin can’t read");
    keep(answer.token);
  }
}

/** What Ink said to the first half of a sync, while Figma makes the edits. */
let first: Record<string, unknown> | undefined;

function amount(value: unknown): number {
  return typeof value === "number" ? value : 0;
}

/** Each layer once, with everything that is only in Ink. */
function listed(value: unknown): string[] {
  const layers = new Map<string, string[]>();
  for (const stay of Array.isArray(value) ? value : []) {
    if (!isRecord(stay) || typeof stay.name !== "string" || typeof stay.what !== "string") continue;
    layers.set(stay.name, [...(layers.get(stay.name) ?? []), stay.what]);
  }
  return [...layers].map(([name, what]) => `${name}: ${what.join(", ")}`);
}

async function deliver(design: Design) {
  if (design.settled === undefined) {
    first = undefined;
    show({ title: "Looking for Ink…", isBusy: true });
    await pair(design.file);
  }
  show({ title: "Syncing…", isBusy: true });
  const answer = await ask("/sync", design);
  if (design.settled === undefined && Array.isArray(answer.edits) && answer.edits.length > 0) {
    first = answer;
    // Figma makes them and comes back here with how that went.
    return send({ type: "write", edits: answer.edits });
  }
  const changes = Array.isArray(answer.notes)
    ? answer.notes.filter((note): note is string => typeof note === "string")
    : [];
  const questions = amount(answer.questions);
  // The second half brings what Figma did by itself, such as a text layer named after its new words.
  const got = amount((first ?? answer).changes);
  const gave = design.settled?.done.length ?? 0;
  const lines = [];
  if (answer.updated !== true) lines.push("Ink opened a new design.");
  else if (got + gave === 0 && questions === 0) lines.push("Nothing new on either side.");
  else {
    if (got > 0) lines.push(`Ink got ${count(got, "change")}.`);
    if (gave > 0) lines.push(`Figma got ${count(gave, "change")}.`);
  }
  if (questions > 0) {
    const things = questions === 1 ? "1 thing" : `${questions} things`;
    lines.push(`${things} changed on both sides. Choose in Ink.`);
  }
  const only = listed(answer.stays);
  if (only.length > 0) lines.push("These stay only in Ink:");
  show({
    title: "Synced with Ink",
    hint: lines.join(" "),
    stays: only,
    more: changes.length > 0 ? "Ink shows these differently:" : "",
    notes: changes,
  });
}

// Figma is the only one who can send messages to this page.
function isFromMain(value: unknown): value is FromMain {
  return isRecord(value) && typeof value.type === "string";
}

function receive(message: FromMain) {
  switch (message.type) {
    case "start":
      token = message.token;
      return showSelection();
    case "selection":
      selected = message.count;
      if (!button.disabled) showSelection();
      return;
    case "design":
      deliver(message.design).catch(fail);
      return;
    case "failed":
      fail(new Error(message.message));
  }
}

window.addEventListener("message", (event: MessageEvent<unknown>) => {
  const message = isRecord(event.data) ? event.data.pluginMessage : undefined;
  if (isFromMain(message)) receive(message);
});
button.addEventListener("click", () => {
  // Clearing the selection while pairing would otherwise send the whole page.
  show({ title: "Reading the design…", isBusy: true });
  send({ type: "read" });
});
button.disabled = true;
send({ type: "ready" });
