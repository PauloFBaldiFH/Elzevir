// SPDX-License-Identifier: GPL-3.0-or-later
// The desk without a server (docs/specs/circulation/offline.md, section 7). It says that an
// act was recorded only after the window wrote it to the disk.
import { invoke } from "./vendor/tauri/core.js";

const find = (id) => document.getElementById(id);
const form = find("desk-form");
const card = find("desk-card");
const barcode = find("desk-barcode");
const amount = find("desk-amount");
const said = find("desk-said");
const failures = find("desk-failures");

let texts = {};
let language = "en";
let dismiss = "";
let cancel = "";
let onCount = () => {};
let onSend = () => {};
// Whether a server answers this window.
let running = false;
let count = 0;
// Acts go to the disk one at a time, in the order they were read.
let queue = Promise.resolve();
// The records already shown, which are undone by number.
let shown = new Map();
let whenText = null;
let amountText = null;

function text(key, values = {}) {
  let result = texts[key] ?? key;
  for (const [name, value] of Object.entries(values)) result = result.replace(`{${name}}`, () => value);
  return result;
}

// Fluent names an act with its key, "Checkout (F2)"; the list needs only the name.
const actName = (act) => text(`desk-${act}`).replace(/\s*\(F\d+\)$/, "");

const chosen = () => form.elements.act.value;

function what(act) {
  const last = act.act === "payment"
    ? (act.cents === undefined ? act.amount : amountText.format(act.cents / 100))
    : act.barcode;
  return [actName(act.act), act.card, last].filter(Boolean).join(" · ");
}

function choose(act) {
  form.elements.act.value = act;
  find("desk-card-field").hidden = act === "return";
  find("desk-barcode-field").hidden = act === "payment";
  find("desk-amount-field").hidden = act !== "payment";
  find("desk-next").hidden = act === "return";
  for (const field of [card, barcode, amount]) field.value = "";
  (act === "return" ? barcode : card).focus();
}

// A failure stays until somebody has seen it: the next scan must not hide it.
function failed(message, extra = null) {
  const line = document.createElement("p");
  line.className = "desk-failure";
  line.append(message);
  for (const [label, run] of [...(extra ? [extra] : []), [dismiss, () => {}]]) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.addEventListener("click", () => {
      line.remove();
      Promise.resolve(run()).catch((error) => failed(`${error}`));
      (chosen() === "return" ? barcode : card).focus();
    });
    line.append(button);
  }
  failures.append(line);
}

function row(done) {
  const line = document.createElement("tr");
  const cells = [
    whenText.format(new Date(done.at)),
    actName(done.act.act),
    done.act.card ?? "",
    done.act.act === "payment" ? amountText.format(done.act.cents / 100) : done.act.barcode,
  ];
  for (const cell of cells) {
    const place = document.createElement("td");
    place.textContent = cell;
    line.append(place);
  }
  const place = document.createElement("td");
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = text("desk-undo");
  button.setAttribute("aria-label", `${text("desk-undo")}: ${what(done.act)}`);
  button.addEventListener("click", () => {
    act(() => invoke("journal_undo", { number: done.number }), () => text("desk-undone", { what: what(done.act) }));
    (chosen() === "return" ? barcode : card).focus();
  });
  place.append(button);
  line.append(place);
  return line;
}

// The newest first. Only what changed is touched, so a full journal stays quick.
function show(view) {
  const rows = find("desk-rows");
  const now = new Set(view.operations.map((done) => done.number));
  for (const [number, line] of shown) {
    if (!now.has(number)) {
      line.remove();
      shown.delete(number);
    }
  }
  for (const done of view.operations) {
    if (!shown.has(done.number)) {
      const line = row(done);
      shown.set(done.number, line);
      rows.prepend(line);
    }
  }
  count = view.operations.length;
  find("desk-count").textContent = count
    ? text("desk-count", { count: new Intl.NumberFormat(language).format(count) })
    : text("desk-none");
  find("desk-table").hidden = count === 0;
  find("desk-save").disabled = count === 0;
  offerSending();
  find("desk-saved").hidden = !view.handed;
  find("desk-erase").hidden = !view.erasable;
  find("desk-send-hint").hidden = !view.erasable;
  if (!view.erasable) find("desk-question").hidden = true;
  const unread = find("desk-unread");
  unread.hidden = view.unread === 0;
  unread.textContent = text("desk-unread", { count: view.unread });
  onCount(count > 0 || view.unread > 0);
}

function offerSending() {
  find("desk-send-now").disabled = count === 0 || !running;
  find("desk-wait").hidden = running || count === 0;
}

// The server started or stopped answering.
export function follow(answers) {
  running = answers;
  offerSending();
}

// What is left after the server received the rest: the numbers begin again.
export function left(view) {
  for (const line of shown.values()) line.remove();
  shown.clear();
  find("desk-branch-field").hidden = true;
  show(view);
}

