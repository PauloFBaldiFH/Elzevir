// SPDX-License-Identifier: GPL-3.0-or-later
// Processing a pile of books (docs/specs/catalog/pile-cataloging.md): the mode is kept in
// this tab, a strip says the next step and counts what was saved, and the focus goes back
// to the header's field between one book and the next. The catalog script opens the forms
// and grids and tells this module when a step begins or ends.

const KEY = "elzevir.catalog.pile";

// The state when the tab's storage is blocked: the mode then lasts until the page changes.
let unsaved = null;

// The Items of a pile whose labels are offered together: as many as one address holds.
const LABELS = 4000;

const strip = () => document.querySelector(".pile-strip");

function read() {
  try {
    return JSON.parse(sessionStorage.getItem(KEY)) ?? unsaved;
  } catch {
    return unsaved;
  }
}

function write(state) {
  unsaved = state;
  try {
    if (state) sessionStorage.setItem(KEY, JSON.stringify(state));
    else sessionStorage.removeItem(KEY);
  } catch {
    // Kept in `unsaved`.
  }
}

/** Whether the mode is on, on a page that offers it. */
export function inPile() {
  return Boolean(strip() && read());
}

/** The button and the strip as the state has them. */
export function drawPile() {
  const box = strip();
  if (!box) return;
  const state = read();
  box.hidden = !state;
  document.querySelector('[data-action="pile"]')?.setAttribute("aria-pressed", String(Boolean(state)));
  if (!state) return;
  box.querySelector(".pile-count").textContent = fill(box.dataset.count, state);
  const labels = box.querySelector(".pile-labels");
  if (!labels) return;
  const made = state.made ?? [];
  labelLinks(labels, made);
  labels.querySelector("span").textContent = fill(labels.dataset.count, { items: made.length });
}

/** The two links of `offer`, to print the labels of `items` and to keep them in a label
 * batch; hidden when there is none (labels.md, item 56). */
export function labelLinks(offer, items) {
  offer.hidden = items.length === 0;
  const query = items.map((id) => `item=${encodeURIComponent(id)}`).join("&");
  for (const link of offer.querySelectorAll("a[data-labels]")) link.href = `${link.dataset.labels}?${query}`;
}

function fill(text, values) {
  return (text ?? "").replace(/\{(\w+)\}/g, (whole, name) => values[name] ?? whole);
}

/** Says a step of the sequence: `scan`, `draft`, `check`, `items`, `saved` or `unknown`. */
export function pileStep(step, values = {}) {
  if (!inPile()) return;
  const said = strip().querySelector(".pile-step");
  const text = fill(strip().getAttribute(`data-step-${step}`), values);
  if (said.textContent !== text) said.textContent = text;
}

// The header's field in the catalog scope, for the next reading.
function field() {
  const scope = document.querySelector('.search-row input[name="escopo"][value="acervo"]');
  if (scope && !scope.checked) scope.click();
  return document.getElementById("bar-query");
}

/** The end of a book: the header's field, empty, takes the next reading (item 10). */
export function nextBook(step = "scan", values = {}) {
  if (!inPile()) return;
  const bar = field();
  if (bar) {
    bar.value = "";
    bar.focus();
  }
  pileStep(step, values);
}

/** The button and `P`: a pile starts in the catalog without filters (item 3). */
export function togglePile() {
  if (read()) {
    write(null);
    drawPile();
    return;
  }
  write({ books: 0, items: 0, made: [] });
  if (location.search) return location.assign(location.pathname);
  drawPile();
  nextBook();
}

/** A created Instance whose grid the next page opens (item 9). */
export function expectItems(instance) {
  if (inPile() && instance) write({ ...read(), open: String(instance) });
}

/** The Instance to open on this page, told once. */
export function expected() {
  if (!inPile()) return null;
  const { open, ...state } = read();
  if (open) write(state);
  return open ?? null;
}

/** Counts the new Items of a saved grid, each book once (item 14), keeps them for the
 * labels (item 15), and goes on. */
export function bookSaved(instance, title, created) {
  if (!inPile()) return;
  if (created.length === 0) return nextBook();
  const state = read();
  write({
    ...state,
    books: state.books + (state.last === instance ? 0 : 1),
    items: state.items + created.length,
    made: [...(state.made ?? []), ...created].slice(-LABELS),
    last: instance,
  });
  drawPile();
  nextBook("saved", { items: created.length, title });
}

/** A page of the catalog with nothing to open: a text that was no code stays selected
 * (item 13); otherwise the field waits for a reading. */
export function resumePile() {
  if (!inPile()) return;
  const bar = field();
  const typed = bar?.value.trim();
  if (!typed) return nextBook();
  bar.focus();
  bar.select();
  pileStep("unknown", { code: typed });
}
