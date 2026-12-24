// SPDX-License-Identifier: GPL-3.0-or-later
// The notice that a change was saved, with "Undo" (docs/specs/catalog/undo.md, items 24 to
// 26). Undoing reads the page again; with something typed and not saved in another block,
// the page stays and only the blocks at rest are read again.
import { changes, dirtyForm, reloadFields, showAlert, snapshot } from "/static/elzevir-catalog.js";

const KEPT = "elzevir.catalog.undo";
/** A notice follows the page only when it is read again at once, not to a later visit. */
const FRESH = 15000;
/** How long the page takes to leave, at most, before it is taken as staying. */
const STAYED = 5000;

const notice = document.querySelector(".undo-notice");
const said = notice?.querySelector(".undo-said");
const button = notice?.querySelector('[data-action="undo-save"]');
const hint = notice?.querySelector("kbd");

function show(text, address, redo) {
  if (!notice) return;
  said.textContent = text;
  button.hidden = !address;
  hint.hidden = !address;
  button.textContent = redo ? notice.dataset.redo : notice.dataset.undo;
  notice.dataset.address = address ?? "";
  notice.dataset.again = redo ? "1" : "";
  notice.hidden = false;
}

document.addEventListener("elzevir-saved", (event) => show(notice?.dataset.saved, event.detail, false));

/** What the notice is to say on the page being read again, when it does not say it here. */
let next = null;

// Some saves read the page again: the notice comes back with it.
window.addEventListener("pagehide", () => {
  if (!notice || notice.hidden) return;
  const now = next ?? { text: said.textContent, address: notice.dataset.address, redo: Boolean(notice.dataset.again) };
  try {
    sessionStorage.setItem(KEPT, JSON.stringify({ at: Date.now(), ...now }));
  } catch {
    // Storage blocked: the change is still in the History, with its "Undo…".
  }
});

try {
  const kept = JSON.parse(sessionStorage.getItem(KEPT) ?? "null");
  sessionStorage.removeItem(KEPT);
  if (kept && Date.now() - kept.at < FRESH) show(kept.text, kept.address, kept.redo);
} catch {
  // The same: nothing to show again.
}

async function undo() {
  const address = notice?.dataset.address;
  if (!address || notice.hidden || button.disabled) return;
  button.disabled = true;
  said.textContent = notice.dataset.working;
  let outcome = null;
  try {
    const response = await fetch(address, {
      method: "POST",
      credentials: "same-origin",
      headers: { Accept: "application/json", "X-Elzevir-Csrf": document.querySelector(".catalog, .authority-duplicates, .authority-unrecorded")?.dataset.csrf ?? "" },
    });
    if (response.ok || response.status === 409) outcome = await response.json();
  } catch {
    outcome = null;
  }
  // Undoing an undoing gives the change back, so it offers "Undo" again.
  const answer = outcome
    ? { text: [outcome.said, ...outcome.lines].join("\n"), address: outcome.redo, redo: !notice.dataset.again }
    : { text: notice.dataset.failed, address, redo: Boolean(notice.dataset.again) };
  const tell = () => {
    next = null;
    button.disabled = false;
    show(answer.text, answer.address, answer.redo);
  };
  if (!outcome?.done) {
    tell();
    if (outcome) button.focus();
    return;
  }
  // Said only once the page is read again: until then, a save of a block being edited would
  // still carry the version from before, and be refused as changed underneath; and what is
  // done in a page about to be left is lost.
  if (!dirtyForm(document)) {
    next = answer;
    location.reload();
    // Whoever stays, asked about something else not saved in the page, is told here.
    setTimeout(tell, STAYED);
    return;
  }
  try {
    await readAgain(outcome.shown);
  } finally {
    tell();
  }
  button.focus();
}

/** The blocks at rest show what they have now; one being edited keeps what was typed. */
async function readAgain(shown) {
  for (const { block, name } of shown) {
    for (const card of document.querySelectorAll(`.card[data-block="${CSS.escape(block)}"]`)) {
      const value = card.querySelector(".title-main, .field-value");
      if (value) value.textContent = name;
    }
  }
  for (const card of document.querySelectorAll('.card[data-fields-state="loaded"]')) {
    const form = card.querySelector(".record-form");
    if (!form || changes(form).length === 0) await reloadFields(card);
    else await rebase(card, form);
  }
}

/** A form with something typed takes the block's new version only when what is under it is
    what it was read from: a renaming raises the version of every record that names the
    authority. Otherwise the form says that the block changed, and its save is refused. */
async function rebase(card, form) {
  let now = null;
  try {
    const response = await fetch(card.dataset.fields, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (response.ok) {
      const box = document.createElement("div");
      // Server-rendered by Askama, which escapes every value.
      box.innerHTML = await response.text();
      now = box.querySelector(".record-form");
    }
  } catch {
    now = null;
  }
  if (now && JSON.stringify(snapshot(now)) === form.dataset.initial) form.dataset.version = now.dataset.version;
  else showAlert(form, notice.dataset.underneath);
}

document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('[data-action="undo-save"]')) undo();
  else if (target?.closest('[data-action="undo-close"]')) notice.hidden = true;
});

// Ctrl+Z in a text field is the browser's own. The item grid keeps its keys to itself, so
// this listens before it, and stays out of a grid with something not saved.
document.addEventListener(
  "keydown",
  (event) => {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== "z") return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (!notice || notice.hidden || !notice.dataset.address || document.querySelector("dialog[open]")) return;
    if (target && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName))) return;
    if (target?.closest("elz-item-grid")?.dirty) return;
    event.preventDefault();
    event.stopPropagation();
    undo();
  },
  true,
);
