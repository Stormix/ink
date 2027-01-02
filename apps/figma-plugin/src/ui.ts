import { pictures } from "./images";
import { type Design, type FromMain, type FromPage, type Live, describe, isRecord, otherFont } from "./messages";

const INK = "http://localhost:47615";
/** How often to look whether someone pressed Allow. */
const LOOK = 500;
/** Someone who drags a layer changes it many times, and Ink gets where it ends up. */
const QUIET = 400;
/** Nobody in Ink waits longer than this for an edit that goes on. */
const LONGEST = 2000;
/** How long to wait before another try when a sync doesn't work, at first and at most. */
const FIRST_RETRY = 1000;
const LAST_RETRY = 30_000;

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
const getButton = element("get", HTMLButtonElement);

let token: string | null = null;
let selected = 0;
/** Whether the design is being read or sent, or Ink's edits are being made. */
let isBusy = false;
/** Whether someone pressed the button while the last automatic sync was still going on. */
let isAsked = false;

/** A page that stays the same in Ink and Figma. */
interface Following {
  /** Ink's ID of the design. */
  design: string;
  page: string;
  /** The last revision in Ink that Figma has everything of. */
  seen: number;
  /** The last revision that Ink told about. */
  latest: number;
  /** How many questions were answered in Ink, by the last sync that took them in. */
  answers: number;
  behind: Live | undefined;
  retry: number;
  questions: number;
  stays: string[];
  notes: string[];
}

let following: Following | undefined;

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
  isWorking?: boolean;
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
  button.disabled = view.isWorking ?? false;
  button.textContent = following ? "Pause" : "Sync with Ink";
  button.classList.toggle("quiet", following !== undefined);
  getButton.disabled = view.isWorking ?? false;
  getButton.hidden = following !== undefined;
}

function count(number: number, thing: string): string {
  return `${number} ${thing}${number === 1 ? "" : "s"}`;
}