// Where the desk was is asked only when the account works at more than one branch.
function askBranch(branches) {
  const select = find("desk-branch");
  select.replaceChildren(...branches.map((branch) => new Option(branch.name, branch.id, branch.selected, branch.selected)));
  find("desk-branch-field").hidden = false;
  select.focus();
}

// After what was read so far is on the disk. The operations stay here until the server says
// that it has them.
export function send() {
  const asked = find("desk-branch-field").hidden ? null : Number(find("desk-branch").value);
  queue = queue.then(async () => {
    const button = find("desk-send-now");
    button.disabled = true;
    try {
      const answer = await invoke("journal_send", { branch: asked });
      if (answer.step === "branch") askBranch(answer.branches);
      else {
        find("desk-branch-field").hidden = true;
        if (answer.step === "received") {
          left(answer.view);
          said.textContent = text("desk-received");
        }
      }
      onSend(answer.step);
    } catch (error) {
      failed(`${error}`);
    } finally {
      offerSending();
    }
  });
  return queue;
}

find("desk-send").addEventListener("submit", (event) => {
  event.preventDefault();
  send();
});

function act(run, say, name = "") {
  queue = queue.then(async () => {
    try {
      const view = await run();
      show(view);
      said.textContent = say(view);
    } catch (error) {
      said.textContent = "";
      failed(name ? `${text("desk-failed", { what: name })}. ${error}` : `${error}`);
    }
  });
  return queue;
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const kind = chosen();
  const last = kind === "payment" ? amount : barcode;
  // Enter goes from the card to the next field, as after reading it with a scanner.
  if (kind !== "return" && !card.value.trim()) return card.focus();
  if (!last.value.trim()) return last.focus();
  const typed = { act: kind };
  if (kind !== "return") typed.card = card.value.trim();
  typed[kind === "payment" ? "amount" : "barcode"] = last.value.trim();
  // The field is ready at once: a barcode read while the disk writes is not lost.
  last.value = "";
  if (kind === "payment") card.value = "";
  (kind === "payment" ? card : last).focus();
  act(
    () => invoke("journal_record", { typed }),
    (view) => text(view.already ? "desk-already" : "desk-recorded", { what: what(typed) }),
    what(typed),
  );
});

for (const radio of form.elements.act) {
  radio.addEventListener("change", () => {
    // The arrows walk the three; the focus stays with them until Tab or a key below.
    const focused = document.activeElement;
    choose(radio.value);
    focused.focus();
  });
}

find("desk-next").addEventListener("click", () => choose(chosen()));

find("desk-save").addEventListener("click", () => {
  act(() => invoke("journal_save"), () => "");
  // A barcode read next must not press this button again.
  (chosen() === "return" ? barcode : card).focus();
});

find("desk-erase").addEventListener("click", () => {
  find("desk-question").hidden = false;
  find("desk-erase-no").focus();
});

find("desk-erase-no").addEventListener("click", () => {
  find("desk-question").hidden = true;
  find("desk-erase").focus();
});

find("desk-erase-yes").addEventListener("click", () => {
  find("desk-question").hidden = true;
  // The numbers begin again with the journal that is left.
  act(async () => {
    const view = await invoke("journal_erase");
    left(view);
    return view;
  }, () => text("desk-erased"));
  choose(chosen());
});

document.addEventListener("keydown", (event) => {
  if (find("desk").hidden || event.ctrlKey || event.altKey || event.metaKey) return;
  const kind = { F2: "checkout", F3: "return", F4: "payment" }[event.key];
  if (!kind) return;
  event.preventDefault();
  choose(kind);
});

export function prepare(state, labels, counted, sending) {
  texts = state.desk;
  language = state.language;
  dismiss = labels.dismiss;
  cancel = labels.close_cancel;
  onCount = counted;
  onSend = sending;
  running = state.running;
  whenText = new Intl.DateTimeFormat(language, { dateStyle: "short", timeStyle: "medium" });
  amountText = new Intl.NumberFormat(language, { minimumFractionDigits: 2 });
  document.documentElement.lang = language;
  for (const place of document.querySelectorAll("[data-text]")) place.textContent = text(place.dataset.text);
  find("desk-erase-no").textContent = cancel;
}

export async function start() {
  choose("checkout");
  failures.replaceChildren();
  // In the queue with the acts, so that an older list never takes the place of a newer one.
  queue = queue.then(opened);
  await queue;
}

async function opened() {
  try {
    show(await invoke("journal_open"));
  } catch (error) {
    const again = [text("desk-set-aside"), async () => show(await invoke("journal_set_aside"))];
    failed(error.text ?? `${error}`, error.unreadable ? again : null);
  }
}

export const leaveButton = find("desk-leave");
