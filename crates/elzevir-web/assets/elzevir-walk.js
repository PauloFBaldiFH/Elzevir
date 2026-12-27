// SPDX-License-Identifier: GPL-3.0-or-later
// From the open record of the staff catalog to the previous and the next result
// (docs/specs/catalog/listing.md, items 51 to 55), and through the records marked alone,
// wherever they were found. What is walked stays in this tab, never on the server.
import { openFamily, selectedHeads } from "/static/elzevir-catalog.js";

const MARKED = "elzevir-marked-walk";

// The walk through the marked records: their heads in the order they were marked, and the
// address to go back to.
function marked() {
  try {
    const walk = JSON.parse(sessionStorage.getItem(MARKED));
    return Array.isArray(walk?.heads) && typeof walk.address === "string" ? walk : null;
  } catch {
    return null;
  }
}

function keep(walk) {
  try {
    if (walk) sessionStorage.setItem(MARKED, JSON.stringify(walk));
    else sessionStorage.removeItem(MARKED);
  } catch {
    // Without storage only the records of this page are walked.
  }
}

const rowOf = (head) => document.getElementById(`f-${head}`);
const nextPage = () => document.querySelector("ol.families > li.next-page");

// Where a step from `row` leads: a head of the marked records, or a row of this page.
function target(row, step) {
  const walk = marked();
  const at = walk?.heads.indexOf(row.dataset.head) ?? -1;
  if (at >= 0) return { head: walk.heads[at + step] };
  const other = step > 0 ? row.nextElementSibling : row.previousElementSibling;
  return { row: other?.matches("li.family") ? other : null, more: step > 0 && nextPage() !== null };
}

function leads({ head, row, more }) {
  return Boolean(head || row || more);
}

function show(row, step) {
  const details = row.querySelector(".family-focus");
  if (!details) return;
  openFamily(details);
  draw(row);
  row.scrollIntoView({ block: "start" });
  // The focus stays on the same button of the record just opened, so the key repeats.
  const same = row.querySelector(`[data-walk-step="${step}"]`);
  const button = same?.disabled ? row.querySelector("[data-walk-step]:not(:disabled)") : same;
  (button ?? row.querySelector("summary"))?.focus({ preventScroll: true });
}

function go(head, step) {
  const row = rowOf(head);
  if (row) show(row, step);
  else location.assign(`/equipe/acervo?at=${encodeURIComponent(head)}#f-${encodeURIComponent(head)}`);
}

// The rows after the last one of the page come as they do when the page is read to its end.
function readMore(row) {
  const waiting = nextPage();
  if (!waiting || !window.htmx) return;
  const arrived = () => {
    if (waiting.isConnected) return;
    document.removeEventListener("htmx:afterSettle", arrived);
    const { row: next } = target(row, 1);
    if (next) show(next, 1);
  };
  document.addEventListener("htmx:afterSettle", arrived);
  window.htmx.trigger(waiting, "intersect");
}

function step(row, by) {
  const to = target(row, by);
  if (to.head) go(to.head, by);
  else if (to.row) show(to.row, by);
  else if (to.more) readMore(row);
}

// The buttons of an open record, and its place among the marked ones.
function draw(row) {
  const nav = row.querySelector(".staff-walk");
  if (!nav) return;
  for (const button of nav.querySelectorAll("[data-walk-step]")) {
    button.disabled = !leads(target(row, Number(button.dataset.walkStep)));
  }
  const walk = marked();
  const at = walk?.heads.indexOf(row.dataset.head) ?? -1;
  const place = nav.querySelector(".walk-place");
  nav.querySelector(".walk-marked").hidden = at < 0;
  place.textContent = at < 0
    ? ""
    : place.dataset.place.replace("{at}", String(at + 1)).replace("{total}", String(walk.heads.length));
  nav.hidden = false;
}

function drawOpen() {
  for (const details of document.querySelectorAll(".family-focus[open]")) {
    const row = details.closest("li.family");
    if (row) draw(row);
  }
}

document.addEventListener("click", (event) => {
  const button = event.target instanceof Element ? event.target.closest("button") : null;
  if (!button) return;
  const row = button.closest("li.family");
  if (button.dataset.walkStep && row) {
    step(row, Number(button.dataset.walkStep));
  } else if (button.matches(".selection-walk")) {
    const heads = selectedHeads();
    if (heads.length === 0) return;
    keep({ address: location.pathname + location.search, heads });
    go(heads[0], 1);
  } else if (button.matches(".walk-end")) {
    const walk = marked();
    keep(null);
    if (walk) location.assign(walk.address);
  }
});

document.addEventListener("toggle", (event) => {
  if (event.target instanceof Element && event.target.matches(".family-focus[open]")) drawOpen();
}, true); // toggle does not bubble
document.addEventListener("htmx:afterSettle", drawOpen);
drawOpen();