function showSelection() {
  show({
    title: selected === 0 ? "Whole page" : `${count(selected, "layer")} selected`,
    hint: selected === 0 ? "Edits go both ways while this window is open. Select layers to sync only their frames. Get from Ink brings the page that is open there." : "Syncs the whole frames around them, both ways, while this window is open.",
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
  following = undefined;
  isBusy = false;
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
  show({ title: "Check the number in Ink", number: shown, hint: "Press Allow only if the numbers match.", isWorking: true });
  while (token === null) {
    await sleep(LOOK);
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

/** Each layer once, with everything that is different in Figma. */
function listed(value: unknown): string[] {
  const layers = new Map<string, Set<string>>();
  for (const stay of Array.isArray(value) ? value : []) {
    if (!isRecord(stay) || typeof stay.name !== "string" || typeof stay.what !== "string") continue;
    layers.set(stay.name, (layers.get(stay.name) ?? new Set()).add(stay.what));
  }
  return [...layers].map(([name, what]) => `${name}: ${[...what].join(", ")}`);
}

async function deliver(design: Design) {
  if (design.settled === undefined) first = undefined;
  if (design.settled === undefined && !design.live) {
    show({ title: "Looking for Ink…", isWorking: true });
    await pair(design.file);
  }
  if (!design.live) show({ title: "Syncing…", isWorking: true });
  const answer = await ask("/sync", design);
  if (design.live) {
    if (following) learn(following, design, answer);
  } else if (design.settled === undefined) {
    start = { design: text(answer.design), revision: amount(answer.revision) };
  }
  if (design.settled === undefined && Array.isArray(answer.edits) && answer.edits.length > 0) {
    first = answer;
    // Figma makes them and comes back here with how that went.
    return send({ type: "write", edits: answer.edits, images: await pictures(answer.images), live: design.live });
  }
  isBusy = false;
  if (design.live) {
    if (following) showFollowing(following);
    return next();
  }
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
  following = {
    design: start.design,
    page: design.page,
    seen: start.revision,
    latest: start.revision,
    answers: 0,
    behind: undefined,
    retry: FIRST_RETRY,
    questions: 0,
    stays: [],
    notes: [],
  };
  // The second half only brought what Figma did by itself, unless someone edited in between.
  learn(following, design, answer);
  showFollowing(following, lines.join(" "));
  watch(following);
  next();
}

/** Where Ink was when the button's sync began to count. */
let start = { design: "", revision: 0 };

function text(value: unknown): string {
  if (typeof value !== "string") throw new Error("Ink gave an answer that this plugin can’t read");
  return value;
}

/** Keeps what one answer from Ink says about the design. */
function learn(now: Following, design: Design, answer: Record<string, unknown>) {
  const isAll = design.live !== "changed";
  // Whatever Ink changed before this sync is in its answer only when it got all the layers.
  if ((isAll && design.settled === undefined) || amount(answer.before) === now.seen) now.seen = amount(answer.revision);
  now.questions = amount(answer.questions);
  now.retry = FIRST_RETRY;
  if (!isAll) return;
  now.answers = amount(answer.answers);
  const fonts = Object.entries(design.fonts).map(([name, other]) => ({ name, what: otherFont(other) }));
  // Ink only tells of fonts right after the plugin looked for them.
  now.stays = listed([...(Array.isArray(answer.stays) ? answer.stays : []), ...fonts]);
  now.notes = Array.isArray(answer.notes) ? answer.notes.filter((note): note is string => typeof note === "string") : [];
}

function showFollowing(now: Following, news?: string) {
  const lines = [`Edits on “${now.page}” go both ways while this window is open.`];
  if (news) lines.unshift(news);
  if (now.questions > 0) {
    const things = now.questions === 1 ? "1 thing" : `${now.questions} things`;
    lines.push(`${things} changed on both sides. Choose in Ink.`);
  }
  if (now.stays.length > 0) lines.push("Figma shows these differently:");
  show({
    title: "In sync with Ink",
    hint: lines.join(" "),
    stays: now.stays,
    more: now.notes.length > 0 ? "Ink shows these differently:" : "",
    notes: now.notes,
  });
}

/** Starts the next sync, if there is a reason for one and none is going on. */
function next() {
  if (isBusy) return;
  if (isAsked) return begin();
  if (!following) return;
  if (following.latest > following.seen) following.behind = "all";
  const live = following.behind;
  if (!live) return;
  following.behind = undefined;
  isBusy = true;
  send({ type: "read", live });
}

/** Hears from Ink about each edit there, for as long as the page is followed. */
async function watch(now: Following) {
  while (following === now) {
    try {
      const revision = Math.max(now.latest, now.seen);
      const answer = await ask("/wait", { design: now.design, revision, answers: now.answers });
      now.latest = Math.max(now.latest, amount(answer.revision));
      if (amount(answer.answers) !== now.answers) {
        now.answers = amount(answer.answers);
        now.behind = "all";
      }
      next();
    } catch (error) {
      if (!(await recover(now, error))) return;
      now.behind = "all";
      next();
    }
  }
}

/** Waits until it makes sense to try again. False when it doesn't, or when nobody wants it any more. */
async function recover(now: Following, error: unknown): Promise<boolean> {
  if (following !== now) return false;
  if (error instanceof Refused) {
    // Ink is busy or the design changed meanwhile. Any other answer stays the same the next time.
    if (error.status !== 409 && error.status !== 503) {
      fail(error);
      return false;
    }
    await sleep(now.retry);
    now.retry = Math.min(now.retry * 2, LAST_RETRY);
    return following === now;
  }
  show({ title: "Waiting for Ink…", hint: "Ink didn’t answer. Syncing goes on by itself once it does." });
  // Reading the design again only makes sense when somebody is there to take it.
  while (following === now) {
    await sleep(LOOK);
    const isBack = await ask("/status").then(
      () => true,
      () => false,
    );
    if (isBack) return following === now;
  }
  return false;
}

function sleep(time: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, time));
}

/** An automatic sync that didn't work. Nobody knows what Ink got of it, so the next one has everything. */
async function repeat(now: Following | undefined, error: unknown) {
  if (now && (await recover(now, error))) now.behind = "all";
  isBusy = false;
  next();
}

let quiet: ReturnType<typeof setTimeout> | undefined;
let since: number | undefined;

/** Someone edited the page in Figma. */
function notice() {
  if (!following) return;
  since ??= Date.now();
  clearTimeout(quiet);
  quiet = setTimeout(
    () => {
      since = undefined;
      if (following) following.behind ??= "changed";
      next();
    },
    Math.max(0, Math.min(QUIET, since + LONGEST - Date.now())),
  );
}

function begin() {
  isAsked = false;
  isBusy = true;
  // Clearing the selection while pairing would otherwise send the whole page.
  show({ title: "Reading the design…", isWorking: true });
  send({ type: "read" });
}

/** Asks Ink for the page that is open there. The sync after that brings it. */
async function get({ file, fileId, pages }: { file: string; fileId: string; pages: string[] }) {
  show({ title: "Looking for Ink…", isWorking: true });
  await pair(file);
  show({ title: "Getting the page…", isWorking: true });
  const answer = await ask("/give", { fileId, pages });
  send({ type: "open", page: text(answer.page), name: text(answer.name), isNew: answer.isNew === true });
}

function pressGet() {
  if (isBusy || following) return;
  isBusy = true;
  show({ title: "Looking for Ink…", isWorking: true });
  send({ type: "get" });
}

function press() {
  if (following) {
    following = undefined;
    return show({ title: "Paused", hint: "Edits stay on their own side until you sync again." });
  }
  // What goes on behind the scenes ends first.
  if (isBusy) {
    isAsked = true;
    return show({ title: "Reading the design…", isWorking: true });
  }
  begin();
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
      if (!following && !isBusy) showSelection();
      return;
    case "design":
      deliver(message.design).catch((error: unknown) => (message.design.live ? repeat(following, error) : fail(error)));
      return;
    case "file":
      get(message).catch(fail);
      return;
    case "changed":
      return notice();
    case "same":
      isBusy = false;
      return next();
    case "failed":
      fail(new Error(message.message));
  }
}

window.addEventListener("message", (event: MessageEvent<unknown>) => {
  const message = isRecord(event.data) ? event.data.pluginMessage : undefined;
  if (isFromMain(message)) receive(message);
});
button.addEventListener("click", press);
getButton.addEventListener("click", pressGet);
button.disabled = true;
getButton.disabled = true;
send({ type: "ready" });
