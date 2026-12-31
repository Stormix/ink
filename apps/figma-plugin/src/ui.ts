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
  notes?: string[];
  isError?: boolean;
  isBusy?: boolean;
}

function show(view: View) {
  title.textContent = view.title;
  title.classList.toggle("error", view.isError ?? false);
  hint.textContent = view.hint ?? "";
  number.textContent = view.number === undefined ? "" : String(view.number);
  notes.replaceChildren(
    ...(view.notes ?? []).map((note) => {
      const item = document.createElement("li");
      item.textContent = note;
      return item;
    }),
  );
  button.disabled = view.isBusy ?? false;
}

function count(layers: number): string {
  return `${layers} ${layers === 1 ? "layer" : "layers"}`;
}

function showSelection() {
  show({
    title: selected === 0 ? "Whole page" : `${count(selected)} selected`,
    hint: selected === 0 ? "Select layers to send only their frames." : "Ink gets the whole frame around them.",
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

async function deliver(design: Design) {
  show({ title: "Looking for Ink…", isBusy: true });
  await pair(design.file);
  show({ title: "Sending…", isBusy: true });
  const answer = await ask("/sync", design);
  const changes = Array.isArray(answer.notes)
    ? answer.notes.filter((note): note is string => typeof note === "string")
    : [];
  const layers = typeof answer.layers === "number" ? answer.layers : 0;
  const questions = typeof answer.questions === "number" ? answer.questions : 0;
  const lines = [answer.updated === true ? "Ink updated the design." : "Ink opened a new design."];
  if (questions > 0) {
    const things = questions === 1 ? "1 thing" : `${questions} things`;
    lines.push(`${things} changed on both sides. Choose in Ink.`);
  }
  if (changes.length > 0) lines.push("Ink shows these differently:");
  show({
    title: `Sent ${count(layers)} to Ink`,
    hint: lines.join(" "),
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
