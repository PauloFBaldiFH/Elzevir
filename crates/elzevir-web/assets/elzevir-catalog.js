// SPDX-License-Identifier: GPL-3.0-or-later
// Focus and editing of the staff catalog listing (docs/specs/catalog/listing.md, sketch v9).
// The cords are drawn by elzevir-cords.js, shared with the OPAC record.
// The bar's toggles hide the Hub and Authorities columns; the choice is a per-viewer
// convenience kept in localStorage. No inline script or style: the CSP forbids them, so
// everything is set from this module.
import { closePhotos, photoAction } from "/static/elzevir-capture.js";
import { bookSaved, drawPile, expected, expectItems, inPile, labelLinks, nextBook, pileStep, resumePile, togglePile } from "/static/elzevir-pile.js";
import { unhide } from "/static/elzevir-form.js";
import { fieldKey, rememberCreated, startLens } from "/static/elzevir-lens.js";
import { chain, draw, element, light, measure, nodeId, redrawAll, unlight, watch } from "/static/elzevir-cords.js";
// Column toggles: `data-toggle` names the class set on the catalog when the column is hidden.
function storedHidden(name) {
  try {
    return localStorage.getItem(`elzevir.catalog.${name}`) === "hidden";
  } catch {
    return false; // storage blocked: every column starts shown
  }
}

function setHidden(catalog, button, hidden) {
  const name = button.dataset.toggle;
  catalog.classList.toggle(`hide-${name}`, hidden);
  button.setAttribute("aria-pressed", String(!hidden));
  try {
    localStorage.setItem(`elzevir.catalog.${name}`, hidden ? "hidden" : "shown");
  } catch {
    // Storage blocked: the choice lasts for this page only.
  }
}

function toggles() {
  const catalog = document.querySelector(".catalog");
  if (!catalog) return;
  for (const button of catalog.querySelectorAll("button[data-toggle]")) {
    setHidden(catalog, button, storedHidden(button.dataset.toggle));
    button.hidden = false;
    button.addEventListener("click", () => {
      setHidden(catalog, button, button.getAttribute("aria-pressed") === "true");
      for (const grid of catalog.querySelectorAll(".family-grid[data-focus]")) layout(grid);
      redrawAll();
    });
  }
}

// Focus (listagem.md, items 28 to 32): one family open at a time, kept in the URL fragment,
// with the trail naming it. The <details> works without this module; this only adds the rules.
function trail(details) {
  const nav = document.querySelector(".trail");
  if (!nav) return;
  const family = details?.open ? details.closest("li.family") : null;
  nav.hidden = !family;
  const name = nav.querySelector(".trail-family");
  if (name) name.textContent = family?.querySelector(".row-title")?.textContent ?? "";
  // The level in focus, named as its column header names it.
  const level = nav.querySelector(".trail-level");
  const grid = family?.querySelector(".family-grid");
  const header = grid?.dataset.focus ? grid.querySelector(`.track-${grid.dataset.focus === "instance" ? "editions" : grid.dataset.focus} > .col-header`) : null;
  if (level) {
    level.hidden = !header;
    level.textContent = header ? `› ${header.textContent}` : "";
  }
}

// Focus on one level of the open family (listagem.md, items 37 to 41).
function clearLevel(grid) {
  delete grid.dataset.focus;
  for (const node of grid.querySelectorAll(".focused, .dimmed, [inert]")) {
    node.classList.remove("focused", "dimmed");
    node.inert = false;
  }
  layout(grid);
}

// Level focus layout (listagem.md, item 38): the focused column takes what is left, the
// columns beside it show a glance, and the far ones fold into a rail.
const LEVELS = ["auth", "hub", "work", "instance", "items"];
const WIDTHS = { glance: "8.5rem", rail: "2.5rem" };

function shownLevels(grid) {
  const catalog = grid.closest(".catalog");
  return LEVELS.filter((level) => {
    if (level === "auth") return !catalog?.classList.contains("hide-auth");
    if (level === "hub") return !grid.classList.contains("no-hub") && !catalog?.classList.contains("hide-hub");
    return true;
  });
}

function levelParts(grid, level) {
  const headers = grid.querySelectorAll(".track-editions > .col-header");
  if (level === "instance") return [headers[0], ...grid.querySelectorAll(".card-instance")];
  if (level === "items") return [headers[1], ...grid.querySelectorAll(".items-stack")];
  return [...grid.querySelectorAll(`.track-${level} > .col-header, .track-${level} .card`)];
}

function layout(grid) {
  for (const node of grid.querySelectorAll(".glance, .rail")) node.classList.remove("glance", "rail");
  const focus = grid.dataset.focus;
  // On a narrow screen the columns stack, so there is no width to share.
  if (!focus || matchMedia("(max-width: 60rem)").matches) {
    grid.style.removeProperty("grid-template-columns");
    return;
  }
  const levels = shownLevels(grid);
  const at = levels.indexOf(focus);
  // Items belong to their Instance: in Instance focus they stay a glance, never a rail.
  const view = (index) => (index === at ? "focus" : Math.abs(index - at) === 1 || (focus === "instance" && levels[index] === "items") ? "glance" : "rail");
  const tracks = levels.map((level, index) => {
    const kind = view(index);
    if (kind !== "focus") for (const node of levelParts(grid, level)) node?.classList.add(kind);
    return kind === "focus" ? "minmax(0, 1fr)" : WIDTHS[kind];
  });
  grid.style.setProperty("grid-template-columns", tracks.join(" "));
}

function focusLevel(card) {
  const grid = card.closest(".family-grid");
  if (!grid) return;
  const again = card.classList.contains("focused");
  // Leaving a block with an edit not sent asks first (edicao.md, item 32).
  const pending = dirtyForm(grid);
  if (pending && (again || !card.contains(pending))) {
    askDiscard(pending);
    return;
  }
  closeItemGrids(grid);
  clearLevel(grid);
  if (!again) {
    grid.dataset.focus = card.dataset.level;
    card.classList.add("focused");
    if (card.dataset.level === "instance") {
      // The other Instances and their items step back, so nobody touches the wrong item.
      const own = card.dataset.node;
      for (const other of grid.querySelectorAll('.card[data-level="instance"]')) {
        if (other === card) continue;
        other.classList.add("dimmed");
        other.inert = true;
      }
      for (const stack of grid.querySelectorAll(".items-stack")) {
        if (stack.querySelector(`[data-parent="${own}"]`)) continue;
        stack.classList.add("dimmed");
        stack.inert = true;
      }
    }
    layout(grid);
    // A cataloguer's block opens its form only through Edit (listagem.md, item 45h).
    if (!card.querySelector(":scope > .card-top .card-edit")) loadFields(card);
  }
  // The focused block keeps its chain lit (item 45j).
  const now = grid.querySelector(".card.focused");
  if (now) light(grid, nodeId(now));
  else unlight(grid);
  follow(grid);
  trail(grid.closest(".family-focus"));
}

// Every filled field of a focused Work or Instance (listagem.md, items 42 to 45), fetched
// once and kept in the block.
async function loadFields(card) {
  const url = card.dataset.fields;
  if (!url || card.dataset.fieldsState) return;
  card.dataset.fieldsState = "loading";
  try {
    const response = await fetch(url, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (!response.ok) throw new Error(String(response.status));
    const box = document.createElement("div");
    box.className = "all-fields-box";
    // Server-rendered by Askama, which escapes every value.
    box.innerHTML = await response.text();
    card.append(box);
    card.dataset.fieldsState = "loaded";
    startForm(card);
    showMissing(card, box);
    const grid = card.closest(".family-grid");
    if (grid) follow(grid);
  } catch {
    // The short fields stay; focusing the block again tries once more.
    delete card.dataset.fieldsState;
  }
}

// The filled fields of every Work and Instance block in an open family (listagem.md,
// items 45a to 45e): fetched once, the first time the block comes into view, in place of
// the short listing fields. Blocks of a closed family are not rendered, so they wait.
async function loadSummary(card) {
  const url = card.dataset.summary;
  const box = card.querySelector(".card-summary:not(.loaded)");
  if (!url || !box || card.dataset.summaryState) return;
  card.dataset.summaryState = "loading";
  try {
    const response = await fetch(url, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (!response.ok) throw new Error(String(response.status));
    // Server-rendered by Askama, which escapes every value.
    box.outerHTML = await response.text();
    card.dataset.summaryState = "loaded";
    const grid = card.closest(".family-grid");
    if (grid) follow(grid);
  } catch {
    // The short fields stay; the next time the block comes into view tries again.
    delete card.dataset.summaryState;
  }
}

const summaryWatch = "IntersectionObserver" in window
  ? new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      summaryWatch.unobserve(entry.target);
      loadSummary(entry.target).then(() => {
        if (!entry.target.dataset.summaryState) summaryWatch.observe(entry.target);
      });
    }
  }, { rootMargin: "200px" })
  : null;

function watchSummaries(root) {
  if (!summaryWatch) return;
  for (const card of root.querySelectorAll(".card[data-summary]:not([data-summary-state])")) {
    summaryWatch.observe(card);
  }
}
watchSummaries(document);
document.addEventListener("htmx:afterSwap", (event) => {
  if (event.target instanceof Element) watchSummaries(event.target);
});

// Edit (listagem.md, item 45h): the block takes the focus, if it has not, and loads its
// form.
function editBlock(card) {
  if (!card) return;
  if (!card.classList.contains("focused")) focusLevel(card);
  if (card.classList.contains("focused")) loadFields(card);
}

// What the block misses, as the form just read says it: a field filled and saved takes
// the mark off (quality-rules.md, item 18).
function showMissing(card, box) {
  const read = box.querySelector("template.form-missing");
  const top = card.querySelector(":scope > .card-top");
  if (!read || !top) return;
  const held = top.querySelector(".missing-mark");
  const focused = held !== null && held === document.activeElement;
  held?.remove();
  top.querySelector(":scope > .entity-pill")?.after(read.content.cloneNode(true));
  if (focused) (top.querySelector(".missing-mark") ?? card).focus();
}

// The mark goes to the first field that misses a value, or to the copies (item 17).
async function fillMissing(mark) {
  const stack = mark.closest(".items-stack");
  if (stack) {
    const items = stack.previousElementSibling?.querySelector('[data-action="edit-items"]');
    if (items) openItemGrid(items);
    return;
  }
  const card = mark.closest(".card[data-level]");
  if (!card) return;
  if (!card.classList.contains("focused")) focusLevel(card);
  // An edit not sent elsewhere kept the focus: its question is open.
  if (!card.classList.contains("focused")) return;
  await loadFields(card);
  const field = card.querySelector(".form-field[data-expected]");
  if (!field) return;
  unhide(field);
  field.querySelector("input:not([type=hidden]), select, textarea, .row-add")?.focus({ preventScroll: true });
  field.scrollIntoView({ block: "center" });
}

// The record toolbar (listagem.md, item 45f).
function collapseFamily(button) {
  const details = button.closest(".family-focus");
  if (!details) return;
  details.open = false;
  details.querySelector(":scope > summary")?.focus();
}

function familyToList(head) {
  const box = head ? document.querySelector(`.family-select[value="${CSS.escape(head)}"]`) : null;
  if (!(box instanceof HTMLInputElement)) return;
  if (!box.checked) {
    box.checked = true;
    box.dispatchEvent(new Event("change", { bubbles: true }));
  }
  document.getElementById("selection-list")?.focus();
}

// "+ Item" in the Items header (item 45g): the items of the focused Instance, else the
// first.
function itemsButton(header) {
  const grid = header.closest(".family-grid");
  const instance = grid?.querySelector(`.card-instance[data-node="i${focusedInstance(header)}"]`);
  return instance?.querySelector('[data-action="edit-items"]') ?? header;
}

// The Instance a "+" in a column header starts from: the Instance in focus, the first
// Instance of the Work in focus, or the one the button names, the family's first
// (listing.md, item 45h).
export function focusedInstance(button) {
  const family = button.closest(".family-focus");
  const card = family?.querySelector(".card.focused");
  if (card?.dataset.level === "instance") return card.dataset.node.slice(1);
  if (card?.dataset.level === "work") {
    const first = family.querySelector(`.card-instance[data-parent~="${card.dataset.node}"]`);
    if (first) return first.dataset.node.slice(1);
  }
  return button.dataset.from;
}

// Cords follow the columns while they animate.
function follow(grid) {
  const until = performance.now() + 400;
  const step = () => {
    draw(grid, measure(grid));
    if (performance.now() < until) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

document.addEventListener("click", (event) => {
  const target = event.target;
  if (!(target instanceof Element) || target.closest("a, button, summary, details.export-menu, input, select, textarea, .all-fields, .record-form, elz-item-grid")) return;
  const card = target.closest(".family-grid .card[data-level]");
  if (card) focusLevel(card);
});

// The family as a grid for the keyboard (interface §13; evolution roadmap item W1-21): the
// columns run left to right, Items included, and the blocks of one column top to bottom.
// An Item pill is a block too: the arrows reach it, though Tab does not stop on it.
function blockOf(target) {
  return target instanceof Element ? target.closest('.family-grid .card[data-level], .family-grid li.item-pill[data-level="items"]') : null;
}

function reachable(block) {
  return !block.closest("[inert]") && block.getBoundingClientRect().width > 0;
}

function levelBlocks(grid, level) {
  const selector = level === "items" ? 'li.item-pill[data-level="items"]' : `.card[data-level="${level}"]`;
  return [...grid.querySelectorAll(selector)].filter(reachable);
}

function tokens(block) {
  return (block.dataset.parent ?? "").split(/\s+/).filter(Boolean);
}

// ← and → move to the column before or after, to the block linked to this one when there
// is one: a Work's Instance, an Instance's Items, an Item's Instance, a Work's authority.
function neighbour(block, step) {
  const grid = block.closest(".family-grid");
  if (!grid) return null;
  const levels = LEVELS.filter((level) => levelBlocks(grid, level).length > 0);
  const level = levels[levels.indexOf(block.dataset.level) + step];
  if (!level) return null;
  const blocks = levelBlocks(grid, level);
  const linked = step > 0
    ? blocks.find((other) => tokens(other).includes(block.dataset.node))
    : blocks.find((other) => tokens(block).includes(other.dataset.node));
  return linked ?? blocks[0];
}

// ↑ and ↓ move to the block above or below in the same column, and stop at its ends.
function sibling(block, step) {
  const grid = block.closest(".family-grid");
  if (!grid) return null;
  const blocks = levelBlocks(grid, block.dataset.level);
  return blocks[blocks.indexOf(block) + step] ?? null;
}

// The family a key acts on: the one holding the focus, else the one open.
function keyFamily(target) {
  const family = target instanceof Element ? target.closest("li.family")?.querySelector(".family-focus") : null;
  return family ?? document.querySelector(".family-focus[open]");
}

// The first block of a level of `family`, opening the family when it is closed. The Items
// of the Instance in focus come before the others.
function firstBlock(family, level) {
  if (!family) return null;
  if (!family.open) openFamily(family);
  const grid = family.querySelector(".family-grid");
  if (!grid) return null;
  if (!level) return LEVELS.map((each) => levelBlocks(grid, each)[0]).find(Boolean) ?? null;
  const blocks = levelBlocks(grid, level);
  const instance = grid.querySelector('.card-instance.focused, .card-instance:focus');
  if (level === "items" && instance) return blocks.find((pill) => pill.dataset.parent === instance.dataset.node) ?? blocks[0] ?? null;
  return blocks[0] ?? null;
}

// G, then a letter: the family's Authorities, Hub, Work, Instance or Items.
const GO_LEVELS = { a: "auth", h: "hub", w: "work", i: "instance", x: "items" };
let goPending = false;

// Enter, F2 or E on an Item pill: the grid of its Instance opens on its row, for those who
// may catalogue (§5).
async function openItemAt(pill) {
  const instance = pill.closest(".family-grid")?.querySelector(`.card-instance[data-node="${CSS.escape(pill.dataset.parent ?? "")}"]`);
  const button = instance?.querySelector('[data-action="edit-items"]');
  if (!button) return false;
  await openItemGrid(button);
  const grid = instance.closest(".family-grid")?.querySelector("elz-item-grid");
  const cell = grid?.querySelector(`tbody tr[data-id="${CSS.escape(pill.dataset.item ?? "")}"] td[role=gridcell]`);
  if (cell) grid.place(cell);
  return true;
}

// M (interface §7.1): the keyboard way to what dragging does. The arrows go through the
// blocks that may receive this one, a line says what each choice does, Enter or M opens the
// decision, and Esc leaves the mode with nothing changed.
let choosing = null;

function keysStatus(text, floating = false) {
  const status = document.getElementById("catalog-keys-status");
  if (!status) return;
  // While a block is dragged the line floats: in its place it would push the cards down.
  status.classList.toggle("floating", floating);
  status.textContent = text ?? "";
  status.hidden = !text;
}

function authorityChoice(card) {
  const found = /\/(autoridade|assunto)\/(\d+)\/fundir$/.exec(card.querySelector('[data-action="merge-authority"]')?.dataset.merge ?? "");
  return found ? { kind: found[1], choice: `bf:${found[1] === "autoridade" ? "Agent" : "Subject"}/${found[2]}` } : null;
}

const BESIDE = {
  hub: { cards: ".card-hub", prefix: "bf:Hub/" },
  work: { cards: ".card-work", prefix: "bf:Work/" },
  instance: { cards: ".card-instance", prefix: "bf:Instance/" },
};

// Where a block may go, in the order the arrows offer it: into another block of its level,
// which merges the two (record-merge.md, item 33), or under another parent, which moves it.
// Each way has its cards, the lines that say which it is, for the arrows and for a drop, and
// the decision it opens.
function waysOf(block) {
  const says = document.getElementById("catalog-keys-status")?.dataset ?? {};
  const level = block.dataset.level;
  const ways = [];
  const way = (cards, says, drops, open) => ways.push({ cards: cards.filter((card) => card !== block && reachable(card)), says, drops, open });
  if (level === "auth") {
    const own = authorityChoice(block);
    const endpoint = block.querySelector('[data-action="merge-authority"]')?.dataset.merge;
    const same = (card) => authorityChoice(card)?.kind === own.kind;
    if (own && endpoint) way([...document.querySelectorAll('.card[data-level="auth"]')].filter(same), says.merge, says.dropMerge, (card) => openMove(endpoint, authorityChoice(card).choice));
    return ways;
  }
  const beside = BESIDE[level];
  const endpoint = recordMerger(block);
  if (beside && endpoint) {
    const others = [...document.querySelectorAll(beside.cards)].filter((card) => card.dataset.node !== block.dataset.node);
    way(others, says.mergeRecord, says.dropMerge, (card) => openMove(endpoint, beside.prefix + card.dataset.node.slice(1)));
  }
  const parent = { work: BESIDE.hub, instance: BESIDE.work, items: BESIDE.instance }[level];
  if (parent && block.querySelector('[data-action="move-work"], [data-action="move-instance"], [data-action="move-item"]')) {
    const mover = level === "items" ? itemMover(block.dataset.item) : MOVERS[level](block.dataset.node.slice(1));
    const others = [...document.querySelectorAll(parent.cards)].filter((card) => !tokens(block).includes(card.dataset.node));
    way(others, says.move, says.dropMove, (card) => openMove(mover, parent.prefix + card.dataset.node.slice(1)));
  }
  return ways;
}

// Where "Merge…" of a Hub, a Work or an Instance goes; none for who may not merge.
const recordMerger = (block) => block.querySelector('[data-action="merge-record"]')?.dataset.merge;

function showReceivers(cards) {
  document.querySelector(".catalog")?.classList.add("moving-item");
  for (const card of cards) card.classList.add("drop-ready");
}

function startChoosing(block) {
  const ways = waysOf(block);
  if (ways.length === 0) return false;
  const targets = ways.flatMap(({ cards, says, open }) => cards.map((card) => ({ card, says, open })));
  if (targets.length === 0) {
    // With no other block on screen, the merge dialog looks for one (record-merge.md, item 33).
    const endpoint = recordMerger(block);
    if (endpoint) openMove(endpoint);
    else keysStatus(document.getElementById("catalog-keys-status")?.dataset.none);
    return true;
  }
  choosing = { source: block, targets, at: 0 };
  block.classList.add("choosing-source");
  showReceivers(targets.map(({ card }) => card));
  pointChoice(0);
  return true;
}

function pointChoice(at) {
  if (!choosing) return;
  choosing.at = (at + choosing.targets.length) % choosing.targets.length;
  for (const { card } of choosing.targets) card.classList.remove("drop-over");
  const { card, says } = choosing.targets[choosing.at];
  card.classList.add("drop-over");
  keysStatus(says);
  card.focus();
}

function stopChoosing(refocus) {
  if (!choosing) return;
  const { source } = choosing;
  source.classList.remove("choosing-source");
  document.querySelector(".catalog")?.classList.remove("moving-item");
  for (const { card } of choosing.targets) card.classList.remove("drop-ready", "drop-over");
  choosing = null;
  keysStatus(null);
  if (refocus) source.focus();
}

// While choosing, the keys belong to the choice; true when this key was one of them.
function chooseKey(event) {
  if (!choosing) return false;
  if (event.key === "Escape") {
    stopChoosing(true);
  } else if (event.key === "Enter" || event.key.toLowerCase() === "m") {
    const { open, card } = choosing.targets[choosing.at];
    stopChoosing(false);
    open(card);
  } else if (event.key === "ArrowDown" || event.key === "ArrowRight") {
    pointChoice(choosing.at + 1);
  } else if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
    pointChoice(choosing.at - 1);
  } else return false;
  event.preventDefault();
  return true;
}

// The list of cords (docs/specs/catalog/cord-list.md): C on a block opens its relations in
// the dialog, and Enter on one goes to the block at the other end.
// The block it was opened from, and whether a role was stored since: the canvas behind the
// list is read again when it closes (item 20).
let cordsFrom = null;
let cordsChanged = false;

async function openCords(address) {
  const dialog = document.querySelector("dialog.move-dialog");
  if (!dialog || !address) return;
  if (!dialog.open) cordsFrom = document.activeElement?.closest("[data-block]") ?? null;
  const url = new URL(address, location.href);
  url.searchParams.set("janela", "1");
  let html = null;
  try {
    const response = await fetch(url, { credentials: "same-origin" });
    // A session that ended answers with the sign-in page, which is not a list.
    if (response.ok && !response.redirected) html = await response.text();
  } catch {
    // Told below, as any other failure.
  }
  if (html === null) {
    if (dialog.open) dialog.close();
    keysStatus(document.getElementById("catalog-keys-status")?.dataset.cordsFailed);
    return;
  }
  keysStatus(null);
  // Server-rendered by Askama, which escapes every value.
  dialog.innerHTML = html;
  if (!dialog.open) dialog.showModal();
  (cordStops(dialog)[0] ?? dialog.querySelector("button"))?.focus();
}

// The lines, then the links to the other pages.
function cordStops(root) {
  return [...root.querySelectorAll(".cord-line, .cord-pages a")];
}

// While the list is open the canvas behind it keeps still: true for every key typed there.
function cordsKey(event) {
  const form = event.target instanceof Element ? event.target.closest("dialog .cords-form") : null;
  if (!form) return false;
  const stops = cordStops(form);
  // A line's role form belongs to the line: the arrows leave it from there.
  const line = document.activeElement?.closest(".cord-lines li")?.querySelector(".cord-line");
  const at = stops.indexOf(line ?? document.activeElement);
  // F2 and E give the role of the line, as they edit a block of the canvas (item 17).
  if (event.key === "F2" || event.key.toLowerCase() === "e") {
    const role = line?.closest("li").querySelector(".cord-role");
    if (role) {
      event.preventDefault();
      role.open = true;
      role.querySelector("[name=papel]").focus();
    }
    return true;
  }
  const next = { ArrowDown: Math.min(at + 1, stops.length - 1), ArrowUp: Math.max(at - 1, 0), Home: 0, End: stops.length - 1 }[event.key];
  if (next !== undefined) {
    event.preventDefault();
    stops[next]?.focus();
  }
  return true;
}

// Esc in the role field closes the field, not the list, and returns to its line.
document.addEventListener("keydown", (event) => {
  const role = event.target instanceof Element ? event.target.closest(".cord-role[open]") : null;
  if (!role || event.key !== "Escape") return;
  event.preventDefault();
  role.open = false;
  role.closest("li").querySelector(".cord-line").focus();
});

// A role sent from the dialog answers with the list again, saved or not (items 17 to 19).
document.addEventListener("submit", async (event) => {
  const form = event.target instanceof HTMLFormElement ? event.target.closest("dialog .cord-role form") : null;
  if (!form) return;
  event.preventDefault();
  const dialog = form.closest("dialog");
  const button = form.querySelector("button");
  if (button.disabled) return;
  button.disabled = true;
  const at = [...dialog.querySelectorAll(".cord-lines li")].indexOf(form.closest("li"));
  let html = null;
  let saved = false;
  try {
    const response = await fetch(form.action, { method: "POST", credentials: "same-origin", body: new URLSearchParams(new FormData(form)) });
    // Stored, refused for what was typed, or changed by someone else: the list says which.
    if ([200, 409, 422].includes(response.status) && !response.redirected) {
      html = await response.text();
      saved = response.ok;
    }
  } catch {
    // Told below, as any other failure.
  }
  if (html === null) {
    button.disabled = false;
    button.setCustomValidity(document.getElementById("catalog-keys-status")?.dataset.cordsRoleFailed ?? "");
    button.reportValidity();
    button.setCustomValidity("");
    return;
  }
  cordsChanged ||= saved;
  // Server-rendered by Askama, which escapes every value.
  dialog.innerHTML = html;
  const line = dialog.querySelectorAll(".cord-lines li")[at];
  (dialog.querySelector(".cord-role[open] [name=papel]") ?? line?.querySelector(".cord-line") ?? cordStops(dialog)[0])?.focus();
});

// The canvas is read again after a role was stored, on the block the list was opened from
// or the one a line leads to; never over an edit that was not sent, whose own form says
// that the Work changed.
function readCanvasAgain(block) {
  if (dirtyForm(document)) return;
  cordsChanged = false;
  const family = block?.closest("li.family")?.dataset.head;
  if (family) goTo(`${location.pathname}${location.search}#f-${family}/${block.dataset.block}`);
  else location.reload();
}

document.querySelector("dialog.move-dialog")?.addEventListener("close", () => {
  if (cordsChanged) readCanvasAgain(cordsFrom);
});

// The block a line names, in the family it names, when the page has it.
function cordBlock(name, head) {
  const family = document.getElementById(`f-${head}`);
  return family?.querySelector(`[data-block="${CSS.escape(name)}"]`) ?? null;
}

// Whether the block can take the focus with nothing opened, shown or undone first.
function atHand(block) {
  return Boolean(block?.closest(".family-focus")?.open) && reachable(block);
}

// Follows a line (items 11 and 12). An edit not sent that would leave the screen, or the
// focus, asks first and nothing moves.
function followCord(link) {
  const block = link.dataset.to ? cordBlock(link.dataset.to, link.dataset.family) : null;
  // The canvas read again opens on the block followed, not on the one left.
  if (cordsChanged && block) cordsFrom = block;
  else if (!dirtyForm(document)) cordsChanged = false;
  link.closest("dialog")?.close();
  const pending = atHand(block) ? null : dirtyForm(document);
  if (pending) askDiscard(pending);
  else if (block) reveal(block);
  else goTo(link.href);
}

// Opens the family of a block, shows its column and undoes the focus that hides it.
function reveal(block) {
  const family = block.closest(".family-focus");
  const grid = block.closest(".family-grid");
  if (!family || !grid) return;
  openFamily(family);
  const catalog = grid.closest(".catalog");
  const toggle = catalog?.querySelector(`button[data-toggle="${CSS.escape(block.dataset.level)}"]`);
  if (toggle?.getAttribute("aria-pressed") === "false") {
    setHidden(catalog, toggle, false);
    redrawAll();
  }
  if (!reachable(block)) {
    closeItemGrids(grid);
    clearLevel(grid);
    trail(family);
  }
  follow(grid);
  block.scrollIntoView({ block: "nearest" });
  block.focus();
}

// The full view (interface §24.5): every family of the page open, read only; focusing a
// block still edits one family at a time.
function fullView() {
  return document.querySelector(".catalog")?.dataset.zoom === "full";
}

// Opens a family and closes the others at once. The browser tells of the opening later, and a
// key pressed before that would find two of them open.
export function openFamily(details) {
  details.open = true;
  closeOthers(details);
}

function closeOthers(details) {
  if (fullView()) return;
  for (const other of document.querySelectorAll(".family-focus[open]")) {
    if (other !== details) other.open = false;
  }
}

function focused(details) {
  if (fullView()) return;
  closeOthers(details);
  const head = details.closest("li.family")?.dataset.head;
  if (head) history.replaceState(null, "", `#f-${head}`);
  trail(details);
}

function unfocused(details) {
  if (document.querySelector(".family-focus[open]")) return;
  history.replaceState(null, "", location.pathname + location.search);
  trail(details);
}

document.addEventListener(
  "toggle",
  (event) => {
    const details = event.target;
    if (!(details instanceof HTMLDetailsElement) || !details.classList.contains("family-focus")) return;
    if (details.open) focused(details);
    else unfocused(details);
  },
  true, // toggle does not bubble
);

function typing(target) {
  return target instanceof HTMLElement && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
}

document.addEventListener("keydown", (event) => {
  // Ctrl+N as the spec of the interface names it, where the browser lets a page have it
  // (Chrome keeps it for a new window, so N alone does the same below).
  if (event.ctrlKey && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "n" && document.querySelector("[data-action=new-family]")) {
    event.preventDefault();
    newFromKey();
    return;
  }
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || typing(event.target)) return;
  if (cordsKey(event)) return;
  // The grid keeps its own letters: typed on a cell, they edit it.
  if (event.key.length === 1 && event.target instanceof Element && event.target.closest("elz-item-grid")) return;
  if (chooseKey(event)) return;
  if (event.key === "/") {
    event.preventDefault();
    document.getElementById("bar-query")?.focus();
    return;
  }
  // P processes a pile of books (pile-cataloging.md, item 1).
  if (event.key.toLowerCase() === "p" && !event.shiftKey && document.querySelector("[data-action=pile]")) {
    event.preventDefault();
    pile();
    return;
  }
  // N creates (criacao.md, item 14), where the screen offers it.
  if (event.key.toLowerCase() === "n" && document.querySelector("[data-action=new-family]")) {
    event.preventDefault();
    newFromKey();
    return;
  }
  const block = blockOf(event.target);
  const card = block?.classList.contains("card") ? block : null;
  // A pill's own buttons and checkout form keep their keys.
  const pill = block && !card && event.target === block ? block : null;
  // G waits for the letter of the column (interface §13); any other key ends the wait.
  if (goPending) {
    goPending = false;
    const level = GO_LEVELS[event.key.toLowerCase()];
    if (level) {
      event.preventDefault();
      firstBlock(keyFamily(event.target), level)?.focus();
      return;
    }
  }
  if (event.key.toLowerCase() === "g" && !event.shiftKey && keyFamily(event.target)) {
    event.preventDefault();
    goPending = true;
    return;
  }
  // → on the family row goes into the family's first block, without the toolbar's stops.
  const row = event.target instanceof Element ? event.target.closest("summary.family-row") : null;
  if (row && event.key === "ArrowRight") {
    event.preventDefault();
    firstBlock(row.closest(".family-focus"))?.focus();
    return;
  }
  // On a button or link of the block, Enter is that button's or link's.
  if (card && event.key === "Enter" && !event.target.closest("a, button, summary")) {
    event.preventDefault();
    focusLevel(card);
    return;
  }
  // F2 or E edits the block (listagem.md, item 45h), where the person may catalogue; on an
  // Item, Enter does the same, as a click on the pill's row does in the grid.
  const edits = event.key === "F2" || (event.key.toLowerCase() === "e" && !event.shiftKey);
  if (card && edits && card.querySelector(":scope > .card-top .card-edit")) {
    event.preventDefault();
    editBlock(card);
    return;
  }
  if (pill && (edits || event.key === "Enter")) {
    event.preventDefault();
    openItemAt(pill);
    return;
  }
  if (block?.dataset.block && event.key.toLowerCase() === "c" && !event.shiftKey) {
    event.preventDefault();
    openCords(`/equipe/acervo/cordas/${block.dataset.block}`);
    return;
  }
  if (block && event.key.toLowerCase() === "m" && !event.shiftKey && startChoosing(block)) {
    event.preventDefault();
    return;
  }
  if (block && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
    event.preventDefault();
    neighbour(block, event.key === "ArrowLeft" ? -1 : 1)?.focus();
    return;
  }
  if (block && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
    event.preventDefault();
    sibling(block, event.key === "ArrowUp" ? -1 : 1)?.focus();
    return;
  }
  // A dialog closes itself on Esc; the canvas behind it stays as it was.
  if (event.key === "Escape" && document.querySelector("dialog[open]")) return;
  // A file shown in a "Digital files" card closes before the focus is left.
  if (event.key === "Escape" && closeCardViewer()) return;
  if (event.key === "Escape") {
    const creating = newPanel()?.querySelector(".record-form");
    if (creating) {
      if (dirty(creating)) askDiscard(creating);
      else leaveNew();
      return;
    }
    if (fullView()) {
      // Esc gives back the view the screen was in: the families stay open, and only the
      // level focus is undone.
      const grid = document.querySelector(".family-grid[data-focus]");
      if (!grid) return;
      const pending = dirtyForm(grid);
      if (pending) {
        askDiscard(pending);
        return;
      }
      closeItemGrids(grid);
      clearLevel(grid);
      follow(grid);
      trail(null);
      grid.querySelector(".card[data-level]")?.focus();
      return;
    }
    const open = document.querySelector(".family-focus[open]");
    if (!open) return;
    const pending = dirtyForm(open);
    if (pending) {
      askDiscard(pending);
      return;
    }
    const grid = open.querySelector(".family-grid");
    if (grid) {
      closeItemGrids(grid);
      clearLevel(grid);
    }
    open.open = false;
    open.querySelector(":scope > summary")?.focus();
    return;
  }
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  const rows = [...document.querySelectorAll("summary.family-row")];
  if (rows.length === 0) return;
  const current = document.activeElement?.closest?.("li.family")?.querySelector("summary.family-row");
  const at = rows.indexOf(current);
  const next = event.key === "ArrowDown" ? Math.min(at + 1, rows.length - 1) : Math.max(at - 1, 0);
  event.preventDefault();
  rows[at === -1 ? 0 : next].focus();
});

// A link with a family's fragment opens it, when it is on the page; one that also names a
// block, `f-w12/obra-12`, gives it the focus (cord-list.md, item 12). Without a block, the
// family's own line takes the focus when nothing has it, as after a new record.
function openFromFragment() {
  const [id, name] = decodeURIComponent(location.hash.slice(1)).split("/");
  if (!id.startsWith("f-")) return;
  const details = document.getElementById(id)?.querySelector(".family-focus");
  if (!details) return;
  openFamily(details);
  details.scrollIntoView({ block: "start" });
  const block = name ? cordBlock(name, id.slice(2)) : null;
  if (block) reveal(block);
  const place = () => {
    if (document.activeElement !== document.body) return;
    if (block) block.focus();
    else details.querySelector(":scope > summary")?.focus({ preventScroll: true });
  };
  if (document.readyState === "complete") place();
  // While the page loads the browser goes to the fragment too, the family by now, and takes
  // the focus away from the block. With a fragment it also ignores the page's `autofocus`.
  else window.addEventListener("load", () => setTimeout(place), { once: true });
}

// The zoom button (elzevir-staff.js) only changes the attribute; the families follow it.
// Back in the compact view, only the family whose level has the focus stays open.
function followZoom(catalog) {
  new MutationObserver(() => {
    const full = fullView();
    const kept = document.querySelector(".family-grid[data-focus]")?.closest(".family-focus");
    for (const details of document.querySelectorAll(".family-focus")) {
      details.open = full || details === kept;
    }
    if (!full && kept) focused(kept);
    redrawAll();
  }).observe(catalog, { attributes: true, attributeFilter: ["data-zoom"] });
}

toggles();
watch();
const catalogRoot = document.querySelector(".catalog");
if (catalogRoot) followZoom(catalogRoot);
openFromFragment();
window.addEventListener("hashchange", openFromFragment);
trail(document.querySelector(".family-focus[open]"));
document.addEventListener("htmx:afterSettle", () => {
  watch();
  trail(document.querySelector(".family-focus[open]"));
});

// Editing in the focused block (edicao.md, items 25 to 32). The form's field names are the
// edit's own JSON names, so the value of each field goes into the edit as it is.
// A subject's subdivisions (edicao.md, items 46 and 47): the heading takes the main term
// and every piece with text, joined by " -- ", and the kind of every piece is sent.
function pieces(cell) {
  return [...cell.querySelectorAll(":scope > .piece")]
    .map((piece) => ({ kind: piece.querySelector(".piece-kind").value, text: piece.querySelector(".piece-text").value.trim() }))
    .filter((piece) => piece.text);
}

// A nested resource's statements as named lines (editing.md, items 57 to 59): each line
// is one statement, the lines one level further in are the statements of the resource
// above them. The value goes as the model's JSON; an empty line is left out.
const isLink = (text) => /^https?:\/\//.test(text);

function detailStatements(cell) {
  const root = { children: [] };
  const open = [{ depth: -1, node: root }];
  for (const line of cell.querySelectorAll(":scope > .detail-line")) {
    const depth = Number(line.dataset.depth) || 0;
    while (open.length > 1 && open.at(-1).depth >= depth) open.pop();
    const node = { line, children: [] };
    open.at(-1).node.children.push(node);
    open.push({ depth, node });
  }
  return root.children.map(detailStatement).filter(Boolean);
}

function detailStatement(node) {
  const line = node.line;
  const field = line.querySelector(".detail-value");
  const statements = node.children.map(detailStatement).filter(Boolean);
  const property = line.dataset.property;
  switch (field?.dataset.kind) {
    case "literal": {
      const text = field.value.trim();
      const language = line.querySelector(".detail-language")?.value.trim() || null;
      return text ? { property, value: { Literal: { text, language } } } : null;
    }
    case "concept": {
      const [scheme, ...code] = field.value.split("/");
      return field.value ? { property, value: { Concept: { scheme, code: code.join("/") } } } : null;
    }
    case "named": {
      const name = field.value.trim();
      if (!statements.length && isLink(name)) return { property, value: { Iri: name } };
      if (!name && !statements.length) return null;
      return { property, value: { Resource: { class: field.dataset.class, label: name || null, statements } } };
    }
    case "kept":
      return { property, value: JSON.parse(field.dataset.value) };
    default:
      return null;
  }
}

// The lines of `line` and the ones under it, in order.
function withInner(line) {
  const depth = Number(line.dataset.depth) || 0;
  const lines = [line];
  for (let next = line.nextElementSibling; next?.classList.contains("detail-line") && Number(next.dataset.depth) > depth; next = next.nextElementSibling) {
    lines.push(next);
  }
  return lines;
}

const detailPickers = new Map();

// "+ Detail" and "+" on a resource line: the properties of its class, then the new line
// where it belongs (item 58).
async function addDetail(button) {
  const cell = button.closest(".cell-details");
  if (!cell) return;
  cell.querySelector(":scope > .detail-pick")?.remove();
  const kind = button.dataset.class;
  if (!detailPickers.has(kind)) {
    detailPickers.set(kind, fetch(`/equipe/acervo/detalhes/${encodeURIComponent(kind)}`, { credentials: "same-origin" })
      .then((response) => (response.ok ? response.text() : Promise.reject(new Error(String(response.status))))));
  }
  let html;
  try {
    html = await detailPickers.get(kind);
  } catch {
    detailPickers.delete(kind);
    return;
  }
  const holder = document.createElement("template");
  holder.innerHTML = html.trim();
  const pick = holder.content.firstElementChild;
  if (!(pick instanceof HTMLSelectElement)) return;
  const parent = button.closest(".detail-line");
  const after = parent ? withInner(parent).at(-1) : null;
  if (after) after.after(pick);
  else button.before(pick);
  pick.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    pick.remove();
    button.focus();
  });
  pick.addEventListener("change", async () => {
    if (!pick.value) return;
    const response = await fetch(`/equipe/acervo/detalhe/${encodeURIComponent(pick.value)}?depth=${button.dataset.depth}`, { credentials: "same-origin" });
    if (!response.ok) return;
    const made = document.createElement("template");
    made.innerHTML = (await response.text()).trim();
    const line = made.content.firstElementChild;
    if (!line) return;
    pick.replaceWith(line);
    line.querySelector(".detail-value")?.focus();
  });
  pick.focus();
}

function removeDetail(button) {
  const line = button.closest(".detail-line");
  if (!line) return;
  const cell = line.closest(".cell-details");
  for (const gone of withInner(line)) gone.remove();
  cell?.querySelector(":scope > .detail-add")?.focus();
}

function rowObject(row) {
  const object = {};
  for (const cell of row.querySelectorAll("[data-name]")) {
    if (cell.dataset.type === "details") {
      const statements = detailStatements(cell);
      object[cell.dataset.name] = statements.length ? statements : null;
    } else if (cell.dataset.type === "pieces") {
      const typed = pieces(cell);
      const main = (object.heading ?? "").trim();
      object.heading = main && typed.length ? [main, ...typed.map((piece) => piece.text)].join(" -- ") : object.heading;
      object.subdivisions = main ? typed.map((piece) => piece.kind) : [];
    } else if (cell.dataset.type === "bool") object[cell.dataset.name] = cell.checked;
    else if (cell.dataset.type === "number") object[cell.dataset.name] = cell.value.trim() ? Number(cell.value.trim()) : null;
    // The control number of a record approved from a source (editing.md, item 54); none
    // sends nothing, and the heading keeps the links it had.
    else if (cell.dataset.type === "links") {
      if (cell.value.trim()) object[cell.dataset.name] = [{ kind: "authority_record", value: cell.value.trim() }];
    }
    else object[cell.dataset.name] = cell.hasAttribute("data-optional") && !cell.value.trim() ? null : cell.value;
  }
  return object;
}

function fieldValue(field) {
  const part = field.querySelector("[data-shape]");
  if (!part) return null;
  switch (part.dataset.shape) {
    case "text": {
      const value = part.querySelector("input, textarea").value;
      return part.hasAttribute("data-required") || value.trim() ? value : null;
    }
    case "select":
      return part.querySelector("select").value || null;
    case "values":
      return [...part.querySelectorAll(".form-rows select, .form-rows input")].map((input) => input.value).filter((value) => value.trim());
    case "rows":
      return [...part.querySelectorAll(".form-rows > .form-row")].map(rowObject);
    case "group":
      return rowObject(part.querySelector(".form-row"));
    case "check":
      return part.querySelector("input").checked;
    default:
      return null;
  }
}

// The rows of a BIBFRAME property are one change each, named by the property
// (bibframe-completo.md, items 24 to 26).
function changeOf(field, value) {
  const property = field.dataset.property;
  return property ? { [field.dataset.change]: { property, rows: value } } : { [field.dataset.change]: value };
}

export function snapshot(form) {
  const values = {};
  for (const field of form.querySelectorAll(".form-field[data-change]")) {
    values[fieldKey(field)] = JSON.stringify(fieldValue(field));
  }
  return values;
}

export function changes(form) {
  const before = JSON.parse(form.dataset.initial || "{}");
  const now = snapshot(form);
  const list = [];
  for (const field of form.querySelectorAll(".form-field[data-change]")) {
    const key = fieldKey(field);
    const value = now[key];
    // A select left empty has no value to send (a category cannot be cleared).
    if (value === before[key] || (value === "null" && field.querySelector("select:not(.cell)"))) continue;
    list.push(changeOf(field, JSON.parse(value)));
  }
  return list;
}

// A new record sends every filled field, the carried-over ones too (criacao.md, item 18).
export function filled(scope) {
  const list = [];
  for (const field of scope.querySelectorAll(".form-field[data-change]")) {
    const value = fieldValue(field);
    if (value === null || value === "" || (Array.isArray(value) && value.length === 0)) continue;
    list.push(changeOf(field, value));
  }
  return list;
}

// The record templates demand by the record, not by the block (record-templates.md, item 8a):
// a new one says the choice of its form, and a stored one which Instance its form is of.
function templateOf(form) {
  const template = form.querySelector(".form-lens-choice")?.value;
  return template ? { template } : {};
}

function editedFrom(form) {
  const instance = form.querySelector(".form-lens")?.dataset.instance;
  return instance ? { instance: Number(instance) } : {};
}

function createBody(form) {
  // The server keeps the draft's MARC; the page only names it (estacao-de-captura.md, item 14).
  const draft = form.querySelector(".draft-note")?.dataset.draft;
  if (form.dataset.create !== "family") return { changes: filled(form), ...(draft && { draft }), ...templateOf(form) };
  const part = (name) => form.querySelector(`[data-part="${name}"]`);
  const body = { work: filled(part("work")), instance: filled(part("instance")), ...templateOf(form) };
  // "+ Work" names how the new Work stands to the stored one (criacao.md, item 24).
  const relation = form.querySelector('input[name="relation"]:checked');
  if (relation) body.relation = relation.value;
  if (draft) body.draft = draft;
  return body;
}

const dirty = (form) => changes(form).length > 0;

// A form or an item grid with something not sent yet.
export function dirtyForm(scope) {
  return [...scope.querySelectorAll(".record-form, elz-item-grid")].find((editor) => (editor.localName === "elz-item-grid" ? editor.dirty : dirty(editor))) ?? null;
}

function askDiscard(form) {
  const prompt = form.querySelector(".form-discard");
  if (!prompt) return;
  // The question is of no use inside a closed family: the family opens to ask it.
  const family = form.closest(".family-focus");
  if (family) openFamily(family);
  prompt.hidden = false;
  form.closest(".card")?.scrollIntoView({ block: "nearest" });
  prompt.querySelector('[data-action="keep"], [data-grid="keep"]')?.focus();
}

function startForm(card) {
  const form = card.querySelector(".record-form");
  if (!form) return;
  form.dataset.initial = JSON.stringify(snapshot(form));
  startLens(form);
}

function clearErrors(form) {
  const alert = form.querySelector(".form-alert");
  if (alert) alert.hidden = true;
  for (const error of form.querySelectorAll(".field-error")) error.hidden = true;
  for (const field of form.querySelectorAll(".form-field.invalid")) field.classList.remove("invalid");
  for (const row of form.querySelectorAll(".form-row.invalid-row")) row.classList.remove("invalid-row");
}

export function showAlert(form, text) {
  const alert = form.querySelector(".form-alert");
  if (!alert) return;
  alert.textContent = text;
  alert.hidden = false;
}

// The answer to a save says where to undo it (undo.md, item 24): the page's notice offers it.
function offerUndo(response) {
  const address = response.headers.get("X-Elzevir-Undo");
  if (address) document.dispatchEvent(new CustomEvent("elzevir-saved", { detail: address }));
}

export async function reloadFields(card) {
  card.querySelector(".all-fields-box")?.remove();
  delete card.dataset.fieldsState;
  await loadFields(card);
}

function showFieldErrors(form, answer) {
  for (const error of answer.errors) {
    const named = `.form-field[data-error="${error.field}"]`;
    // A new family has a block for the Work and one for the Instance.
    const field = (error.part && form.querySelector(`[data-part="${error.part.toLowerCase()}"] ${named}`)) ?? form.querySelector(named);
    const line = field?.querySelector(".field-error");
    if (!field || !line) continue;
    field.classList.add("invalid");
    unhide(field);
    // A field of rows may name its rows; their messages are listed one after another.
    if (error.row !== undefined) {
      field.querySelectorAll(".form-rows > .form-row")[error.row]?.classList.add("invalid-row");
      line.textContent = line.hidden ? error.message : `${line.textContent} ${error.message}`;
    } else line.textContent = error.message;
    line.hidden = false;
  }
  // The refused row, when the field names one, is where the correction goes.
  const refused = form.querySelector(".invalid-row :is(input:not([type=hidden]), select, textarea)");
  (refused ?? form.querySelector(".form-field.invalid input, .form-field.invalid textarea, .form-field.invalid select"))?.focus();
}

async function submitForm(form) {
  if (form.dataset.create) return submitNew(form);
  const card = form.closest(".card");
  const list = changes(form);
  clearErrors(form);
  if (!card || list.length === 0) return;
  // The notice of the edit before this one says nothing of this one.
  const told = form.querySelector(".form-saved");
  if (told) told.hidden = true;
  const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
  let response;
  try {
    response = await fetch(form.dataset.endpoint, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
      // An authority's edit also says how many Works the form told (autoridades.md, item 47).
      body: JSON.stringify({ version: Number(form.dataset.version), changes: list, ...(form.dataset.works && { works: Number(form.dataset.works) }), ...editedFrom(form) }),
    });
  } catch {
    showAlert(form, form.dataset.failed);
    return;
  }
  if (response.ok) {
    offerUndo(response);
    const title = list.find((change) => "Title" in change)?.Title;
    if (title !== undefined) {
      const shown = card.querySelector(".title-main");
      if (shown) shown.textContent = title.trim();
    }
    // An authority shows its new heading at once (autoridades.md).
    const heading = list.find((change) => "Heading" in change)?.Heading;
    if (heading !== undefined) {
      const shown = card.querySelector(".field-value");
      if (shown) shown.textContent = heading.trim();
    }
    await reloadFields(card);
    const saved = card.querySelector(".form-saved");
    if (saved) saved.hidden = false;
    return;
  }
  if (response.status === 409) return showAlert(form, form.dataset.stale);
  if (response.status === 422) {
    const answer = await response.json().catch(() => null);
    if (answer?.errors) {
      showFieldErrors(form, answer);
      if (answer.merge) offerMerge(form, answer.merge);
      return;
    }
  }
  showAlert(form, form.dataset.failed);
}

// A rename to another authority's heading offers "Merge with it…": the merge dialog of
// this authority with the other one chosen (authority-merge.md, item 15). The click goes
// through the same handler as the block's merge button.
function offerMerge(form, merge) {
  const line = form.querySelector('.form-field[data-error="heading"] .field-error');
  if (!line) return;
  const button = document.createElement("button");
  button.type = "button";
  button.className = "merge-offer";
  button.dataset.action = "merge-authority";
  button.dataset.merge = merge.endpoint;
  button.dataset.choose = merge.choose;
  button.textContent = merge.label;
  line.append(" ", button);
}

// Creating (criacao.md, items 13 to 20). The blank form comes from the server, with what
// carries over from the record created before in this tab.
const PREVIOUS = "elzevir.catalog.previous";
// Whether the last draft brought opened its Items next, and the Instance to open them for
// (copy-cataloging.md, item 27d).
const ITEMS_NEXT = "elzevir.catalog.items-next";
const ITEMS_OF = "elzevir.catalog.items-of";

function remember(key, value) {
  try {
    sessionStorage.setItem(key, value);
  } catch {
    // Storage blocked: the next new family starts blank.
  }
}

function recalled(key) {
  try {
    return sessionStorage.getItem(key);
  } catch {
    return null;
  }
}

function newPanel() {
  return document.querySelector(".new-record-panel");
}

function closeNew() {
  newPanel()?.remove();
}

// The pile's button: turning it on may change the page, so an edit under way is asked
// about first, as before any other change of page.
function pile() {
  const pending = inPile() ? null : dirtyForm(document);
  if (pending) askDiscard(pending);
  else togglePile();
}

// The form closed without creating; in a pile the next book starts (pile-cataloging.md,
// item 12).
function leaveNew() {
  closeNew();
  nextBook();
}

async function openNew(url, place) {
  const pending = dirtyForm(document);
  if (pending) return askDiscard(pending);
  closeNew();
  let html;
  try {
    const response = await fetch(url, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (!response.ok) return;
    html = await response.text();
  } catch {
    return; // nothing opened; the key or button tries again
  }
  const panel = document.createElement("section");
  panel.className = "new-record-panel";
  panel.dataset.url = url;
  // Server-rendered by Askama, which escapes every value.
  panel.innerHTML = html;
  place(panel);
  const form = panel.querySelector(".record-form");
  if (!form) return;
  form.dataset.initial = JSON.stringify(snapshot(form));
  startLens(form);
  const items = form.querySelector('[name="draft-items"]');
  // The pile opens the Items of every book by itself.
  if (inPile()) items?.closest("label").remove();
  else if (items) items.checked = recalled(ITEMS_NEXT) === "yes";
  panel.scrollIntoView({ block: "nearest" });
  // The cursor goes to the first empty field (item 13).
  const empty = [...form.querySelectorAll(".form-field input[type=text], .form-field textarea")].find((input) => !input.value && input.getClientRects().length);
  (empty ?? form.querySelector(".form-field :is(input, textarea, select)"))?.focus();
  pileStep("check");
}

// `content` starts the family with the default values of that content type, and with
// nothing of the previous record (record-creation.md, item 41).
async function newFamily(isbn, content) {
  const params = new URLSearchParams();
  const previous = recalled(PREVIOUS);
  if (content) params.set("comecar", content);
  else if (previous) params.set("from", previous);
  // A scanned ISBN the catalog does not have (bipe.md, item 10).
  if (isbn) params.set("isbn", isbn);
  const query = params.toString();
  await openNew(`/equipe/acervo/nova${query ? `?${query}` : ""}`, (panel) => {
    const families = document.getElementById("families");
    if (families) families.before(panel);
    else document.querySelector(".catalog")?.append(panel);
  });
  // A scanned ISBN the catalog lacks goes to the sources at once (item 6).
  const form = newPanel()?.querySelector(".record-form");
  if (form && stationOf(form)?.hasAttribute("data-auto")) {
    toggleStation(form, true);
    searchStation(form);
  }
}

// "+ Work" beside the Work of Instance `from` (criacao.md, items 23 to 25).
function newWork(from) {
  openNew(`/equipe/acervo/instancia/${encodeURIComponent(from)}/nova-obra`, (panel) => {
    const grid = document.querySelector(".family-focus[open] > .family-grid");
    if (grid) grid.after(panel);
    else document.getElementById("families")?.before(panel);
  });
}

// "New part": a new family contained in Instance `host` (parts-and-host.md, item 23).
function newPart(host) {
  openNew(`/equipe/acervo/nova?parte_de=${encodeURIComponent(host)}`, (panel) => {
    const families = document.getElementById("families");
    if (families) families.before(panel);
    else document.querySelector(".catalog")?.append(panel);
  });
}

function newInstance(from, copy) {
  openNew(`/equipe/acervo/instancia/${encodeURIComponent(from)}/nova${copy ? "?copiar=1" : ""}`, placeBelowFamily);
}

// A Work left without Instances gets its first one from its own block (moving.md, item 27).
function newInstanceOfWork(work) {
  openNew(`/equipe/acervo/obra/${encodeURIComponent(work)}/nova-instancia`, placeBelowFamily);
}

function placeBelowFamily(panel) {
  const grid = document.querySelector(".family-focus[open] > .family-grid");
  if (grid) grid.after(panel);
  else document.getElementById("families")?.before(panel);
}

// A draft whose Work the catalog has: only its Instance goes under that Work, or it is
// another Work of the same family (copy-cataloging.md, items 27b and 27c).
async function bringDraft(button) {
  const { draft, work, beside, family } = button.dataset;
  const query = `rascunho=${encodeURIComponent(draft)}`;
  await openNew(work
    ? `/equipe/acervo/obra/${encodeURIComponent(work)}/nova-instancia?${query}`
    : `/equipe/acervo/instancia/${encodeURIComponent(beside)}/nova-obra?${query}`, placeBelowFamily);
  const form = newPanel()?.querySelector(".record-form");
  if (form && family) form.dataset.family = family;
}

// 1 brings the Work and the Instance of the record in focus, 2 only the Instance under the
// Work that is likely the same, and 3 only the Work (copy-cataloging.md, item 27a).
function bringByNumber(event) {
  const line = event.target.closest(".draft-line");
  if (!line || event.ctrlKey || event.altKey || event.metaKey) return false;
  const wanted = event.key === "1"
    ? event.target.closest(".draft")?.querySelector('[data-action="draft-approve"]') ?? line.querySelector('[data-action="draft-approve"]')
    : event.key === "2" ? line.querySelector('[data-action="draft-instance"][data-likely]')
    : event.key === "3" && line.querySelector('[data-action="draft-work"]');
  if (!wanted) return false;
  event.preventDefault();
  wanted.click();
  return true;
}

// The stored record beside the one found, under its line (copy-cataloging.md, items 25 to
// 25b). The button opens and closes it.
async function compareDraft(button) {
  const open = button.closest("li").querySelector(".draft-comparison");
  if (open) return leaveComparison(open);
  const { comparison, draft } = button.dataset;
  const address = `${comparison}${comparison.includes("?") ? "&" : "?"}rascunho=${encodeURIComponent(draft)}`;
  const shown = await readComparison(address);
  button.closest("li").append(shown);
  if (shown.dataset.endpoint) button.setAttribute("aria-expanded", "true");
  shown.dataset.address = address;
  shown.focus();
}

// The comparison at `address`, or the words of why there is none.
async function readComparison(address) {
  const box = document.createElement("template");
  const response = await fetch(address, { credentials: "same-origin", headers: { Accept: "text/html" } }).catch(() => null);
  if (response?.ok) {
    // Server-rendered by Askama, which escapes every value.
    box.innerHTML = await response.text();
    return box.content.querySelector(".draft-comparison");
  }
  const said = document.createElement("p");
  said.className = "draft-comparison";
  said.tabIndex = -1;
  said.textContent = response ? await response.text() : document.querySelector(".draft-sources").dataset.failed;
  return said;
}

// Closes the comparison. Marks not added yet are said first; the next time closes it.
function leaveComparison(shown) {
  const marked = shown.querySelector('[name="part"]:checked');
  if (marked && shown.dataset.warned === undefined) {
    shown.dataset.warned = "";
    shown.querySelector(".draft-comparison-said").textContent = shown.dataset.unsaved;
    return;
  }
  const button = shown.closest("li").querySelector('[data-action="draft-compare"]');
  shown.remove();
  button.setAttribute("aria-expanded", "false");
  button.focus();
}

// Adds the marked parts to their block, and shows the two records again.
async function completeBlock(button) {
  const shown = button.closest(".draft-comparison");
  const block = button.closest(".draft-comparison-block");
  const said = shown.querySelector(".draft-comparison-said");
  const parts = [...block.querySelectorAll('[name="part"]:checked')].map((box) => box.value);
  if (parts.length === 0) {
    said.textContent = shown.dataset.none;
    block.querySelector('[name="part"]').focus();
    return;
  }
  button.disabled = true;
  const response = await fetch(shown.dataset.endpoint, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": document.querySelector(".catalog")?.dataset.csrf ?? "" },
    body: JSON.stringify({ draft: shown.dataset.draft, block: block.dataset.block, version: Number(block.dataset.version), parts }),
  }).catch(() => null);
  button.disabled = false;
  if (response?.status === 422) {
    const answer = await response.json().catch(() => null);
    said.textContent = answer?.errors?.map((error) => error.message).join(" ") ?? shown.dataset.failed;
    return button.focus();
  }
  if (!response?.ok && response?.status !== 409) {
    said.textContent = shown.dataset.failed;
    return button.focus();
  }
  if (response.ok) offerUndo(response);
  const again = await readComparison(shown.dataset.address);
  again.dataset.address = shown.dataset.address;
  shown.replaceWith(again);
  again.focus();
  const line = again.querySelector(".draft-comparison-said");
  if (line) line.textContent = response.ok ? shown.dataset.done : shown.dataset.stale;
  // The marks of the other block are not lost with the new table.
  for (const other of shown.querySelectorAll(".draft-comparison-block")) {
    if (response.ok && other === block) continue;
    for (const box of other.querySelectorAll('[name="part"]:checked')) {
      const same = [...again.querySelectorAll(`[data-block="${other.dataset.block}"] [name="part"]`)].find((one) => one.value === box.value);
      if (same && response.ok) same.checked = true;
    }
  }
}

// "+ Authority" links an authority to the Work in focus, or to the family's first Work
// (autoridades.md); the form names that Work.
function linkAuthority(button) {
  const family = button.closest(".family-focus");
  const focusedCard = family?.querySelector(".card.focused");
  const edition = focusedCard?.dataset.level === "instance" ? focusedCard : null;
  const named = focusedCard?.dataset.level === "work" ? focusedCard : family?.querySelector(edition ? `[data-node="${edition.dataset.parent.split(" ")[0]}"]` : ".card-work");
  const work = named ?? family?.querySelector(".card-work");
  const id = work?.dataset.node?.slice(1);
  if (!id) return;
  // A place of publication and who contributed to one edition go to one Instance of the
  // Work: the one in focus, the first, or the one chosen.
  const instances = [...family.querySelectorAll(`.card-instance[data-parent~="w${id}"]`)];
  const first = (edition ?? instances[0])?.dataset.node.slice(1);
  const query = first ? `?instancia=${encodeURIComponent(first)}` : "";
  openNew(`/equipe/acervo/obra/${encodeURIComponent(id)}/autoridade/nova${query}`, (panel) => {
    const heading = panel.querySelector(".new-record-heading");
    const title = work.querySelector(".title-main")?.textContent;
    if (heading && title) heading.append(`: ${title}`);
    const form = panel.querySelector(".record-form");
    if (form && instances.length > 1) form.querySelector(".form-fields")?.append(instanceChoice(form, instances, button.dataset.instanceLabel));
    family.querySelector(".family-grid")?.after(panel);
  });
}

// The Instance those go to, named by the first values on its card.
// It changes the address the form is sent to, not the form's values.
function instanceChoice(form, instances, caption) {
  const label = document.createElement("label");
  label.className = "form-label link-instance";
  const text = document.createElement("span");
  text.textContent = caption ?? "";
  const select = document.createElement("select");
  for (const card of instances) {
    const option = document.createElement("option");
    option.value = card.dataset.node.slice(1);
    option.selected = form.dataset.endpoint.endsWith(`instancia=${option.value}`);
    option.textContent = [...card.querySelectorAll(".field-value")].slice(0, 3).map((value) => value.textContent.trim()).join(" · ");
    select.append(option);
  }
  select.addEventListener("change", () => {
    form.dataset.endpoint = form.dataset.endpoint.replace(/instancia=\d+/, `instancia=${encodeURIComponent(select.value)}`);
  });
  label.append(text, select);
  return label;
}

// With a family open, N adds an Instance to the Work in focus (or its first Work);
// otherwise it starts a new family (item 14).
function newFromKey() {
  const open = document.querySelector(".family-focus[open]");
  if (!open) return newFamily();
  const header = open.querySelector("[data-action=new-instance]");
  const from = header ? focusedInstance(header) : null;
  return from ? newInstance(from) : newFamily();
}

// A creation may be sent again from the duplicates panel: "Create anyway" repeats it as
// confirmed, "Add as Instance of this Work" sends the Instance part to that Work
// (criacao.md, items 33 and 34).
const pendingCreation = new WeakMap();

async function submitNew(form, options = {}) {
  clearErrors(form);
  form.querySelector(".duplicates")?.remove();
  const endpoint = options.endpoint ?? form.dataset.endpoint;
  const body = options.body ?? createBody(form);
  const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
  let response;
  try {
    response = await fetch(endpoint, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
      body: JSON.stringify(body),
    });
  } catch {
    showAlert(form, form.dataset.failed);
    return;
  }
  // A link answers with the Work's new version; a creation with 201.
  if (response.status === 201 || (form.dataset.create === "authority" && response.ok)) {
    offerUndo(response);
    const answer = await response.json().catch(() => ({}));
    // Nothing is pending any more: the panel goes before the page moves.
    form.dataset.initial = JSON.stringify(snapshot(form));
    await rememberCreated(form, answer.instance);
    expectItems(answer.instance);
    const items = form.querySelector('[name="draft-items"]');
    if (items) {
      remember(ITEMS_NEXT, items.checked ? "yes" : "no");
      if (items.checked && answer.instance) remember(ITEMS_OF, String(answer.instance));
    }
    const family = options.family ?? form.dataset.family;
    if (family) {
      goTo(family);
    } else if (form.dataset.create === "work") {
      // It has no Instance yet: its family opens, with "+ Instance" in it.
      goTo(answer.family);
    } else if (form.dataset.create === "family") {
      remember(PREVIOUS, String(answer.instance));
      if (answer.family) location.assign(answer.family);
      else location.reload();
    } else {
      location.reload();
    }
    return;
  }
  if (response.status === 409) {
    const answer = await response.json().catch(() => null);
    if (answer?.duplicates) return showDuplicates(form, answer.duplicates, { endpoint, body, family: options.family });
  }
  if (response.status === 422) {
    const answer = await response.json().catch(() => null);
    const expired = answer?.errors?.find((error) => error.field === "draft");
    if (expired) return showAlert(form, expired.message);
    if (answer?.errors) return showFieldErrors(form, answer);
  }
  showAlert(form, form.dataset.failed);
}

// "Keep as default values": the form's values start the next records of its content type
// (record-creation.md, items 38 to 40). A type that has a set already asks for a second
// press, which names the version it replaces.
async function keepDefaults(form, button) {
  clearErrors(form);
  const answered = form.querySelector(".defaults-answer");
  const say = (text) => {
    answered.textContent = text;
    answered.hidden = false;
  };
  answered.hidden = true;
  form.querySelector(".form-alert").hidden = true;
  const body = createBody(form);
  if (button.dataset.replaces) body.replaces = Number(button.dataset.replaces);
  delete button.dataset.replaces;
  button.textContent = button.dataset.keep;
  let response;
  try {
    response = await fetch("/equipe/acervo/nova/padrao", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": document.querySelector(".catalog")?.dataset.csrf ?? "" },
      body: JSON.stringify(body),
    });
  } catch {
    showAlert(form, form.dataset.failed);
    return;
  }
  const answer = await response.json().catch(() => null);
  if (response.ok && answer) return say(answer.message);
  if (response.status === 409 && answer?.replaces) {
    button.dataset.replaces = String(answer.replaces);
    button.textContent = button.dataset.replace;
    return say(answer.message);
  }
  if (response.status === 422 && answer?.errors) return showFieldErrors(form, answer);
  showAlert(form, form.dataset.failed);
}

// The records the new one may repeat go above the form's buttons, never in its place.
function showDuplicates(form, html, sent) {
  pendingCreation.set(form, sent);
  const actions = form.querySelector(".form-actions");
  const holder = document.createElement("div");
  holder.innerHTML = html;
  const panel = holder.firstElementChild;
  if (!panel) return;
  if (actions) actions.before(panel);
  else form.append(panel);
  panel.querySelector(".duplicate-open, .duplicate-anyway")?.focus();
}

document.addEventListener("click", (event) => {
  const button = event.target instanceof Element ? event.target.closest(".duplicates [data-action]") : null;
  const form = button?.closest("form");
  const sent = form ? pendingCreation.get(form) : null;
  if (!button || !sent) return;
  event.preventDefault();
  if (button.dataset.action === "create-anyway") {
    submitNew(form, { ...sent, body: { ...sent.body, confirmed: true } });
  } else if (button.dataset.action === "use-work") {
    const instance = form.querySelector('[data-part="instance"]');
    submitNew(form, {
      endpoint: `/equipe/acervo/obra/${encodeURIComponent(button.dataset.work)}/instancias`,
      body: { ...createBody(form), work: undefined, instance: undefined, changes: instance ? filled(instance) : [] },
      family: button.dataset.family,
    });
  }
});

// The capture station (estacao-de-captura.md, items 1 to 6): it takes the place of the
// form's blocks while open; the servers are asked in one search, and each answer shows
// as it arrives (copy-cataloging.md, items 13 to 15b).
function stationOf(form) {
  return form.querySelector(".draft-station");
}

function stationOpen(form) {
  const station = stationOf(form);
  return Boolean(station && !station.hidden);
}

function toggleStation(form, open) {
  const station = stationOf(form);
  if (!station) return;
  station.hidden = !open;
  for (const part of form.querySelectorAll(".form-index, .form-part, .form-actions, .draft-tools")) part.hidden = open;
  pileStep(open ? "draft" : "check");
  if (!open) {
    stopSearch(station);
    form.querySelector(".form-field input, .form-field textarea")?.focus();
    return;
  }
  const title = station.querySelector('input[name="title"]');
  const typed = form.querySelector('[data-part="work"] .form-field[data-change="Title"] input');
  if (title && !title.value && typed?.value) title.value = typed.value;
  const isbn = station.querySelector('input[name="isbn"]');
  const first = isbn && !isbn.value && title?.value ? title : isbn;
  first?.focus();
  // Another reading replaces the ISBN instead of joining it (pile-cataloging.md, item 7).
  first?.select();
}

// The arrows walk the drafts of every source, from the query to the last one and back
// (pile-cataloging.md, item 7).
function walkDrafts(form, event) {
  const station = stationOf(form);
  // What is inside a closed list of sources is not a stop.
  const stops = [...station.querySelectorAll('[data-action="draft-approve"], [data-action="draft-instance"], [data-action="draft-expression"], [data-action="draft-compare"], .draft-others summary, [data-action="draft-again"], [data-action="draft-more"]')]
    .filter((stop) => stop.checkVisibility());
  const at = stops.indexOf(event.target);
  if (at < 0 && !(event.key === "ArrowDown" && event.target.closest(".draft-query input"))) return;
  event.preventDefault();
  const next = at + (event.key === "ArrowDown" ? 1 : -1);
  if (next < 0) station.querySelector('input[name="isbn"]')?.focus();
  else stops[next]?.focus();
}

function stationQuery(station, page) {
  const params = new URLSearchParams();
  for (const input of station.querySelectorAll(".draft-query input")) {
    if (input.value.trim()) params.set(input.name, input.value);
  }
  if (page) params.set("page", String(page));
  return params;
}

// The search under way of each station.
const searches = new WeakMap();

// Tells `hear` each event of a server-sent stream, until it ends or `wanted` says no.
async function eachEvent(response, wanted, hear) {
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let text = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done || !wanted()) return;
    text += value;
    const events = text.split("\n\n");
    text = events.pop();
    for (const event of events) {
      const lines = event.split("\n");
      const part = (name) => lines.find((line) => line.startsWith(`${name}: `))?.slice(name.length + 2);
      // A line that only says the stream is alive has no event.
      if (part("event")) hear(part("event"), JSON.parse(part("data")));
    }
  }
}

function stopSearch(station) {
  searches.get(station)?.abort();
}

// Puts the lines an answer changed in the list of the search, the most complete first
// (copy-cataloging.md, items 23 to 24b). The line that has the focus stays where it is.
function joinLines(station, slot) {
  const joined = slot.querySelector(".draft-joined");
  const list = station.querySelector(".draft-lines");
  if (!joined || !list) return;
  if (station.dataset.search !== joined.dataset.search) {
    // The kept search expired, and its drafts with it.
    list.replaceChildren();
    station.dataset.search = joined.dataset.search;
  }
  const points = (line) => Number(line.dataset.points);
  for (const line of [...joined.content.children]) {
    const old = [...list.children].find((other) => other.dataset.line === line.dataset.line);
    const held = old?.contains(document.activeElement);
    const open = old?.querySelector(".draft-others")?.open;
    if (open && line.querySelector(".draft-others")) line.querySelector(".draft-others").open = true;
    const beside = old?.querySelector(".draft-comparison");
    const inside = beside?.contains(document.activeElement) ? document.activeElement : null;
    if ("gone" in line.dataset) {
      old?.remove();
      if (held) focusDrafts(station);
    } else if (held) {
      const key = document.activeElement.dataset.draft;
      old.replaceWith(line);
      const same = [...line.querySelectorAll("[data-draft]")].find((button) => button.dataset.draft === key);
      // A record that is no longer the first is behind it now, in sight.
      const behind = same?.closest(".draft-others");
      if (behind) behind.open = true;
      (same ?? line.querySelector('[data-action="draft-approve"]')).focus();
      keepComparison(line, beside, inside);
    } else {
      old?.remove();
      const next = [...list.children].find((other) => points(other) < points(line));
      list.insertBefore(line, next ?? null);
      keepComparison(line, beside, null);
    }
  }
  joined.remove();
}

// An open comparison, with its marks and the focus in it, stays with the line that took the
// place of its own.
function keepComparison(line, beside, inside) {
  if (!beside?.dataset.address) return;
  const button = [...line.querySelectorAll('[data-action="draft-compare"]')].find((one) => beside.dataset.address.startsWith(one.dataset.comparison));
  if (!button) return;
  button.closest("li").append(beside);
  button.setAttribute("aria-expanded", "true");
  inside?.focus();
}

// The first draft that came, or the search itself.
function focusDrafts(station) {
  const next = station.querySelector('[data-action$="-approve"]')
    ?? station.querySelector('.draft-query input, [data-action="authority-search"]');
  (next ?? station.closest(".form-row")?.querySelector('.cell[data-name="heading"]'))?.focus();
}

// Asks every server the operator chose, in one search. The page leaves a server that is
// still to answer saying why it did not: stopped, or the search broke.
async function askServers(station, params, refine) {
  stopSearch(station);
  const search = new AbortController();
  searches.set(station, search);
  const list = station.querySelector(".draft-sources");
  const state = station.querySelector(".draft-search-state");
  const status = state.querySelector(".draft-status");
  const stop = state.querySelector('[data-action="draft-stop"]');
  const slot = (server) => list.querySelector(`:scope > [data-server="${server}"]`);
  const say = (one, text) => { one.querySelector(".draft-answer").textContent = text; };
  const waiting = new Set(list.children);
  station.querySelector(".draft-query-error").hidden = true;
  station.dataset.asked = params.toString();
  station.querySelector(".draft-lines")?.replaceChildren();
  offerLast(station);
  delete station.dataset.search;
  status.textContent = state.dataset.waiting;
  stop.hidden = false;
  for (const one of waiting) say(one, state.dataset.queued);
  let said = null;
  try {
    const endpoint = list.dataset.endpoint ?? "/equipe/acervo/fontes";
    const response = await fetch(`${endpoint}?${params}`, {
      credentials: "same-origin",
      headers: { Accept: "text/event-stream" },
      signal: search.signal,
    });
    if (response.status === 422) {
      const error = station.querySelector(".draft-query-error");
      error.textContent = await response.text();
      error.hidden = false;
      for (const one of waiting) say(one, "");
      waiting.clear();
      said = "";
    } else if (response.ok) {
      const wanted = () => {
        // Closing the form takes its search with it.
        if (!station.isConnected) search.abort();
        return !search.signal.aborted;
      };
      await eachEvent(response, wanted, (name, { server, body }) => {
        const one = server === undefined ? null : slot(server);
        if (name === "servers") {
          // Server-rendered by Askama, which escapes every value.
          list.innerHTML = body;
          waiting.clear();
          for (const each of list.children) {
            waiting.add(each);
            say(each, state.dataset.queued);
          }
        } else if (name === "started" && one) {
          say(one, list.dataset.waiting);
        } else if (name === "answer" && one) {
          waiting.delete(one);
          // Server-rendered by Askama, which escapes every value.
          one.querySelector(".draft-answer").innerHTML = body;
          one.dataset.query = params.toString();
          joinLines(station, one);
          refine?.(one);
        } else if (name === "ended") {
          said = body;
        }
      });
    }
  } catch {
    // Said below: stopped, or the search broke.
  }
  // Another search took its place.
  if (searches.get(station) !== search) return;
  const stopped = search.signal.aborted;
  for (const one of waiting) say(one, stopped ? state.dataset.stopped : list.dataset.failed);
  status.textContent = said ?? (stopped ? state.dataset.ended : list.dataset.failed);
  if (document.activeElement === stop) {
    // The button goes away; the drafts that came, or the search itself, take its focus.
    focusDrafts(station);
  }
  stop.hidden = true;
  if (!stopped) offerLast(station, params);
}

// Asks one server: the next page of its answer, or one just added to the choice.
async function askSource(station, slot, params, again = false) {
  const answer = slot.querySelector(".draft-answer");
  const list = station.querySelector(".draft-sources");
  answer.textContent = list.dataset.waiting;
  let response;
  try {
    const endpoint = list.dataset.endpoint ?? "/equipe/acervo/fontes";
    const anew = (again ? "&again=1" : "") + (station.dataset.search ? `&search=${encodeURIComponent(station.dataset.search)}` : "");
    response = await fetch(`${endpoint}/${encodeURIComponent(slot.dataset.server)}?${params}${anew}`, {
      credentials: "same-origin",
      headers: { Accept: "text/html" },
    });
  } catch {
    answer.textContent = list.dataset.failed;
    return;
  }
  if (response.status === 422) {
    // An empty or long query: one message for the whole station.
    const error = station.querySelector(".draft-query-error");
    error.textContent = await response.text();
    error.hidden = false;
    answer.textContent = "";
    return;
  }
  if (!response.ok) {
    answer.textContent = list.dataset.failed;
    return;
  }
  // Server-rendered by Askama, which escapes every value.
  answer.innerHTML = await response.text();
  slot.dataset.query = params.toString();
  joinLines(station, slot);
}

// Which servers this operator's search asks (copy-cataloging.md, items 4c to 4f). Each box
// is kept at once; the servers still asked keep their answers, and one just ticked answers
// the search already made.
async function keepChoice(station, change, focused) {
  const box = station.querySelector(".draft-choice-box");
  const choice = box.querySelector(".draft-choice");
  const body = JSON.stringify({ records: choice.dataset.records, ...change });
  const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
  let html = null;
  try {
    const response = await fetch("/equipe/acervo/servidores-da-busca", {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json", "x-elzevir-csrf": token },
      body,
    });
    if (response.ok) html = await response.text();
  } catch {
    // Said below, as any other failure.
  }
  if (html === null) {
    const ticked = change.server && choice.querySelector(`[data-server="${change.server}"]`);
    if (ticked) ticked.checked = !change.asked;
    const said = choice.querySelector(".draft-choice-said");
    said.textContent = choice.dataset.failed;
    said.hidden = false;
    return;
  }
  const answer = document.createElement("template");
  // Server-rendered by Askama, which escapes every value.
  answer.innerHTML = html;
  const held = box.contains(document.activeElement);
  box.replaceChildren(...answer.content.querySelector(".draft-choice-box").childNodes);
  box.querySelector(".draft-choice").open = true;
  if (held) (box.querySelector(focused) ?? box.querySelector("summary")).focus();
  const list = station.querySelector(".draft-sources");
  const before = new Map([...list.children].map((slot) => [slot.dataset.server, slot]));
  const added = [];
  list.replaceChildren(...[...answer.content.querySelectorAll(".draft-source")].map((slot) => {
    const kept = before.get(slot.dataset.server);
    if (!kept) added.push(slot);
    return kept ?? slot;
  }));
  if (station.dataset.asked === undefined) return;
  for (const slot of added) askSource(station, slot, new URLSearchParams(station.dataset.asked));
}

// One change after the other, so that the last answer shows them all.
const choicesWaiting = new WeakMap();
function changeChoice(station, change, focused) {
  if (!station) return;
  const next = (choicesWaiting.get(station) ?? Promise.resolve()).then(() => keepChoice(station, change, focused));
  choicesWaiting.set(station, next);
}

document.addEventListener("change", (event) => {
  const input = event.target;
  if (!(input instanceof HTMLInputElement) || !input.matches(".draft-choice [data-server]")) return;
  const server = Number(input.dataset.server);
  changeChoice(input.closest(".draft-station, .authority-station"), { server, asked: input.checked }, `[data-server="${server}"]`);
});

// Brings what is outside the list of servers, from `path`, to the lines of the search
// (copy-cataloging.md, items 34 to 35d). Another request from the same `box` takes the place
// of this one, and a refusal gives the focus to `input`.
const outsideRequests = new WeakMap();
async function bringOutside(station, box, path, params, input) {
  const answer = box.querySelector(".draft-answer");
  const request = {};
  outsideRequests.set(box, request);
  answer.textContent = box.dataset.waiting;
  params.set("search", station.dataset.search ?? "");
  let said = null;
  let ok = false;
  try {
    const response = await fetch(`/equipe/acervo/fontes/${path}?${params}`, {
      credentials: "same-origin",
      headers: { Accept: "text/html" },
    });
    ok = response.ok;
    if (ok || response.status === 422) said = await response.text();
  } catch {
    // Said below, as any other failure.
  }
  if (outsideRequests.get(box) !== request || !station.isConnected) return;
  if (!ok) {
    answer.textContent = said ?? box.dataset.failed;
    if (said !== null) input.focus();
    return;
  }
  // Server-rendered by Askama, which escapes every value.
  answer.innerHTML = said;
  const first = answer.querySelector(".draft-joined")?.content.querySelector(".draft-line:not([data-gone])")?.dataset.line;
  joinLines(station, answer);
  if (first && box.contains(document.activeElement)) {
    station.querySelector(`.draft-lines [data-line="${CSS.escape(first)}"] [data-action="draft-approve"]`)?.focus();
  }
}

function readAddress(form) {
  const station = stationOf(form);
  const box = station?.querySelector(".draft-by-address");
  const input = box?.querySelector('input[name="address"]');
  if (input) bringOutside(station, box, "endereco", new URLSearchParams({ address: input.value }), input);
}

function askLast(form) {
  const station = stationOf(form);
  const box = station?.querySelector(".draft-last");
  const input = station?.querySelector('.draft-query input[name="isbn"]');
  if (box) bringOutside(station, box, "ultimo-recurso", new URLSearchParams({ isbn: box.dataset.isbn }), input);
}

// The basic record is offered only after a search by ISBN that found nothing.
function offerLast(station, params) {
  const box = station.querySelector(".draft-last");
  if (!box) return;
  const isbn = params?.get("isbn") ?? "";
  box.hidden = !isbn || station.querySelector(".draft-lines")?.childElementCount > 0;
  box.dataset.isbn = isbn;
  box.querySelector(".draft-answer").replaceChildren();
}

function searchStation(form) {
  const station = stationOf(form);
  if (!station) return;
  askServers(station, stationQuery(station));
}

function nextPage(form, button) {
  const station = button.closest(".draft-station, .authority-station, .row-sources");
  const slot = button.closest(".draft-source");
  if (!station || !slot) return;
  const params = new URLSearchParams(slot.dataset.query ?? "");
  params.set("page", button.dataset.page);
  askSource(station, slot, params);
}

// Asks the server itself for an answer that was kept (copy-cataloging.md, item 16). The
// button goes with the old answer, so what takes its place takes the focus.
async function askAgain(button) {
  const station = button.closest(".draft-station, .authority-station, .row-sources");
  const slot = button.closest(".draft-source");
  if (!station || !slot) return;
  const answer = slot.querySelector(".draft-answer");
  answer.tabIndex = -1;
  answer.focus();
  await askSource(station, slot, new URLSearchParams(slot.dataset.query ?? ""), true);
  if (document.activeElement === answer) (slot.querySelector('[data-action$="-approve"]') ?? station.querySelector('[data-action$="-approve"]'))?.focus();
}

// The search of authority sources under the "+ Authority" row (fontes-de-autoridade.md,
// items 16 to 19): it asks with the name and class typed in the row.
function linkRow(form) {
  return form.querySelector('.form-field[data-change="Link"] .form-row');
}

function searchAuthorities(form) {
  const station = form.querySelector(".authority-station");
  const row = linkRow(form);
  if (!station || !row) return;
  station.querySelector(".draft-sources").hidden = false;
  const params = new URLSearchParams();
  params.set("name", row.querySelector('[data-name="heading"]').value);
  params.set("class", row.querySelector('[data-name="kind"]').value);
  askServers(station, params);
}

// Approving fills the row with the class, the heading and the control number; nothing is
// stored before "Link" (item 19).
function approveAuthority(form, button) {
  const row = linkRow(form);
  const station = form.querySelector(".authority-station");
  if (!row || !station) return;
  const kind = row.querySelector('[data-name="kind"]');
  kind.value = button.dataset.kind;
  kind.dispatchEvent(new Event("change", { bubbles: true }));
  const heading = row.querySelector('[data-name="heading"]');
  heading.value = button.dataset.heading;
  row.querySelector('[data-name="identifier"]').value = button.dataset.identifier;
  markNew(heading, false);
  const note = station.querySelector(".authority-approved");
  note.textContent = [`${note.dataset.from} ${button.dataset.source}`, button.dataset.identifier]
    .filter((part) => part.trim())
    .join(": ");
  note.hidden = false;
  station.querySelector(".draft-sources").hidden = true;
  // The search has its answer.
  stopSearch(station);
  searches.delete(station);
  station.querySelector(".draft-search-state .draft-status").textContent = "";
  station.querySelector('[data-action="draft-stop"]').hidden = true;
  heading.focus();
}

// A heading changed by hand no longer is the approved one: its control number goes.
document.addEventListener("input", (event) => {
  const input = event.target;
  if (!(input instanceof HTMLInputElement) || !input.matches('[data-change="Link"] [data-name="heading"]')) return;
  const form = input.closest(".record-form");
  const identifier = form?.querySelector('[data-change="Link"] [data-name="identifier"]');
  if (!identifier?.value) return;
  identifier.value = "";
  const note = form.querySelector(".authority-approved");
  if (note) note.hidden = true;
});

// Approving opens the family's form filled from the draft in place of this one; nothing
// is stored before "Create" (item 11). Anything typed in this form asks first.
function approveDraft(key, only = "") {
  openNew(`/equipe/acervo/nova?rascunho=${encodeURIComponent(key)}${only}`, (panel) => {
    const families = document.getElementById("families");
    if (families) families.before(panel);
    else document.querySelector(".catalog")?.append(panel);
  });
}

// A carried-over value is confirmed once the cataloguer reaches its field (item 18).
document.addEventListener("focusin", (event) => {
  const field = event.target instanceof Element ? event.target.closest(".form-field[data-inherited]") : null;
  if (!field) return;
  field.removeAttribute("data-inherited");
  field.querySelector(":scope > .inherited-mark")?.remove();
});

document.addEventListener("submit", (event) => {
  const form = event.target;
  if (!(form instanceof HTMLFormElement) || !form.classList.contains("record-form")) return;
  event.preventDefault();
  if (!form.querySelector(".photo-station:not([hidden])")) submitForm(form);
});

document.addEventListener("click", (event) => {
  const target = event.target;
  if (!(target instanceof Element)) return;
  const action = target.closest("[data-action]");
  const form = target.closest(".record-form");
  if (action && !form) {
    if (action.dataset.action === "edit-items" && action.dataset.pick === "focused") openItemGrid(itemsButton(action));
    else if (action.dataset.action === "edit-items" && action.dataset.from) openItemGrid(action);
    else if (action.dataset.action === "edit-block") editBlock(action.closest(".card[data-level]"));
    else if (action.dataset.action === "missing-field") fillMissing(action);
    else if (action.dataset.action === "collapse-family") collapseFamily(action);
    else if (action.dataset.action === "family-to-list") familyToList(action.dataset.head);
    if (action.dataset.action === "pile") return pile();
    if (action.dataset.action === "new-family") newFamily();
    else if (action.dataset.action === "new-instance" && action.dataset.from) newInstance(focusedInstance(action));
    else if (action.dataset.action === "new-work" && action.dataset.from) newWork(focusedInstance(action));
    else if (action.dataset.action === "link-authority") linkAuthority(action);
    else if (action.dataset.action === "copy-instance" && action.dataset.from) newInstance(action.dataset.from, true);
    else if (action.dataset.action === "new-instance-of-work" && action.dataset.work) newInstanceOfWork(action.dataset.work);
    else if (action.dataset.action === "new-part" && action.dataset.from) newPart(action.dataset.from);
    if (action.dataset.action.startsWith("new-") || action.dataset.action === "edit-items" || action.dataset.action === "copy-instance") return;
  }
  if (action && form) {
    const fieldset = action.closest("fieldset");
    switch (action.dataset.action) {
      case "add-row": {
        const template = fieldset?.querySelector(":scope > template");
        const rows = fieldset?.querySelector(":scope > .form-rows");
        if (template && rows) {
          rows.append(template.content.cloneNode(true));
          rows.lastElementChild?.querySelector("input, select")?.focus();
        }
        break;
      }
      case "remove-row":
        action.closest(".form-row")?.remove();
        break;
      // "Contained in" rows keep their order (parts-and-host.md, item 21).
      case "row-up": {
        const row = action.closest(".form-row");
        const before = row?.previousElementSibling;
        if (row && before) {
          before.before(row);
          action.focus();
        }
        break;
      }
      case "choose-host":
        hostRow = action.closest(".form-row");
        openMove(`${form.dataset.endpoint}/obra-principal`);
        break;
      case "unchoose-host":
        chooseHost(action.closest(".form-row"), null);
        break;
      case "add-piece":
        addPieces(action.closest(".cell-subdivisions"), [{ kind: "topic", text: "" }], false)?.querySelector(".piece-text")?.focus();
        break;
      case "remove-piece": {
        const cell = action.closest(".cell-subdivisions");
        action.closest(".piece")?.remove();
        cell?.querySelector(".piece-add")?.focus();
        break;
      }
      case "discard": {
        if (form.dataset.create) {
          leaveNew();
          break;
        }
        const card = form.closest(".card");
        if (card) reloadFields(card);
        break;
      }
      case "cancel-new":
        if (dirty(form)) askDiscard(form);
        else leaveNew();
        break;
      case "keep":
        form.querySelector(".form-discard").hidden = true;
        form.querySelector(".form-field :is(input, textarea, select)")?.focus();
        break;
      case "keep-defaults":
        keepDefaults(form, action);
        break;
      case "start-with":
        newFamily(null, action.dataset.content);
        break;
      case "photo-open":
      case "photo-read":
      case "photo-discard":
        photoAction(form, action.dataset.action);
        break;
      case "photo-back":
        closePhotos(form);
        break;
      case "draft-open":
        toggleStation(form, true);
        break;
      case "draft-back":
        toggleStation(form, false);
        break;
      case "draft-search":
        searchStation(form);
        break;
      case "draft-address":
        readAddress(form);
        break;
      case "draft-last":
        askLast(form);
        break;
      case "draft-stop":
        stopSearch(action.closest(".draft-station, .authority-station, .row-sources"));
        break;
      case "draft-choice-reset":
        changeChoice(action.closest(".draft-station, .authority-station"), {}, "summary");
        break;
      case "draft-more":
        nextPage(form, action);
        break;
      case "draft-again":
        askAgain(action);
        break;
      case "draft-instance":
      case "draft-expression":
        bringDraft(action);
        break;
      case "draft-compare":
        compareDraft(action);
        break;
      case "draft-mark-all":
        for (const box of action.closest(".draft-comparison-block").querySelectorAll('[name="part"]')) box.checked = true;
        break;
      case "draft-complete":
        completeBlock(action);
        break;
      case "draft-approve":
        if (action.dataset.draft) approveDraft(action.dataset.draft);
        break;
      case "draft-work":
        approveDraft(action.dataset.draft, "&so=obra");
        break;
      case "authority-search":
        searchAuthorities(form);
        break;
      case "authority-approve":
        if (action.closest(".row-sources")) approveInRow(action);
        else approveAuthority(form, action);
        break;
      case "row-sources-close":
        closeRowSources(action.closest(".form-row"), true);
        break;
      case "detail-add":
        addDetail(action);
        break;
      case "detail-remove":
        removeDetail(action);
        break;
      default:
        break;
    }
    return;
  }
  // A pending edit is never dropped in silence: closing or switching the family asks first.
  const summary = target.closest("summary.family-row");
  if (!summary) return;
  const pending = dirtyForm(document);
  // Going back to the family that has the edit loses nothing, so it just opens.
  const family = summary.closest(".family-focus");
  if (pending && (family.open || !family.contains(pending))) {
    event.preventDefault();
    askDiscard(pending);
  }
}, true);

document.addEventListener("keydown", (event) => {
  const form = event.target instanceof Element ? event.target.closest(".record-form") : null;
  if (!form) return;
  if (form.dataset.create === "batch") {
    // Its own script counts what would change (record-batches.md, item 29); nothing is saved here.
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      form.requestSubmit();
    }
    return;
  }
  if (form.querySelector(".photo-station:not([hidden])")) {
    if (event.key === "Escape") {
      event.preventDefault();
      closePhotos(form);
    }
    return;
  }
  const beside = event.target.closest(".draft-comparison");
  if (beside) {
    // Inside the comparison the keys are its own, and Esc goes back to its button.
    if (event.key === "Escape") {
      event.preventDefault();
      leaveComparison(beside);
    } else if (event.key === "Enter" && event.target.name === "part") event.preventDefault();
    return;
  }
  if (stationOpen(form) && (event.key === "Escape" || event.key === "Enter")) {
    // The station is passing: Esc goes back to the form, Enter searches (items 2 and 3).
    const pasted = event.target.closest(".draft-by-address input");
    if (event.key === "Enter" && !pasted && !event.target.closest(".draft-query input")) return;
    event.preventDefault();
    if (event.key === "Escape") toggleStation(form, false);
    else if (pasted) readAddress(form);
    else searchStation(form);
    return;
  }
  if (stationOpen(form) && bringByNumber(event)) return;
  if (stationOpen(form) && (event.key === "ArrowDown" || event.key === "ArrowUp")) return walkDrafts(form, event);
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    submitForm(form);
  } else if (event.key === "Escape") {
    // An open suggestion list closes first (handled below).
    if (event.target.closest(".form-row")?.querySelector(":scope > .suggestions")) return;
    event.preventDefault();
    if (dirty(form)) askDiscard(form);
    else if (form.dataset.create) leaveNew();
    else form.closest(".card")?.focus();
  }
}, true);

// Suggestions of existing agents and subjects (edicao.md, items 33 to 35).
const SUGGEST_URL = {
  Contributions: "/equipe/acervo/sugestoes/agentes",
  Subjects: "/equipe/acervo/sugestoes/assuntos",
};
let suggestTimer = 0;
let suggestRound = 0;

// The "+ Authority" form looks among agents for a contributor, among subjects otherwise.
function suggestUrl(input) {
  const field = input.closest(".form-field");
  const change = field?.dataset.change;
  if (change !== "Link") return SUGGEST_URL[change];
  const role = field.querySelector('[data-name="role"]')?.value;
  return role === "contribution" ? SUGGEST_URL.Contributions : SUGGEST_URL.Subjects;
}

function suggestInput(target) {
  if (!(target instanceof HTMLInputElement) || !target.matches('.cell[data-name="heading"]')) return null;
  return suggestUrl(target) ? target : null;
}

function closeSuggestions(row) {
  row?.querySelector(":scope > .suggestions")?.remove();
}

function markNew(input, isNew) {
  const row = input.closest(".form-row");
  let mark = row?.querySelector(":scope > .new-mark");
  if (!isNew) return mark?.remove();
  if (!mark && row) {
    mark = document.createElement("span");
    mark.className = "new-mark";
    mark.textContent = input.closest(".record-form")?.dataset.newEntity ?? "";
    input.after(mark);
  }
}

// New pieces of a subject's subdivisions, from its template; before the stored ones when
// `first`, else after them. Returns the last piece added.
function addPieces(cell, list, first) {
  const template = cell?.querySelector(":scope > template");
  if (!template) return null;
  const anchor = first ? cell.querySelector(":scope > .piece") ?? cell.querySelector(".piece-add") : cell.querySelector(".piece-add");
  let last = null;
  for (const { kind, text } of list) {
    const piece = template.content.firstElementChild.cloneNode(true);
    piece.querySelector(".piece-kind").value = kind;
    piece.querySelector(".piece-text").value = text;
    anchor.before(piece);
    last = piece;
  }
  return last;
}

// The heading's main term, and what follows " -- " as pieces: from a suggestion with
// the stored kinds of its last subdivisions (item 48), or typed, as topics (item 46).
function splitHeading(row, heading, kinds, replace) {
  const cell = row?.querySelector(".cell-subdivisions");
  const input = row?.querySelector('.cell[data-name="heading"]');
  if (!cell || !input) return false;
  const parts = heading.split(" -- ");
  if (parts.length < 2 && !replace) return false;
  const rest = parts.slice(1).map((text) => text.trim());
  const untyped = rest.length - kinds.length;
  input.value = parts[0];
  if (replace) for (const piece of cell.querySelectorAll(":scope > .piece")) piece.remove();
  addPieces(cell, rest.map((text, at) => ({ kind: at >= untyped ? kinds[at - untyped] : "topic", text })), true);
  return true;
}

// The authority sources searched from a form row (editing.md, items 51 to 54): one
// answer per source under the row; "Approve" fills the row and stores nothing.
function openRowSources(row, input) {
  const template = document.getElementById("row-sources");
  if (!row || !(template instanceof HTMLTemplateElement)) return;
  closeRowSources(row, false);
  const box = template.content.firstElementChild.cloneNode(true);
  row.append(box);
  const kind = row.querySelector('[data-name="kind"]');
  const params = new URLSearchParams();
  params.set("name", input.value.trim());
  params.set("class", kind?.value ?? "");
  askServers(box, params, (slot) => offerable(kind, slot));
}

// A record of a class the row cannot hold, such as a topic in a contribution, cannot be
// approved there (item 53).
function offerable(kind, slot) {
  if (!(kind instanceof HTMLSelectElement)) return;
  const classes = new Set([...kind.options].map((option) => option.value));
  for (const button of slot.querySelectorAll('[data-action="authority-approve"]')) {
    if (!classes.has(button.dataset.kind)) button.remove();
  }
}

function closeRowSources(row, refocus) {
  const box = row?.querySelector(":scope > .row-sources");
  if (!box) return false;
  stopSearch(box);
  box.remove();
  if (refocus) row.querySelector('.cell[data-name="heading"]')?.focus();
  return true;
}

function approveInRow(button) {
  const box = button.closest(".row-sources");
  const row = box?.closest(".form-row");
  const heading = row?.querySelector('.cell[data-name="heading"]');
  if (!row || !heading) return;
  const kind = row.querySelector('[data-name="kind"]');
  if (kind) kind.value = button.dataset.kind;
  heading.value = button.dataset.heading;
  // The record's subfields say the kind of each subdivision.
  const kinds = (button.dataset.subdivisions ?? "").split(" ").filter(Boolean);
  splitHeading(row, button.dataset.heading, kinds, true);
  setChosen(row, "");
  markNew(heading, false);
  setLink(row, button.dataset.identifier, `${box.dataset.from} ${button.dataset.source}`);
  box.remove();
  heading.focus();
}

// The control number the row sends, and the line that says where it came from.
function setLink(row, identifier, from) {
  const cell = row?.querySelector('[data-type="links"]');
  if (!cell) return;
  cell.value = identifier ?? "";
  let note = row.querySelector(":scope > .row-link-note");
  if (!cell.value) return note?.remove();
  if (!note) {
    note = document.createElement("span");
    note.className = "row-link-note";
    row.append(note);
  }
  note.textContent = `${from}: ${cell.value}`;
}

// The stored entity the row links, kept from the chosen suggestion (edicao.md, item 43).
function setChosen(row, id) {
  const chosen = row?.querySelector('[data-name="authority"]');
  if (chosen) chosen.value = id ?? "";
}

function pick(input, option) {
  const row = input.closest(".form-row");
  if (option.dataset.sources === "true") {
    closeSuggestions(row);
    const form = input.closest(".record-form");
    if (row?.closest('[data-change="Link"]')) {
      if (form) searchAuthorities(form);
    } else openRowSources(row, input);
    return;
  }
  input.value = option.dataset.heading;
  const kind = row?.querySelector('[data-name="kind"]');
  if (kind) kind.value = option.dataset.kind;
  const thesaurus = row?.querySelector('[data-name="thesaurus"]');
  if (thesaurus) thesaurus.value = option.dataset.thesaurus ?? "";
  // "Create … as …" keeps the typed name as a new heading (item 44).
  const creating = option.dataset.create === "true";
  if (!creating) splitHeading(row, option.dataset.heading, JSON.parse(option.dataset.subdivisions ?? "[]"), true);
  setChosen(row, creating ? "" : option.dataset.id);
  markNew(input, creating);
  closeSuggestions(row);
  input.focus();
}

function showSuggestions(input, found) {
  const row = input.closest(".form-row");
  closeSuggestions(row);
  const typed = input.value.trim();
  markNew(input, typed.length > 0 && !found.some((entry) => !entry.create && entry.heading === typed));
  // A record template may leave only some kinds of authority (record-templates.md, item 21).
  const kinds = [...(row?.querySelector('select[data-name="kind"]')?.options ?? [])].map((option) => option.value);
  found = found.filter((entry) => entry.sources || kinds.length === 0 || kinds.includes(entry.kind));
  if (!row || found.length === 0) return;
  const list = document.createElement("ul");
  list.className = "suggestions";
  list.setAttribute("role", "listbox");
  for (const entry of found) {
    const option = document.createElement("li");
    option.setAttribute("role", "option");
    option.dataset.heading = entry.heading;
    option.dataset.kind = entry.kind;
    option.dataset.create = String(Boolean(entry.create));
    if (entry.id) option.dataset.id = String(entry.id);
    if (entry.thesaurus) option.dataset.thesaurus = entry.thesaurus;
    if (entry.subdivisions) option.dataset.subdivisions = JSON.stringify(entry.subdivisions);
    if (entry.sources) {
      // Only where the page has the sources, or in the "+ Authority" panel (item 51).
      if (!document.getElementById("row-sources") && !row.closest('[data-change="Link"]')) continue;
      option.dataset.sources = "true";
      option.className = "suggestion-sources";
      option.textContent = entry.detail;
    } else if (entry.create) {
      // The server wrote the whole label, in the screen's language.
      option.className = "suggestion-create";
      option.textContent = entry.detail;
    } else {
      const heading = document.createElement("span");
      heading.className = "suggestion-heading";
      heading.textContent = entry.heading;
      const detail = document.createElement("span");
      detail.className = "suggestion-detail";
      detail.textContent = entry.detail;
      option.append(heading, detail);
      if (entry.id && worksLabel) option.append(worksButton(input, entry.id));
    }
    option.addEventListener("mousedown", (event) => {
      event.preventDefault(); // keep the focus in the input
      pick(input, option);
    });
    list.append(option);
  }
  row.append(list);
}

// "Works" on a suggestion shows the Works that name it without choosing it
// (authorities.md, item 31); the label comes with the page.
const worksLabel = document.querySelector(".catalog")?.dataset.worksLabel ?? "";

function worksButton(input, id) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "suggestion-works";
  button.dataset.action = "authority-works";
  const subject = (suggestUrl(input) ?? "").endsWith("/assuntos");
  button.dataset.works = `/equipe/acervo/${subject ? "assunto" : "autoridade"}/${id}/obras`;
  button.textContent = worksLabel;
  button.title = document.querySelector(".catalog")?.dataset.worksTitle ?? "";
  // Keep the focus in the field and the suggestion unchosen.
  button.addEventListener("mousedown", (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  return button;
}

async function lookup(input) {
  const round = ++suggestRound;
  const typed = input.value.trim();
  if (typed.length < 2) {
    closeSuggestions(input.closest(".form-row"));
    markNew(input, false);
    return;
  }
  try {
    const kind = input.closest(".form-row")?.querySelector('[data-name="kind"]')?.value ?? "";
    const response = await fetch(`${suggestUrl(input)}?q=${encodeURIComponent(typed)}&kind=${encodeURIComponent(kind)}`, { credentials: "same-origin" });
    if (!response.ok || round !== suggestRound) return;
    showSuggestions(input, await response.json());
  } catch {
    // No suggestions this time; typing still works and the next key tries again.
  }
}

document.addEventListener("input", (event) => {
  const input = suggestInput(event.target);
  if (!input) return;
  // A name typed over after the choice is a heading again (item 43), and no longer the
  // approved record's (item 53).
  setChosen(input.closest(".form-row"), "");
  setLink(input.closest(".form-row"), "", "");
  clearTimeout(suggestTimer);
  suggestTimer = setTimeout(() => lookup(input), 150);
});

// Another kind is another entity: the choice goes (item 43).
document.addEventListener("change", (event) => {
  const target = event.target;
  if (target instanceof HTMLSelectElement && target.matches('.cell[data-name="kind"]')) {
    setChosen(target.closest(".form-row"), "");
    setLink(target.closest(".form-row"), "", "");
  }
});

// The LC relators the relator cells offer, asked once per page (item 45).
let relatorsAsked = false;
document.addEventListener("focusin", async (event) => {
  const target = event.target;
  if (!(target instanceof HTMLInputElement)) return;
  const id = target.getAttribute("list");
  if (id !== "lc-relators" || document.getElementById(id) || relatorsAsked) return;
  relatorsAsked = true;
  try {
    const response = await fetch("/equipe/acervo/relatores", { credentials: "same-origin" });
    if (response.ok) document.body.insertAdjacentHTML("beforeend", await response.text());
    else relatorsAsked = false;
  } catch {
    // The cell is still free text; the next focus asks again.
    relatorsAsked = false;
  }
});

// " -- " typed in a subject's main term starts topic pieces when the field is left (item 46).
document.addEventListener("change", (event) => {
  const target = event.target;
  if (target instanceof HTMLInputElement && target.matches('.cell[data-name="heading"]') && target.value.includes(" -- ")) {
    splitHeading(target.closest(".form-row"), target.value, [], false);
  }
});

// A scheme chosen from the list is its code; "Other…" asks for the code (item 49).
document.addEventListener("change", (event) => {
  const select = event.target;
  if (!(select instanceof HTMLSelectElement) || !select.matches(".coded-choice")) return;
  const code = select.nextElementSibling;
  if (!(code instanceof HTMLInputElement)) return;
  const other = select.value === "*";
  code.hidden = !other;
  code.value = other ? "" : select.value;
  if (other) code.focus();
});

document.addEventListener("focusout", (event) => {
  const input = suggestInput(event.target);
  if (input) setTimeout(() => closeSuggestions(input.closest(".form-row")), 150);
});

document.addEventListener("keydown", (event) => {
  const target = event.target;
  if (!(target instanceof HTMLElement) || !target.closest(".record-form")) return;
  const row = target.closest(".form-row");
  // Alt+↑ and Alt+↓ move the row (item 36).
  if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown") && row?.parentElement?.classList.contains("form-rows")) {
    event.preventDefault();
    const other = event.key === "ArrowUp" ? row.previousElementSibling : row.nextElementSibling;
    if (other) {
      if (event.key === "ArrowUp") other.before(row);
      else other.after(row);
      target.focus();
    }
    return;
  }
  if (event.key === "Escape" && closeRowSources(target.closest(".row-sources")?.closest(".form-row") ?? (suggestInput(target) ? row : null), true)) {
    event.preventDefault();
    event.stopPropagation();
    return;
  }
  const list = row?.querySelector(":scope > .suggestions");
  if (list && suggestInput(target)) {
    const options = [...list.children];
    const at = options.findIndex((option) => option.classList.contains("active"));
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      options[at]?.classList.remove("active");
      const next = event.key === "ArrowDown" ? Math.min(at + 1, options.length - 1) : Math.max(at - 1, 0);
      options[next]?.classList.add("active");
      return;
    }
    if (event.key === "Enter" && !event.ctrlKey && !event.metaKey && at >= 0) {
      event.preventDefault();
      event.stopPropagation();
      pick(target, options[at]);
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeSuggestions(row);
      return;
    }
  }
  // A plain Enter in a one-line field does not send the form: Ctrl+Enter does (item 29). The
  // change of many records only counts what would change, so there Enter does it too.
  if (event.key === "Enter" && !event.ctrlKey && !event.metaKey && target instanceof HTMLInputElement && !target.closest(".record-batch-values")) {
    event.preventDefault();
  }
}, true);

// A moment in the viewer's own time, written as the library chose, or as the language does
// while it has not (docs/specs/opac/written-forms.md, item 4).
function writtenMoment(at) {
  const { dateForm, timeForm } = document.documentElement.dataset;
  const language = document.documentElement.lang || undefined;
  if (!dateForm && !timeForm) return at.toLocaleString(language, { dateStyle: "short", timeStyle: "short" });
  const two = (number) => String(number).padStart(2, "0");
  const [day, month, year] = [two(at.getDate()), two(at.getMonth() + 1), String(at.getFullYear())];
  const date = {
    dmy: `${day}/${month}/${year}`, dmy_dots: `${day}.${month}.${year}`,
    mdy: `${month}/${day}/${year}`, ymd: `${year}-${month}-${day}`,
  }[dateForm] ?? at.toLocaleDateString(language, { dateStyle: "short" });
  const hour = at.getHours();
  const time = timeForm === "12"
    ? `${two(hour % 12 || 12)}:${two(at.getMinutes())} ${hour < 12 ? "AM" : "PM"}`
    : `${two(hour)}:${two(at.getMinutes())}`;
  return `${date} ${time}`;
}

// The History of the focused block (historico.md): read from the server the first time
// it is shown; the times the server wrote in UTC are shown in the viewer's own time.
document.addEventListener("click", async (event) => {
  const toggle = event.target instanceof Element ? event.target.closest(".history-toggle") : null;
  const box = toggle?.closest(".history-box");
  const target = box?.querySelector(".history-body");
  if (!toggle || !box || !target) return;
  event.preventDefault();
  const open = toggle.getAttribute("aria-expanded") !== "true";
  toggle.setAttribute("aria-expanded", String(open));
  target.hidden = !open;
  if (!open || box.dataset.loaded) return;
  try {
    const response = await fetch(box.dataset.history, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (!response.ok) return;
    // Server-rendered by Askama, which escapes every value.
    target.innerHTML = await response.text();
    box.dataset.loaded = "1";
  } catch {
    return; // showing it again tries again
  }
  for (const time of target.querySelectorAll("time[datetime]")) {
    const at = new Date(time.getAttribute("datetime"));
    if (!Number.isNaN(at.getTime())) time.textContent = writtenMoment(at);
  }
});

// ISBN and ISSN checks share cancellation and alerts, with one request per row.
const identifierRequests = new WeakMap();

function identifierKind(target) {
  if (!(target instanceof HTMLInputElement) || !target.matches('.cell[data-name="value"]')) return null;
  if (target.closest(".form-field")?.dataset.change !== "Identifiers") return null;
  const kind = target.closest(".form-row")?.querySelector('[data-name="kind"]');
  return kind?.value === "isbn" || kind?.value === "issn" ? kind.value : null;
}

function showIdentifier(input, answer) {
  const row = input.closest(".form-row");
  row?.querySelector(":scope > .isbn-note")?.remove();
  input.classList.toggle("invalid", Boolean(answer.error));
  if (answer.error) input.setAttribute("aria-invalid", "true");
  else input.removeAttribute("aria-invalid");
  if (answer.value !== undefined && input.value !== answer.value) input.value = answer.value;
  const text = answer.error ?? answer.note;
  if (!row || (!text && !answer.existing)) return;
  const note = document.createElement("span");
  note.className = answer.error ? "isbn-note error" : "isbn-note";
  note.setAttribute("role", answer.error || answer.existing ? "alert" : "status");
  if (text) note.textContent = text;
  if (answer.existing && !answer.error) {
    const stored = document.createElement("span");
    stored.className = "isbn-existing";
    const link = document.createElement("a");
    link.href = answer.existing.page;
    link.target = "_blank";
    link.rel = "noopener";
    link.textContent = answer.existing.open;
    const title = document.createElement("strong");
    title.textContent = answer.existing.title;
    stored.append(`${answer.existing.label} `, title, " ", link);
    note.append(stored);
  }
  row.append(note);
}

function requestIdentifierCheck(input, kind, value, signal) {
  if (kind === "issn") {
    const token = input.closest(".catalog")?.dataset.csrf ?? "";
    return fetch("/equipe/acervo/issn", {
      method: "POST", credentials: "same-origin", referrerPolicy: "no-referrer",
      headers: { "x-elzevir-csrf": token }, body: value, signal,
    });
  }
  // Only a new Instance asks whether the catalog already has the ISBN.
  const fresh = input.closest("form")?.dataset.create ? "&nova=1" : "";
  return fetch(`/equipe/acervo/isbn?q=${encodeURIComponent(value)}${fresh}`, {
    credentials: "same-origin", signal,
  });
}

async function checkIdentifier(input, kind) {
  identifierRequests.get(input)?.abort();
  const request = new AbortController();
  identifierRequests.set(input, request);
  const value = input.value;
  try {
    const response = await requestIdentifierCheck(input, kind, value, request.signal);
    if (!response.ok) return;
    const answer = await response.json();
    if (request.signal.aborted || !input.isConnected || identifierKind(input) !== kind || input.value !== value) return;
    // Serial review can only annotate the field, even if the server adds new keys.
    showIdentifier(input, kind === "issn" ? { error: answer.error, note: answer.note } : answer);
  } catch {
    // No check this time; the edit command checks again when the form is sent.
  } finally {
    if (identifierRequests.get(input) === request) identifierRequests.delete(input);
  }
}

// Editing the value or selecting another identifier kind invalidates only this row.
document.addEventListener("input", ({ target }) => {
  if (!target.matches?.('[data-name="value"], [data-name="kind"]')) return;
  if (target.closest(".form-field")?.dataset.change !== "Identifiers") return;
  const input = target.closest(".form-row")?.querySelector('input[data-name="value"]');
  if (!input) return;
  identifierRequests.get(input)?.abort();
  showIdentifier(input, {});
});

document.addEventListener("focusout", (event) => {
  const kind = identifierKind(event.target);
  if (kind) checkIdentifier(event.target, kind);
});

// The grid of an Instance's Items (exemplares.md, items 17 to 28): a spreadsheet in the
// Items column, saved as one batch. The server writes the rows; this element edits them
// and sends the new and changed ones.
function nextInventory(start, step) {
  // The last number of the text grows, keeping its zeros: 2026/0009 + 1 = 2026/0010.
  const match = /(\d+)(?!.*\d)/.exec(start);
  if (!match) return start;
  const grown = String(Number(match[1]) + step).padStart(match[1].length, "0");
  return start.slice(0, match.index) + grown + start.slice(match.index + match[1].length);
}

// Most rows one batch carries, and most characters one cell takes (items.md, items 11 and 40).
const GRID_ROWS = 500;
const CELL_LENGTH = 256;

// The cells a spreadsheet puts on the clipboard: a tab between columns, a line break
// between lines, and quotes around a cell that has either inside.
function clipboardCells(text) {
  const source = text.replace(/\r\n?/g, "\n");
  const quoted = /"((?:[^"]|"")*)"(?=[\t\n]|$)/y;
  const plain = /[^\t\n]*/y;
  const lines = [[]];
  for (let at = 0; ; at += 1) {
    quoted.lastIndex = plain.lastIndex = at;
    const found = quoted.exec(source);
    const value = found ? found[1].replaceAll('""', '"') : plain.exec(source)[0];
    at = found ? quoted.lastIndex : plain.lastIndex;
    lines.at(-1).push(value.replace(/\s+/g, " ").trim());
    if (at >= source.length) break;
    if (source[at] === "\n") lines.push([]);
  }
  while (lines.length && lines.at(-1).every((value) => !value)) lines.pop();
  return lines;
}

class ItemGridElement extends HTMLElement {
  connectedCallback() {
    if (this.ready) return;
    this.ready = true;
    this.callTools = this.querySelector(".call-tools");
    this.callTools?.addEventListener("input", (event) => {
      // A choice among the suggestions belongs to the open preview.
      if (event.target.closest(".call-alternatives")) return;
      this.cancelNumbers();
      if (event.target.matches(".call-source")) {
        this.callTools.querySelector(".call-local").closest("label").hidden = event.target.value !== "local";
      }
      if (event.target.matches(".call-title")) {
        this.callTools.querySelector(".call-title-text").closest("label").hidden = event.target.value !== "typed";
      }
      if (event.target.matches(".call-language")) {
        this.callTools.querySelector(".call-language-text").closest("label").hidden = event.target.value !== "typed";
      }
      if (event.target.matches(".call-profile-name")) this.callTools.querySelector(".call-choice").hidden = true;
    });
    const template = this.querySelector("template.grid-columns");
    this.columns = [...(template?.content.children ?? [])].map((marker) => ({
      name: marker.dataset.col,
      list: marker.dataset.list,
      inherited: marker.hasAttribute("data-inherited") && !(this.callTools && marker.dataset.col === "call_number"),
      out: marker.hasAttribute("data-out"),
    }));
    this.body = this.querySelector("tbody");
    // Each list: code → name and name or code → code (item 29).
    this.lists = {};
    for (const datalist of this.querySelectorAll("datalist")) {
      const names = new Map();
      const codes = new Map();
      for (const option of datalist.options) {
        const code = option.dataset.code ?? option.value;
        names.set(code, option.value);
        codes.set(code.toLowerCase(), code);
        if (!codes.has(option.value.toLowerCase())) codes.set(option.value.toLowerCase(), code);
      }
      this.lists[datalist.id.replace(/^grid-list-/, "")] = { names, codes };
    }
    for (const cell of this.querySelectorAll("tbody td[role=gridcell]")) cell.dataset.orig = this.value(cell);
    this.tellOutside();
    this.startBatch();
    this.saved = false;
    this.addEventListener("keydown", (event) => this.key(event));
    this.addEventListener("click", (event) => this.click(event));
    this.addEventListener("paste", (event) => this.paste(event));
    this.addEventListener("dblclick", (event) => {
      const cell = event.target instanceof Element ? event.target.closest("td[role=gridcell]") : null;
      if (cell && !this.input) this.edit(cell);
    });
    const first = this.active;
    if (first) first.tabIndex = 0;
    else this.addRows(1);
  }

  // Whether a column is on the screen: the record template may leave it out, until every
  // column is asked for (record-templates.md, items 27 and 28).
  shows(column) {
    return !column?.out || this.classList.contains("shows-all");
  }

  // The places, in the row, of the columns on the screen.
  shown() {
    return this.columns.flatMap((column, index) => (this.shows(column) ? [index] : []));
  }

  showColumns(all) {
    this.classList.toggle("shows-all", all);
    this.querySelector("[data-grid=columns]")?.setAttribute("aria-pressed", String(all));
    this.tellOutside();
    // The cell that had the grid's place may have gone out of sight.
    const cell = this.active;
    if (cell) {
      for (const other of this.querySelectorAll("tbody td[tabindex='0']")) other.tabIndex = -1;
      cell.tabIndex = 0;
    }
  }

  // Names the columns out of sight that hold a value (record-templates.md, item 28).
  tellOutside() {
    const line = this.querySelector(".grid-outside");
    if (!line) return;
    const rows = [...this.body.rows].map((row) => this.cells(row));
    const held = this.columns.filter((column, index) => !this.shows(column) && rows.some((cells) => cells[index] && this.value(cells[index])));
    const names = held.map((column) => this.querySelector(`th[data-col="${column.name}"] .grid-column-name`)?.textContent ?? column.name);
    line.textContent = line.dataset.text.replace("{columns}", () => names.join(", "));
    line.hidden = names.length === 0;
  }

  cells(row) {
    return [...row.querySelectorAll("td[role=gridcell]")];
  }

  // Values for the whole batch (items.md, items 30 to 34): each list column chosen once
  // above the grid. A list with one name is chosen already, so a library with one branch
  // and one policy is never asked; otherwise this tab's last choice comes back.
  startBatch() {
    this.batch = [...this.querySelectorAll("select.grid-batch-value")];
    for (const select of this.batch) {
      this.fillBatch(select);
      select.addEventListener("change", () => this.changeBatch(select));
    }
  }

  // The options of a batch list: a shelving place or collection only of the batch's home
  // branch, when one is chosen.
  fillBatch(select) {
    const keep = select.value || recalled(`elzevir.grid.${select.dataset.col}`) || "";
    const branch = this.batchValue("home_branch");
    const perBranch = select.dataset.list === "locations" || select.dataset.list === "collections";
    const options = [...(this.querySelector(`#grid-list-${select.dataset.list}`)?.options ?? [])]
      .filter((option) => !perBranch || (branch && option.dataset.branch === branch));
    select.replaceChildren(select.options[0], ...options.map((option) => new Option(option.value, option.dataset.code ?? option.value)));
    const required = select.dataset.col === "home_branch" || select.dataset.col === "policy";
    if (required && options.length === 1) select.value = options[0].dataset.code ?? options[0].value;
    else if (options.some((option) => (option.dataset.code ?? option.value) === keep)) select.value = keep;
  }

  batchValue(name) {
    return this.batch?.find((select) => select.dataset.col === name)?.value ?? "";
  }

  // A batch value goes into the column of every row not yet saved, and is kept for the
  // tab's next grid; a new home branch offers its own places.
  changeBatch(select) {
    remember(`elzevir.grid.${select.dataset.col}`, select.value);
    if (select.dataset.col === "home_branch") {
      for (const other of this.batch) if (other.dataset.list === "locations" || other.dataset.list === "collections") this.fillBatch(other);
    }
    for (const each of this.batch) {
      const index = this.columns.findIndex((column) => column.name === each.dataset.col);
      if (index < 0 || !each.value || !this.shows(this.columns[index])) continue;
      for (const row of this.body.rows) {
        if (row.dataset.id) continue;
        this.setValue(this.cells(row)[index], each.value);
        this.mark(row);
      }
    }
  }

  // "Row 3, Home branch: This column cannot be empty." (items.md, item 35).
  reasonOf(cell) {
    if (!cell.classList.contains("invalid")) return "";
    const row = cell.parentElement;
    const index = this.cells(row).indexOf(cell);
    const heading = this.querySelector(`th[data-col="${this.columns[index]?.name}"]`)?.firstChild?.textContent?.trim() ?? "";
    return `${this.dataset.row} ${row.sectionRowIndex + 1}, ${heading}: ${cell.dataset.reason ?? ""}`;
  }

  // Marks a cell as refused, with its reason in text (items.md, item 33).
  refuse(cell, reason) {
    // What is refused is never out of sight.
    if (!this.shows(this.columns[this.at(cell).column])) this.showColumns(true);
    cell.classList.add("invalid");
    cell.title = reason;
    cell.dataset.reason = reason;
    cell.setAttribute("aria-invalid", "true");
    cell.setAttribute("aria-describedby", "grid-cell-reason");
  }

  // Another value, or another save, takes the refusal away (items.md, item 43).
  accept(cell) {
    if (!cell.classList.contains("invalid")) return;
    cell.classList.remove("invalid");
    cell.removeAttribute("title");
    cell.removeAttribute("aria-invalid");
    cell.removeAttribute("aria-describedby");
    delete cell.dataset.reason;
    delete cell.dataset.unusable;
    if (cell.tabIndex === 0) this.tellReason(cell);
  }

  // Every refused cell with its reason under one heading, and the focus on the first.
  showRefusals(heading) {
    const reasons = [...this.querySelectorAll("td.invalid")].map((cell) => this.reasonOf(cell));
    const rowReasons = [...this.querySelectorAll("tr.invalid")].map((row) => `${this.dataset.row} ${row.sectionRowIndex + 1}: ${row.title}`);
    this.alert([heading, ...rowReasons, ...reasons].join("\n"));
    const first = this.querySelector("td.invalid");
    if (first) this.place(first);
  }

  // What the batch carries: the code of a coded cell, which shows the name (item 29).
  value(cell) {
    return cell.dataset.value ?? cell.textContent;
  }

  setValue(cell, value) {
    cell.classList.remove("cell-suggested");
    this.accept(cell);
    const list = this.lists[this.columns[this.cells(cell.parentElement).indexOf(cell)]?.list ?? ""];
    if (list) {
      cell.dataset.value = value;
      cell.textContent = list.names.get(value) ?? value;
    } else {
      cell.textContent = value;
    }
    this.tellFirstPlace(cell.parentElement);
    this.tellNotLent();
  }

  // The rows not yet saved of a type Koha did not lend: here such an Item leaves on loan
  // until it has its own status (items.md, item 48). What was told stays after the save,
  // when the status is given.
  tellNotLent() {
    const line = this.querySelector(".grid-not-lent");
    if (!line) return;
    const rows = [...this.body.rows].filter((row) => !row.dataset.id);
    if (rows.length === 0) return;
    const index = this.columns.findIndex((column) => column.list === "policies");
    const chosen = new Set(rows.map((row) => this.cells(row)[index]).filter(Boolean).map((cell) => this.value(cell)));
    const types = [...this.querySelectorAll("#grid-list-policies [data-not-lent]")].filter((option) => chosen.has(option.dataset.code));
    line.textContent = line.dataset.text.replace("{types}", () => types.map((option) => option.value).join(", "));
    line.hidden = types.length === 0;
  }

  // A new row without a location says where the save puts it: the first location of its
  // home branch (items.md, item 45).
  tellFirstPlace(row) {
    if (row.dataset.id) return;
    const index = this.columns.findIndex((column) => column.list === "locations");
    const cell = this.cells(row)[index];
    if (!cell) return;
    const first = this.offered(cell, this.columns[index]).find((option) => "first" in option.dataset);
    if (first) cell.dataset.placeholder = first.value;
    else delete cell.dataset.placeholder;
  }

  // A typed name or code becomes the code; anything else stays as typed.
  resolve(cell, typed) {
    const list = this.lists[this.columns[this.cells(cell.parentElement).indexOf(cell)]?.list ?? ""];
    return list?.codes.get(typed.toLowerCase()) ?? typed;
  }

  get active() {
    const inSight = (cell) => this.shows(this.columns[this.at(cell).column]);
    const last = this.querySelector("tbody td[role=gridcell][tabindex='0']");
    if (last && inSight(last)) return last;
    return this.cells(last?.parentElement ?? this.body ?? this).find(inSight) ?? null;
  }

  get dirty() {
    return Boolean(this.querySelector("tr.row-new, tr.row-changed")) || (this.input !== undefined && this.input.value !== this.input.dataset.before);
  }

  place(cell) {
    for (const other of this.querySelectorAll("tbody td[tabindex='0']")) other.tabIndex = -1;
    cell.tabIndex = 0;
    cell.focus();
    this.tellReason(cell);
  }

  tellReason(cell) {
    const reason = this.querySelector(".grid-cell-reason");
    if (!reason) return;
    reason.textContent = this.reasonOf(cell);
    reason.hidden = !reason.textContent;
  }

  at(cell) {
    const row = cell.parentElement;
    return { row, rows: [...this.body.rows], column: this.cells(row).indexOf(cell) };
  }

  move(cell, down, right) {
    const { row, rows, column } = this.at(cell);
    const target = rows[Math.min(Math.max(rows.indexOf(row) + down, 0), rows.length - 1)];
    const shown = this.shown();
    this.place(this.cells(target)[shown[Math.min(Math.max(shown.indexOf(column) + right, 0), shown.length - 1)]]);
  }

  edit(cell, typed) {
    const column = this.columns[this.at(cell).column];
    if (column?.list) {
      this.choose(cell, column);
      return;
    }
    const input = document.createElement("input");
    input.type = "text";
    input.maxLength = 256;
    input.dataset.before = cell.textContent;
    input.value = typed ?? cell.textContent;
    input.setAttribute("aria-label", this.querySelector(`th[data-col="${column?.name}"]`)?.textContent ?? "");
    if (column?.list) input.setAttribute("list", `grid-list-${column.list}`);
    cell.textContent = "";
    cell.classList.add("editing");
    cell.append(input);
    this.input = input;
    input.focus();
    if (typed === undefined) input.select();
  }

  // A column that names a registry row is a select of its names (item 23d); shelving
  // places and collections offer only those of the row's home branch.
  choose(cell, column) {
    const select = document.createElement("select");
    select.dataset.before = cell.textContent;
    select.setAttribute("aria-label", this.querySelector(`th[data-col="${column.name}"]`)?.textContent ?? "");
    select.append(new Option("", ""));
    for (const option of this.offered(cell, column)) {
      select.append(new Option(option.value, option.dataset.code ?? option.value));
    }
    select.value = this.value(cell);
    cell.textContent = "";
    cell.classList.add("editing");
    cell.append(select);
    this.input = select;
    select.focus();
  }

  commit() {
    const input = this.input;
    if (!input) return null;
    const cell = input.parentElement;
    this.input = undefined;
    input.remove();
    cell.classList.remove("editing");
    this.setValue(cell, this.resolve(cell, input.value.trim()));
    if (cell.textContent) delete cell.parentElement.dataset.auto;
    this.mark(cell.parentElement);
    return cell;
  }

  cancel() {
    const input = this.input;
    if (!input) return null;
    const cell = input.parentElement;
    this.input = undefined;
    input.remove();
    cell.textContent = input.dataset.before ?? "";
    cell.classList.remove("editing");
    return cell;
  }

  mark(row) {
    if (!row.dataset.id) {
      row.classList.add("row-new");
      return;
    }
    row.classList.toggle("row-changed", this.cells(row).some((cell) => this.value(cell) !== cell.dataset.orig));
  }

  // What a cell not yet saved starts with: the batch value, the one it copies from the row
  // above, or, for a call number, the suggested one, marked until it is confirmed by
  // saving or typed over (call-number.md).
  start(cell, column, copied = "") {
    this.setValue(cell, this.batchValue(column.name) || copied);
    if (column.name !== "call_number" || this.value(cell) || !this.dataset.suggested) return;
    this.setValue(cell, this.dataset.suggested);
    cell.classList.add("cell-suggested");
  }

  // A new row copies the inherited columns of `from` (item 19), but not those a pasted
  // block `covers` (item 37).
  newRow(from, covers = () => false) {
    const row = document.createElement("tr");
    row.className = "row-new";
    const signal = document.createElement("td");
    signal.className = "grid-signal";
    row.append(signal);
    const above = from ? this.cells(from) : [];
    this.columns.forEach((column, index) => {
      const cell = document.createElement("td");
      cell.setAttribute("role", "gridcell");
      cell.tabIndex = -1;
      if (column.out) cell.dataset.out = "";
      row.append(cell);
      // Nothing is written where nobody sees it.
      if (!this.shows(column)) return;
      this.start(cell, column, column.inherited && above[index] && !covers(index) ? this.value(above[index]) : "");
      // The save gives an empty barcode the automatic one (automatic-barcodes.md, item 8).
      if (column.name === "barcode" && this.dataset.automatic) cell.dataset.placeholder = this.dataset.automatic;
    });
    this.body.append(row);
    return row;
  }

  addRows(count, start, step, barcodes = []) {
    let last = this.body.rows[this.body.rows.length - 1] ?? null;
    let first = null;
    const index = (name) => this.columns.findIndex((column) => column.name === name);
    const inventory = index("inventory_number");
    const barcode = index("barcode");
    const copy = index("copy_number");
    // A copy number made of digits counts on from the last row (item-batches.md, item 37).
    const lastCopy = last && copy >= 0 ? this.value(this.cells(last)[copy]).trim() : "";
    const countsCopies = /^\d+$/.test(lastCopy);
    for (let row = 0; row < count; row += 1) {
      last = this.newRow(last);
      const cells = this.cells(last);
      if (start && inventory >= 0) cells[inventory].textContent = nextInventory(start, row * step);
      if (barcodes[row] && barcode >= 0) cells[barcode].textContent = barcodes[row];
      if (countsCopies) cells[copy].textContent = nextInventory(lastCopy, row + 1);
      first ??= last;
    }
    if (first) this.place(this.cells(first)[this.shown()[0]]);
  }

  // A block copied from a spreadsheet fills the grid from the focused cell (items.md,
  // items 36 to 42).
  paste(event) {
    const cell = event.target instanceof Element ? event.target.closest("td[role=gridcell]") : null;
    if (!cell) return; // the tools above the grid are ordinary fields
    const lines = clipboardCells(event.clipboardData?.getData("text/plain") ?? "");
    const width = Math.max(0, ...lines.map((line) => line.findLastIndex((value) => value) + 1));
    // One value goes into the text being typed, as in any field.
    if (this.input && lines.length <= 1 && width <= 1) return;
    event.preventDefault();
    if (!width) return;
    this.cancel();
    const { row, rows, column } = this.at(cell);
    const refusal = this.tooMuch(lines, width, rows.slice(rows.indexOf(row)), column);
    if (refusal) {
      this.alert(refusal);
      this.place(cell);
      return;
    }
    const shown = this.shown();
    const block = shown.slice(shown.indexOf(column), shown.indexOf(column) + width);
    const covers = (index) => block.includes(index);
    const filled = [];
    let created = 0;
    lines.forEach((line, index) => {
      if (!line.some((value) => value)) return;
      let target = rows[rows.indexOf(row) + index];
      if (!target) {
        target = this.newRow(this.body.rows[this.body.rows.length - 1], covers);
        created += 1;
      }
      this.fill(target, block, line);
      filled.push(target);
    });
    if (filled.some((each) => each.querySelector("td[data-unusable]"))) return this.showRefusals(this.dataset.pastedRefused);
    this.alert(this.dataset.pasted.replace("{rows}", filled.length).replace("{added}", created));
    this.place(this.cells(filled[0])[column]);
  }

  // Why a block does not fit: too many columns, or too many rows left to save (item 41).
  tooMuch(lines, width, below, column) {
    const shown = this.shown();
    const room = shown.length - shown.indexOf(column);
    if (width > room) return this.dataset.pasteWide.replace("{columns}", width).replace("{room}", room);
    const waiting = new Set(this.body.querySelectorAll("tr.row-new, tr.row-changed"));
    let added = 0;
    lines.forEach((line, index) => {
      if (!line.some((value) => value)) return;
      if (below[index]) waiting.add(below[index]);
      else added += 1;
    });
    const total = waiting.size + added;
    return total > GRID_ROWS ? this.dataset.pasteLong.replace("{rows}", total).replace("{most}", GRID_ROWS) : "";
  }

  // One line of the block over one row, in the grid's order, so the home branch is known
  // before its places.
  fill(row, block, line) {
    const cells = this.cells(row);
    delete row.dataset.auto;
    block.forEach((index, at) => {
      const text = line[at] ?? "";
      if (text) this.pasteInto(cells[index], this.columns[index], text);
      else if (!row.dataset.id) this.start(cells[index], this.columns[index]);
    });
    this.mark(row);
  }

  // A pasted text a column cannot take stays in the cell, refused (item 40).
  pasteInto(cell, column, text) {
    let problem = text.length > CELL_LENGTH ? this.dataset.pasteText.replace("{most}", CELL_LENGTH) : "";
    let value = text;
    if (column.list && !problem) {
      const found = this.named(cell, column, text);
      if (found.length === 1) [value] = found;
      else problem = (found.length ? this.dataset.pasteTwice : this.dataset.pasteUnknown).replace("{name}", () => text);
    }
    this.setValue(cell, value);
    if (!problem) return;
    cell.textContent = text;
    this.refuse(cell, problem);
    cell.dataset.unusable = "";
  }

  // The options of a column with this name, for this row (item 39); the exact letter case
  // decides between two.
  named(cell, column, text) {
    const wanted = text.toLowerCase();
    const options = this.offered(cell, column).filter((option) => option.value.replace(/\s+/g, " ").trim().toLowerCase() === wanted);
    const exact = options.filter((option) => option.value === text);
    return (exact.length === 1 ? exact : options).map((option) => option.dataset.code ?? option.value);
  }

  // The options a list column has for a row: shelving places and collections are those of
  // its home branch.
  offered(cell, column) {
    const options = [...(this.querySelector(`#grid-list-${column.list}`)?.options ?? [])];
    if (column.list !== "locations" && column.list !== "collections") return options;
    const home = this.columns.findIndex((other) => other.name === "home_branch");
    const branch = home >= 0 ? this.value(this.cells(cell.parentElement)[home]) : "";
    return options.filter((option) => option.dataset.branch === branch);
  }

  // The free barcodes from the typed one on, from the server, so the grid never saves a
  // taken one (item-batches.md, items 35 and 36), counted by the library's format with the
  // new rows' home branch, which they copy from the last row (automatic-barcodes.md,
  // items 12 and 15); null after telling why there are none.
  async freeBarcodes(start, count) {
    const home = this.columns.findIndex((column) => column.name === "home_branch");
    const last = this.body.rows[this.body.rows.length - 1];
    const branch = home >= 0 && last ? this.value(this.cells(last)[home]) : "";
    let response;
    try {
      const query = new URLSearchParams({ de: start, quantos: String(count), biblioteca: branch });
      response = await fetch(`${this.dataset.barcodes}?${query}`, { credentials: "same-origin" });
    } catch {
      this.alert(this.dataset.failed);
      return null;
    }
    const answer = response.ok || response.status === 422 ? await response.json().catch(() => null) : null;
    if (!response.ok || !answer) {
      this.alert(answer?.message || this.dataset.failed);
      return null;
    }
    if (answer.message) this.alert(answer.message);
    return answer.barcodes;
  }

  // A row waiting for the first barcode of a book of the pile (pile-cataloging.md, item 5).
  // With automatic barcodes the row is an Item already, numbered by the save.
  awaitScan() {
    // A scan needs the barcode, also where the template leaves it out.
    if (!this.shows(this.columns.find((column) => column.name === "barcode"))) this.showColumns(true);
    let row = this.body.rows[this.body.rows.length - 1] ?? null;
    if (!row || row.dataset.id) {
      row = this.newRow(row);
      if (!this.dataset.automatic) row.dataset.auto = "";
    }
    const cell = this.cells(row)[this.columns.findIndex((column) => column.name === "barcode")];
    this.place(cell);
    this.edit(cell, "");
  }

  told(created) {
    this.dispatchEvent(new CustomEvent("grid-saved", { bubbles: true, detail: { created } }));
  }

  // "+N rows" with the tools' count, first inventory number and step, and first barcode.
  async add() {
    this.commit();
    const count = Math.min(Math.max(Number(this.querySelector(".grid-add-count")?.value) || 1, 1), GRID_ROWS);
    const start = this.querySelector(".grid-add-inventory")?.value.trim() ?? "";
    const step = Math.max(Number(this.querySelector(".grid-add-step")?.value) || 1, 1);
    const firstBarcode = this.querySelector(".grid-add-barcode")?.value.trim() ?? "";
    this.querySelector(".grid-alert").hidden = true;
    let barcodes = [];
    if (firstBarcode) {
      barcodes = await this.freeBarcodes(firstBarcode, count);
      if (!barcodes) return;
    }
    this.addRows(count, start, step, barcodes);
  }

  // A preview is attached to the original rows, even if focus moves while waiting.
  cancelNumbers() {
    this.numberPreview = null;
    this.callTools.querySelector(".call-result").hidden = true;
  }

  async generateNumbers(batch) {
    this.commit();
    this.cancelNumbers();
    const tools = this.callTools;
    const rows = batch ? [...this.body.rows] : [this.active?.parentElement];
    const index = (name) => this.columns.findIndex((column) => column.name === name);
    const call = index("call_number");
    const home = index("home_branch");
    const collection = index("collection");
    const inventory = index("inventory_number");
    const copy = index("copy_number");
    const targets = rows.filter((row) => row && !row.hasAttribute("data-auto") &&
      (!batch || !this.value(this.cells(row)[call]).trim()));
    if (!targets.length) return this.alert(tools.dataset.empty);
    const snapshot = () => targets.map((row) => {
      const cells = this.cells(row);
      return [this.value(cells[call]), this.value(cells[copy]), this.value(cells[inventory]),
        this.value(cells[home]), this.value(cells[collection])];
    });
    const before = snapshot();
    const current = () => !this.input && targets.every((row) => row.parentNode === this.body) &&
      JSON.stringify(before) === JSON.stringify(snapshot());
    const choices = tools.querySelector(".call-choice");
    const sourceChoice = tools.querySelector(".call-source").value;
    const titleChoice = tools.querySelector(".call-title").value;
    const languageChoice = {
      none: "left_out", typed: { typed: tools.querySelector(".call-language-text").value },
    }[tools.querySelector(".call-language").value] ?? null;
    const request = {
      name: tools.querySelector(".call-profile-name").value,
      adjustment: {
        source: sourceChoice,
        local: sourceChoice === "local" ? tools.querySelector(".call-local").value : "",
        mark: tools.querySelector(".call-mark").value || null,
        title: titleChoice === "typed" ? null : titleChoice || null,
        typed_title: titleChoice === "typed" ? tools.querySelector(".call-title-text").value : null,
        language: languageChoice,
      },
      volume: tools.querySelector(".call-volume").value,
      volume_each: tools.querySelector(".call-volume-each").checked,
      choice: choices.hidden ? "" : choices.querySelector("select").value,
      rows: before.map(([, copy, inventory, home, collection], i) => ({
        copy, inventory, home, collection, item: Number(targets[i].dataset.id) || null,
      })),
    };
    const pending = { targets, call, current };
    this.numberPreview = pending;
    this.querySelector(".grid-alert").hidden = true;
    let result;
    try {
      const token = this.closest(".catalog")?.dataset.csrf ?? "";
      const response = await fetch(this.dataset.endpoint + "/chamada", {
        method: "POST", credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
        body: JSON.stringify(request),
      });
      if (response.ok) result = await response.json();
    } catch {
      // The error below leaves every draft cell intact.
    }
    if (pending !== this.numberPreview) return;
    if (Number.isInteger(result?.unmatched)) {
      return this.alert("#" + (targets[result.unmatched].sectionRowIndex + 1) + " · " + tools.dataset.unmatched);
    }
    if (result?.chooseProfile) return this.alert(tools.dataset.manual + " " + result.chooseProfile);
    if (result?.choices) {
      const select = choices.querySelector("select");
      select.replaceChildren(...result.choices.map((value) => new Option(value, value)));
      choices.hidden = false;
      select.focus();
      return;
    }
    if (!result?.values || result.values.length !== targets.length) {
      this.alert(result?.message || this.dataset.failed);
      return;
    }
    if (!current()) return this.alert(tools.dataset.changed);
    pending.values = result.values;
    pending.pinned = { pin: result.pin ?? "", names: result.names ?? [] };
    // What the preview says about other books, compared again on apply (section 24).
    pending.compared = result.sources.map((source, i) => ({
      name: source.name, home: before[i][3], collection: before[i][4],
      seen: this.seenBooks(result, source),
    }));
    const panel = tools.querySelector(".call-result");
    const filingLabel = tools.querySelector(".call-adjust").dataset.filing;
    const lines = result.values.map((value, i) => {
      const source = result.sources[i];
      // Rows of one profile share their reasons; saying them once keeps a batch readable.
      const why = source.why && source.why !== result.sources[i - 1]?.why ? "\n↳ " + source.why : "";
      const filing = source.filing ? " · " + filingLabel + " " + source.filing : "";
      const entry = source.entry ? " · " + tools.dataset.entry + " " + source.entry : "";
      const shelf = panel.dataset;
      const hits = result.matches?.[source.check];
      const notice = source.skipped ? shelf[source.skipped] : !hits ? shelf.failed :
        hits.map((hit) => {
          const example = [hit.title, hit.edition].filter(Boolean).join(" · ");
          return shelf[source.shelf] + " · " + shelf[hit.kind] + " " + shelf.count + " " +
            hit.count + " · #" + hit.instance + " " + example;
        }).join("\n");
      return "#" + (targets[i].sectionRowIndex + 1) + " · " + source.name + filing + entry +
        " · " + (before[i][0] ? before[i][0] + " → " : "") + value + why + (notice ? "\n↳ " + notice : "") +
        (source.fit ? "\n↳ " + source.fit : "");
    });
    panel.querySelector("output").textContent = lines.join("\n");
    const place = panel.querySelector(".call-place");
    this.showPlace(place, result.sources[0]?.place);
    const drawing = panel.querySelector(".number-label");
    const showLabel = (detail) =>
      drawing.dispatchEvent(new CustomEvent("elz:number-label", { bubbles: true, detail }));
    showLabel(result.sources[0]?.label);
    this.showAlternatives(panel.querySelector(".call-alternatives"), result, (option) => {
      pending.values = [option.number];
      pending.compared[0].seen = option.seen;
      this.showPlace(place, option.place);
      showLabel(option.label);
    });
    panel.hidden = false;
    panel.querySelector("button").focus();
  }

  // How many other books the preview said have the number, or null when it did not compare.
  seenBooks(result, source) {
    return result.matches?.[source.check]?.reduce((sum, hit) => sum + hit.count, 0) ?? null;
  }

  // A shared number stays chosen until the person picks another (call-number.md, section 23).
  showAlternatives(box, result, choose) {
    const [source] = result.sources;
    const other = source?.alternatives;
    box.hidden = !other;
    if (!other) return;
    const legend = box.querySelector("legend");
    legend.textContent = other.heading;
    const seen = this.seenBooks(result, source);
    const shared = { number: result.values[0], why: other.keep, place: source.place, label: source.label, seen };
    // Each option was free when the server offered it.
    const free = other.options.map((option) => ({ ...option, seen: 0 }));
    const options = free.length ? [shared, ...free] : [];
    box.replaceChildren(legend, ...options.map((option, i) => {
      const label = document.createElement("label");
      const radio = document.createElement("input");
      radio.type = "radio";
      radio.name = "call-alternative";
      radio.checked = i === 0;
      radio.addEventListener("change", () => choose(option));
      const number = document.createElement("span");
      number.textContent = option.number;
      label.append(radio, " ", number, " · " + option.why);
      return label;
    }));
  }

  // The saved Items on each side of a single previewed number (call-number.md, section 22).
  showPlace(box, place) {
    box.hidden = !place;
    if (!place) return;
    const [heading, note] = box.querySelectorAll("p");
    heading.textContent = place.heading;
    box.querySelector("ol").replaceChildren(...place.lines.map((line) => {
      const item = document.createElement("li");
      if (line.here) item.setAttribute("aria-current", "true");
      const number = document.createElement("span");
      number.textContent = line.number;
      item.append(number, line.number ? " · " + line.text : line.text);
      return item;
    }));
    note.textContent = place.note ?? "";
  }

  // The server confirms that the profiles and author table sections are still those
  // of the preview; a switch since then applies nothing (call-number.md, section 17).
  async applyNumbers() {
    const preview = this.numberPreview;
    this.cancelNumbers();
    if (!preview?.values || !preview.current()) return this.alert(this.callTools.dataset.changed);
    let answer;
    try {
      const token = this.closest(".catalog")?.dataset.csrf ?? "";
      const response = await fetch(this.dataset.endpoint + "/chamada/vigente", {
        method: "POST", credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
        body: JSON.stringify({
          ...preview.pinned,
          numbers: preview.values.map((number, i) => ({ number, ...preview.compared[i] })),
        }),
      });
      if (response.ok) answer = await response.json();
    } catch {
      // The error below leaves every draft cell intact.
    }
    if (answer?.current !== true) return this.alert(answer?.message || this.dataset.failed);
    if (!preview.current()) return this.alert(this.callTools.dataset.changed);
    preview.targets.forEach((row, i) => {
      this.setValue(this.cells(row)[preview.call], preview.values[i]);
      this.mark(row);
    });
    this.place(this.cells(preview.targets[0])[preview.call]);
  }

  key(event) {
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (event.altKey && event.code === "KeyI") return; // the help of the header
    if (this.callTools && event.key === "Escape" && this.numberPreview) {
      event.preventDefault();
      event.stopPropagation();
      this.cancelNumbers();
      this.active?.focus();
      return;
    }
    if (this.callTools && event.altKey && event.key.toLowerCase() === "g" && this.shows(this.columns.find((column) => column.name === "call_number"))) {
      event.preventDefault();
      event.stopPropagation();
      this.generateNumbers(false);
      return;
    }
    // The question before deleting an Item has ordinary buttons; Esc takes it back.
    if (target.closest(".grid-delete")) {
      if (event.key === "Escape") {
        event.preventDefault();
        this.cancelDelete();
        this.active?.focus();
      }
      event.stopPropagation();
      return;
    }
    // The tools (rows to add, first inventory number) are ordinary fields.
    if (target.closest("th button")) { event.stopPropagation(); return; }
    if (target.closest(".grid-tools") && !(event.key === "Enter" && (event.ctrlKey || event.metaKey))) {
      if (event.key === "Escape") this.close();
      event.stopPropagation();
      return;
    }
    const cell = target.closest("td[role=gridcell]") ?? this.active;
    if (!cell) return;
    event.stopPropagation(); // the listing's own keys stay out of the grid
    const ctrl = event.ctrlKey || event.metaKey;
    if (ctrl && event.key === "Enter") {
      event.preventDefault();
      this.commit();
      this.save();
      return;
    }
    if (ctrl && event.key.toLowerCase() === "d") {
      // Copy the cell above (item 21).
      event.preventDefault();
      const { row, rows, column } = this.at(this.input?.parentElement ?? cell);
      const above = rows[rows.indexOf(row) - 1];
      const source = above ? this.cells(above)[column] : null;
      if (this.input) this.input.value = (this.input instanceof HTMLSelectElement && source ? this.value(source) : source?.textContent) ?? "";
      else {
        this.setValue(cell, source ? this.value(source) : "");
        this.mark(row);
      }
      return;
    }
    if (this.input) {
      this.editing(event);
      return;
    }
    switch (event.key) {
      case "ArrowUp":
      case "ArrowDown":
      case "ArrowLeft":
      case "ArrowRight": {
        event.preventDefault();
        const [down, right] = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[event.key];
        this.move(cell, down, right);
        return;
      }
      case "Tab":
        event.preventDefault();
        this.move(cell, 0, event.shiftKey ? -1 : 1);
        return;
      case "Enter":
      case "F2":
        event.preventDefault();
        this.edit(cell);
        return;
      case "Escape":
        event.preventDefault();
        this.close();
        return;
      case "Delete":
      case "Backspace":
        event.preventDefault();
        this.setValue(cell, "");
        this.mark(cell.parentElement);
        return;
      default:
        if (event.key.length === 1 && !ctrl && !event.altKey) {
          // Typing (or a scanner) starts editing with that character.
          event.preventDefault();
          this.edit(cell, event.key);
        }
    }
  }

  editing(event) {
    switch (event.key) {
      case "Enter": {
        // Enter confirms and goes down; a barcode on the last row adds a row (item 19).
        event.preventDefault();
        const cell = this.commit();
        const { row, rows, column } = this.at(cell);
        const last = rows.indexOf(row) === rows.length - 1;
        if (last && this.columns[column]?.name === "barcode" && cell.textContent) {
          const next = this.newRow(row);
          // Waiting for the next scan: left untouched, it is not an Item.
          next.dataset.auto = "";
          const target = this.cells(next)[column];
          this.place(target);
          this.edit(target, "");
        } else {
          this.move(cell, 1, 0);
        }
        return;
      }
      case "Escape": {
        event.preventDefault();
        const cell = this.cancel();
        const row = cell.parentElement;
        // Esc after the last scan drops the row that waited for another one.
        if (row.hasAttribute("data-auto") && row.previousElementSibling) {
          const { column } = this.at(cell);
          const previous = row.previousElementSibling;
          row.remove();
          this.place(this.cells(previous)[column]);
          return;
        }
        this.place(cell);
        return;
      }
      case "Tab": {
        event.preventDefault();
        this.move(this.commit(), 0, event.shiftKey ? -1 : 1);
        return;
      }
      case "ArrowUp":
      case "ArrowDown": {
        // In a select the arrows choose the option.
        if (this.input instanceof HTMLSelectElement) return;
        event.preventDefault();
        this.move(this.commit(), event.key === "ArrowUp" ? -1 : 1, 0);
        return;
      }
      default:
    }
  }

  click(event) {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const action = target.closest("[data-grid]")?.dataset.grid;
    if (action === "generate" || action === "generate-empty") {
      this.generateNumbers(action === "generate-empty");
    } else if (action === "apply-number") {
      this.applyNumbers();
    } else if (action === "cancel-number") {
      this.cancelNumbers();
      this.active?.focus();
    } else if (action === "save") {
      this.commit();
      this.save();
    } else if (action === "add") {
      this.add();
    } else if (action === "columns") {
      this.commit();
      this.showColumns(!this.classList.contains("shows-all"));
    } else if (action === "describe") {
      this.describe();
    } else if (action === "delete") {
      this.askDelete();
    } else if (action === "delete-confirm") {
      this.confirmDelete();
    } else if (action === "delete-cancel") {
      this.cancelDelete();
      this.active?.focus();
    } else if (action === "close") {
      this.close();
    } else if (action === "discard") {
      this.finish();
    } else if (action === "keep") {
      this.querySelector(".form-discard").hidden = true;
      this.active?.focus();
    } else {
      const cell = target.closest("td[role=gridcell]");
      if (cell && cell !== this.input?.parentElement) {
        this.commit();
        this.place(cell);
      }
    }
  }

  close() {
    this.commit();
    if (this.dirty) {
      askDiscard(this);
      return;
    }
    this.finish();
  }

  finish() {
    this.dispatchEvent(new CustomEvent("grid-close", { bubbles: true }));
  }

  // The other properties of the current row's Item, as a form under the grid, outside it so
  // the grid's keys do not reach its fields (bibframe-completo.md, step 6c).
  describe() {
    const id = this.active?.parentElement?.dataset.id;
    if (!id) return;
    this.parentElement?.querySelector(".item-describe")?.remove();
    const box = document.createElement("div");
    box.className = "card item-describe";
    box.dataset.fields = `/equipe/acervo/exemplar/${id}/campos`;
    this.after(box);
    loadFields(box).then(() => box.querySelector(".form-field :is(input, select, textarea)")?.focus());
  }

  // "Delete Item" for the current row asks first, naming its barcode; the second click
  // sends the batch's deletion for that Item alone (item-batches.md, item 30). A row not
  // saved yet is no Item, and other pending changes are saved or discarded first.
  askDelete() {
    const prompt = this.querySelector(".grid-delete");
    this.commit();
    const row = this.active?.parentElement;
    if (!prompt || !row) return;
    if (!row.dataset.id) {
      this.alert(prompt.dataset.notSaved);
      return;
    }
    if (this.dirty) {
      this.alert(prompt.dataset.pending);
      return;
    }
    this.cancelDelete();
    this.querySelector(".grid-alert").hidden = true;
    row.classList.add("row-deleting");
    const barcode = this.cells(row)[this.columns.findIndex((column) => column.name === "barcode")];
    prompt.querySelector(".grid-delete-label").textContent = barcode?.textContent || `#${row.dataset.id}`;
    prompt.dataset.item = row.dataset.id;
    prompt.hidden = false;
    prompt.querySelector('[data-grid="delete-confirm"]')?.focus();
  }

  cancelDelete() {
    const prompt = this.querySelector(".grid-delete");
    if (prompt) {
      prompt.hidden = true;
      delete prompt.dataset.item;
    }
    for (const row of this.querySelectorAll("tr.row-deleting")) row.classList.remove("row-deleting");
  }

  async confirmDelete() {
    const id = this.querySelector(".grid-delete")?.dataset.item;
    if (!id) return;
    const row = this.body.querySelector(`tr[data-id="${CSS.escape(id)}"]`);
    this.cancelDelete();
    const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
    let response;
    try {
      response = await fetch(`${this.dataset.endpoint}/${encodeURIComponent(id)}/exclusao`, {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
        body: JSON.stringify({ version: Number(this.dataset.version) }),
      });
    } catch {
      this.alert(this.dataset.failed);
      return;
    }
    if (response.status === 409) {
      this.alert(this.dataset.stale);
      return;
    }
    const answer = await response.json().catch(() => null);
    if (!answer?.result) {
      this.alert(this.dataset.failed);
      return;
    }
    if (answer.result === "refused") {
      this.alert(answer.message);
      if (row) this.place(this.cells(row)[0]);
      return;
    }
    // Deleted, or already gone: the row goes, and closing the grid reads the family again.
    if (answer.version !== undefined) this.dataset.version = String(answer.version);
    const next = row?.nextElementSibling ?? row?.previousElementSibling;
    row?.remove();
    this.saved = true;
    this.alert(answer.message);
    if (next) this.place(this.cells(next)[0]);
    else this.querySelector('[data-grid="add"]')?.focus();
  }

  alert(text) {
    const alert = this.querySelector(".grid-alert");
    if (!alert) return;
    alert.textContent = text;
    alert.hidden = false;
  }

  // The labels of the Items a save created: printed at once or kept in a label batch
  // (labels.md, item 56).
  offerLabels(created) {
    const offer = this.querySelector(".grid-label-batch");
    if (offer) labelLinks(offer, created);
  }

  async save() {
    if (this.callTools) this.cancelNumbers();
    // A row still waiting for a scan is not sent.
    for (const row of this.body.querySelectorAll("tr[data-auto]")) {
      if (row.previousElementSibling) row.remove();
    }
    const sent = [...this.body.rows].filter((row) => row.classList.contains("row-new") || row.classList.contains("row-changed"));
    for (const cell of this.querySelectorAll("td.invalid:not([data-unusable])")) this.accept(cell);
    for (const row of this.querySelectorAll("tr.invalid")) row.classList.remove("invalid");
    this.querySelector(".grid-alert").hidden = true;
    const reason = this.querySelector(".grid-cell-reason");
    if (reason) reason.hidden = true;
    this.offerLabels([]);
    if (sent.length === 0) return this.told([]);
    // A pasted text no column accepts stays here until it is put right (item 40).
    if (this.querySelector("td[data-unusable]")) return this.showRefusals(this.dataset.refused);
    const rows = sent.map((row) => {
      const object = { id: row.dataset.id ? Number(row.dataset.id) : null };
      this.cells(row).forEach((cell, index) => {
        object[this.columns[index].name] = this.value(cell);
      });
      return object;
    });
    const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
    let response;
    try {
      response = await fetch(this.dataset.endpoint, {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
        body: JSON.stringify({ version: Number(this.dataset.version), rows }),
      });
    } catch {
      this.alert(this.dataset.failed);
      return;
    }
    if (response.ok) {
      offerUndo(response);
      const answer = await response.json();
      this.dataset.version = String(answer.version);
      const created = [];
      const barcode = this.columns.findIndex((column) => column.name === "barcode");
      sent.forEach((row, index) => {
        row.dataset.id = String(answer.ids[index]);
        const given = answer.barcodes?.[index];
        if (given && barcode >= 0) this.setValue(this.cells(row)[barcode], given);
        if (row.classList.contains("row-new")) created.push(row.dataset.id);
        row.classList.remove("row-new", "row-changed");
        for (const cell of this.cells(row)) cell.dataset.orig = this.value(cell);
      });
      this.saved = true;
      this.alert(this.dataset.saved);
      this.offerLabels(created);
      this.told(created);
      return;
    }
    if (response.status === 409) {
      this.alert(this.dataset.stale);
      return;
    }
    const answer = response.status === 422 ? await response.json().catch(() => null) : null;
    if (!answer?.errors) {
      this.alert(this.dataset.failed);
      return;
    }
    // Each refusal names its row in the batch and its column (item 23).
    for (const error of answer.errors) {
      const row = sent[error.row];
      if (!row) continue;
      const index = this.columns.findIndex((column) => column.name === error.field);
      const cell = index >= 0 ? this.cells(row)[index] : null;
      if (!cell) {
        row.classList.add("invalid");
        row.title = error.message;
        continue;
      }
      this.refuse(cell, error.message);
    }
    this.showRefusals(this.dataset.refused);
  }
}

customElements.define("elz-item-grid", ItemGridElement);

function closeItemGrids(scope) {
  for (const slot of scope.querySelectorAll(".grid-slot")) {
    slot.closest(".items-stack")?.classList.remove("editing");
    slot.remove();
  }
}

// "Edit items" on a focused Instance opens its grid in the Items column, which takes the
// width while the Instance stays a glance at its left (item 17).
async function openItemGrid(button) {
  const instance = button.closest(".card-instance");
  const grid = button.closest(".family-grid");
  const stack = instance?.nextElementSibling;
  if (!instance || !grid || !stack?.classList.contains("items-stack")) return;
  const pending = dirtyForm(grid);
  if (pending) return askDiscard(pending);
  let html;
  try {
    const response = await fetch(`/equipe/acervo/instancia/${encodeURIComponent(button.dataset.from)}/exemplares`, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (!response.ok) return;
    html = await response.text();
  } catch {
    return; // nothing opened; the button tries again
  }
  closeItemGrids(grid);
  clearLevel(grid);
  grid.dataset.focus = "items";
  for (const other of grid.querySelectorAll('.card[data-level="instance"]')) {
    if (other === instance) continue;
    other.classList.add("dimmed");
    other.inert = true;
  }
  for (const other of grid.querySelectorAll(".items-stack")) {
    if (other === stack) continue;
    other.classList.add("dimmed");
    other.inert = true;
  }
  const slot = document.createElement("li");
  slot.className = "grid-slot";
  slot.dataset.parent = instance.dataset.node;
  // Server-rendered by Askama, which escapes every value.
  slot.innerHTML = html;
  stack.classList.add("editing");
  stack.append(slot);
  layout(grid);
  follow(grid);
  trail(grid.closest(".family-focus"));
  slot.querySelector("elz-item-grid")?.active?.focus();
}

// One field for everything (bipe.md, items 7 and 8): the server says what a scanned code
// was; the page opens the grid of its Instance, or a new family with the ISBN.
async function openScanned() {
  const families = document.getElementById("families");
  const kind = families?.dataset.scan;
  if (!kind) return;
  // Once per answer: the attributes stay in the page while it is edited.
  delete families.dataset.scan;
  if (kind === "new-isbn") {
    if (document.querySelector('[data-action="new-family"]')) await newFamily(families.dataset.scanIsbn);
    return;
  }
  // The header of the Items column has a button of the same name for the first Instance.
  const button = families.querySelector(`.card-instance [data-action="edit-items"][data-from="${CSS.escape(families.dataset.scanInstance ?? "")}"]`);
  if (!button) return;
  await openItemGrid(button);
  const grid = families.querySelector("elz-item-grid");
  if (!grid) return nextBook();
  const item = families.dataset.scanItem;
  const row = item ? grid.querySelector(`tbody tr[data-id="${CSS.escape(item)}"]`) : null;
  const cell = row?.querySelector("td[role=gridcell]");
  if (cell) grid.place(cell);
  else if (inPile()) grid.awaitScan();
  pileStep("items");
}

// What a page of the catalog opens by itself: the grid of the Instance just created in a
// pile (pile-cataloging.md, item 9) or brought with its Items (copy-cataloging.md, item
// 27d), or what was scanned.
async function openWaiting() {
  drawPile();
  const asked = recalled(ITEMS_OF);
  if (asked) remember(ITEMS_OF, "");
  const created = expected() ?? asked;
  const button = created ? document.querySelector(`.card-instance [data-action="edit-items"][data-from="${CSS.escape(created)}"]`) : null;
  if (button) {
    const details = button.closest(".family-focus");
    if (details) details.open = true;
    await openItemGrid(button);
    button.closest(".family-grid")?.querySelector("elz-item-grid")?.awaitScan();
    pileStep("items");
    return;
  }
  if (document.getElementById("families")?.dataset.scan) return openScanned();
  // "New → New record", from any screen (record-creation.md, item 21a).
  const address = new URL(location.href);
  if (address.searchParams.get("novo") === "registro") {
    address.searchParams.delete("novo");
    history.replaceState(history.state, "", address);
    if (document.querySelector('[data-action="new-family"]')) return newFamily();
  }
  resumePile();
}
openWaiting();
document.addEventListener("htmx:afterSettle", openScanned);
document.addEventListener("grid-saved", (event) => {
  const family = event.target.closest?.(".family-focus");
  const instance = event.target.closest?.(".grid-slot")?.dataset.parent ?? "";
  bookSaved(instance, family?.querySelector(".row-title")?.textContent.trim() ?? "", event.detail.created);
});

document.addEventListener("grid-close", (event) => {
  const element = event.target;
  if (!(element instanceof HTMLElement)) return;
  const grid = element.closest(".family-grid");
  const instance = grid?.querySelector(`[data-node="${element.closest(".grid-slot")?.dataset.parent}"]`);
  if (grid && inPile()) {
    // The next book's page reads the list again.
    closeItemGrids(grid);
    clearLevel(grid);
    follow(grid);
    nextBook();
    return;
  }
  if (element.saved) {
    // The pills show the saved Items after the family is read again (item 24).
    location.reload();
    return;
  }
  if (!grid) return;
  closeItemGrids(grid);
  clearLevel(grid);
  follow(grid);
  if (instance instanceof HTMLElement) instance.focus();
});

// A select whose options have icons shows the chosen one's icon beside it
// (bibframe-completo.md, item 14).
document.addEventListener("change", (event) => {
  const select = event.target instanceof HTMLSelectElement ? event.target : null;
  const icon = select?.previousElementSibling;
  if (!icon?.classList.contains("select-icon")) return;
  const symbol = select.selectedOptions[0]?.dataset.icon ?? "";
  icon.hidden = !symbol;
  icon.querySelector("use")?.setAttribute("href", `/static/elzevir-icons.svg#${symbol}`);
});

// Families selected for a batch action (lote.md, items 1 to 8): kept in the tab, across
// pages, searches and lists.
const SELECTION_KEY = "elzevir-selection";
const MAX_SELECTION = 500;

function storedSelection() {
  try {
    const stored = JSON.parse(sessionStorage.getItem(SELECTION_KEY) ?? "[]");
    return Array.isArray(stored) ? stored.filter((head) => typeof head === "string") : [];
  } catch {
    return [];
  }
}

const selected = new Set(storedSelection().slice(0, MAX_SELECTION));

// The selected families' heads, in the order they were picked, for the other modules of
// the page.
export function selectedHeads() {
  return [...selected];
}

function saveSelection() {
  try {
    sessionStorage.setItem(SELECTION_KEY, JSON.stringify([...selected]));
  } catch {
    // Without storage the selection lasts until the page changes.
  }
}

function showSelection() {
  for (const box of document.querySelectorAll("input.family-select")) {
    box.checked = selected.has(box.value);
  }
  const bar = document.querySelector(".selection-bar");
  if (!bar) return;
  bar.hidden = selected.size === 0;
  bar.querySelector(".selection-count").textContent = String(selected.size);
  bar.querySelector(".selection-full").hidden = selected.size < MAX_SELECTION;
  const heads = [...selected].map((head) => `head=${encodeURIComponent(head)}`).join("&");
  for (const link of bar.querySelectorAll("a.selection-export")) {
    link.href = `/equipe/acervo/lote/marc?format=${link.dataset.format}&${heads}`;
  }
  const leftOut = bar.querySelector("a.selection-left-out");
  if (leftOut) leftOut.href = `/equipe/acervo/fora-do-marc?${heads}`;
  const labels = bar.querySelector("a.selection-labels");
  if (labels) labels.href = `/equipe/acervo/lote/etiquetas?${heads}`;
  const itemBatch = bar.querySelector("a.selection-item-batch");
  if (itemBatch) itemBatch.href = `/equipe/acervo/exemplares/lote?${heads}`;
  const recordBatch = bar.querySelector("a.selection-record-batch");
  if (recordBatch) recordBatch.href = `/equipe/acervo/registros/lote?${heads}`;
  const labelBatch = bar.querySelector("a.selection-label-batch");
  if (labelBatch) labelBatch.href = `/equipe/etiquetas/lotes/adicionar?${heads}`;
  const labelPrint = bar.querySelector("a.selection-label-print");
  if (labelPrint) labelPrint.href = `/equipe/etiquetas/impressao?${heads}`;
  const holds = bar.querySelector("a.selection-title-holds");
  if (holds) holds.href = `/equipe/circulacao/reservar?${heads}`;
}

document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  // The box sits in the row's summary: ticking it must not open the family.
  const box = target?.closest("input.family-select");
  if (box) {
    event.stopPropagation();
    return;
  }
  if (target?.closest(".selection-clear")) {
    selected.clear();
    saveSelection();
    showSelection();
  }
}, true);

document.addEventListener("change", (event) => {
  const box = event.target;
  if (!(box instanceof HTMLInputElement) || !box.classList.contains("family-select")) return;
  if (box.checked && selected.size >= MAX_SELECTION) {
    box.checked = false;
  } else if (box.checked) {
    selected.add(box.value);
  } else {
    selected.delete(box.value);
  }
  saveSelection();
  showSelection();
});

showSelection();
document.addEventListener("htmx:afterSettle", showSelection);

// Every review reads the current selection again. Discard late answers on close.
document.addEventListener("click", async (event) => {
  if (!event.target.closest(".selection-identifiers")) return;
  const dialog = document.querySelector("dialog.identifier-review");
  if (!dialog || dialog.open) return;
  const status = dialog.querySelector('[role="status"]');
  const form = dialog.querySelector("template").content.querySelector("form").cloneNode(true);
  const list = form.querySelector("ol");
  const controller = new AbortController();
  dialog.addEventListener("close", () => {
    controller.abort();
    status.textContent = "";
    form.remove();
  }, { once: true });
  dialog.showModal();
  dialog.scrollTop = 0;
  status.textContent = dialog.dataset.loading;
  const active = () => dialog.open && dialog.isConnected && !controller.signal.aborted;
  try {
    const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
    const response = await fetch("/equipe/acervo/lote/identificadores", {
      method: "POST", referrerPolicy: "no-referrer", signal: controller.signal,
      headers: { "content-type": "application/json", "x-elzevir-csrf": token },
      body: JSON.stringify(selectedHeads()),
    });
    if (!active()) return;
    if (!response.ok) {
      status.textContent = response.status === 409 ? dialog.dataset.stale
        : response.status === 413 ? dialog.dataset.limit : dialog.dataset.failed;
      return;
    }
    const { summary, findings } = await response.json();
    if (!active()) return;
    const offer = offerCorrections(dialog, form, token, active);
    list.replaceChildren(...findings.map(({ href, title, label, message, correctable, instance, version, position }) => {
      const item = document.createElement("li");
      const link = document.createElement("a");
      link.href = href;
      link.target = "_blank";
      link.rel = "noopener";
      link.textContent = [title, label, dialog.dataset.link].filter(Boolean).join(" · ");
      const note = document.createElement("p");
      note.textContent = message;
      item.append(link, note);
      if (correctable) offer(item, { instance, version, position });
      return item;
    }));
    dialog.append(form);
    status.textContent = summary;
  } catch {
    if (active()) status.textContent = dialog.dataset.failed;
  }
});

// One pending decision per session. Only the server's token returns at approval.
function offerCorrections(dialog, form, csrf, active) {
  const template = dialog.querySelector("template").content;
  const list = form.querySelector("ol");
  const compare = form.querySelector('[type="submit"]');
  const section = form.querySelector("section");
  const reject = form.querySelector(".identifier-reject");
  const approve = form.querySelector(".identifier-approve");
  const alert = form.querySelector('[role="alert"]');
  const choices = new Map();
  const buttons = new Map();
  const post = body => fetch("/equipe/acervo/lote/identificadores/proposta", {
    method: "POST", referrerPolicy: "no-referrer",
    headers: { "content-type": "application/json", "x-elzevir-csrf": csrf },
    body: JSON.stringify(body),
  });
  let token;
  const discard = () => {
    if (token) post({ action: "reject", token }).catch(() => {
      // An abandoned token expires on the server.
    });
    token = null;
  };
  dialog.addEventListener("close", discard, { once: true });
  function refresh(busy = false) {
    compare.hidden = !choices.size;
    compare.disabled = busy;
    for (const [button, instance] of buttons) {
      button.disabled = busy || choices.size >= 5 || choices.has(instance);
    }
    for (const { input, remove } of choices.values()) {
      input.disabled = remove.disabled = busy;
    }
  }
  reject.onclick = () => {
    discard();
    section.hidden = true;
    section.querySelector("ol").replaceChildren();
    for (const { fields, open } of choices.values()) {
      fields.remove();
      open.hidden = false;
    }
    choices.clear();
    refresh();
    list.hidden = false;
    dialog.querySelector("[autofocus]").focus();
  };
  form.onsubmit = async event => {
    event.preventDefault();
    if (compare.disabled || !choices.size) return;
    refresh(true);
    alert.textContent = "";
    const rows = Array.from(choices.values(), ({ row, input }) => ({ ...row, value: input.value }));
    try {
      const reply = await post({ action: "batch", rows });
      if (!reply.ok) {
        alert.textContent = reply.status === 422 ? form.dataset.invalid
          : reply.status === 409 ? form.dataset.conflict : dialog.dataset.failed;
      } else {
        const preview = await reply.json();
        token = preview.token;
        if (!active()) return discard();
        section.querySelector("p").textContent = preview.summary;
        section.querySelector("ol").replaceChildren(...preview.rows.map(row => {
          const item = document.createElement("li");
          item.textContent = [row.title, row.label, row.scheme].filter(Boolean).join(" · ");
          const values = template.querySelector("dl").cloneNode(true);
          const [before, after] = values.querySelectorAll("dd");
          before.textContent = row.before;
          after.textContent = row.after;
          item.append(values);
          return item;
        }));
        compare.hidden = list.hidden = true;
        section.hidden = false;
        reject.focus();
        return;
      }
    } catch {
      discard();
      alert.textContent = dialog.dataset.failed;
    }
    refresh();
    if (active()) list.querySelector("input:enabled")?.focus();
  };
  approve.onclick = async () => {
    if (!token || !active()) return;
    const request = { action: "approve", token };
    token = null;
    approve.disabled = reject.disabled = true;
    let outcome = form.dataset.uncertain;
    try {
      const reply = await post(request);
      if (reply.ok) outcome = form.dataset.saved;
      else if (reply.status === 409) outcome = form.dataset.conflict;
      else if (reply.status === 403) outcome = dialog.dataset.failed;
    } catch {
      // The writer may have committed before the reply was lost.
    }
    if (!active()) return;
    form.remove();
    dialog.querySelector('[role="status"]').textContent = outcome;
    dialog.querySelector("[autofocus]").focus();
  };
  return (item, row) => {
    const open = template.querySelector(".identifier-correct").cloneNode(true);
    buttons.set(open, row.instance);
    item.append(open);
    open.onclick = () => {
      const fields = template.querySelector("div").cloneNode(true);
      const input = fields.querySelector("input");
      const remove = fields.querySelector("button");
      choices.set(row.instance, { row, input, remove, fields, open });
      open.hidden = true;
      fields.hidden = false;
      item.append(fields);
      refresh();
      input.focus();
      remove.onclick = () => {
        choices.delete(row.instance);
        fields.remove();
        open.hidden = false;
        refresh();
        open.focus();
      };
    };
  };
}

// The items of the selected families changed at once (lote.md, items 9 to 14): the
// server checks every Item and answers all refusals together.
document.addEventListener("click", async (event) => {
  const target = event.target instanceof Element ? event.target : null;
  const dialog = document.querySelector("dialog.batch-items");
  if (!dialog) return;
  if (target?.closest(".selection-items")) {
    dialog.querySelector(".batch-items-errors").replaceChildren();
    dialog.querySelector(".batch-items-status").textContent = "";
    dialog.showModal();
    return;
  }
  const apply = target?.closest(".batch-items-apply");
  if (!apply) return;
  const form = dialog.querySelector("form");
  const set = Object.fromEntries(
    [...form.querySelectorAll("select")].map((select) => [select.name, select.value]),
  );
  const status = dialog.querySelector(".batch-items-status");
  const list = dialog.querySelector(".batch-items-errors");
  list.replaceChildren();
  status.textContent = "";
  apply.disabled = true;
  try {
    const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
    const response = await fetch("/equipe/acervo/lote/exemplares", {
      method: "POST",
      headers: { "content-type": "application/json", "x-elzevir-csrf": token },
      body: JSON.stringify({ heads: [...selected], set }),
    });
    if (response.ok) {
      // The selection stays: it lives in the tab.
      location.reload();
      return;
    }
    status.textContent = dialog.dataset.failed ?? "";
    const answer = response.headers.get("content-type")?.includes("json")
      ? await response.json()
      : { text: await response.text() };
    for (const error of answer.errors ?? []) {
      const line = document.createElement("li");
      line.textContent = `${error.item}: ${error.column}, ${error.message}`;
      list.append(line);
    }
    if (answer.text) {
      const line = document.createElement("li");
      line.textContent = answer.text;
      list.append(line);
    }
  } finally {
    apply.disabled = false;
  }
});

// Saved lists (lote.md, items 15 to 22): the selection joins or leaves a list, and a
// list is deleted with a second click.
async function changeList(change) {
  const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
  const response = await fetch("/equipe/acervo/listas", {
    method: "POST",
    headers: { "content-type": "application/json", "x-elzevir-csrf": token },
    body: JSON.stringify(change),
  });
  if (response.ok) return response.json();
  const problem = document.querySelector(".selection-list-error");
  const answer = response.headers.get("content-type")?.includes("json")
    ? await response.json()
    : { errors: [{ message: await response.text() }] };
  if (problem) problem.textContent = (answer.errors ?? []).map((error) => error.message).join(" ");
  return null;
}

document.addEventListener("change", (event) => {
  const choice = event.target;
  if (!(choice instanceof HTMLSelectElement) || choice.id !== "selection-list") return;
  const name = document.querySelector(".selection-list-name");
  if (name) name.hidden = choice.value !== "new";
});

document.addEventListener("click", async (event) => {
  const target = event.target instanceof Element ? event.target : null;
  const heads = [...selected];
  if (target?.closest(".selection-list-add")) {
    const choice = document.getElementById("selection-list")?.value ?? "new";
    const change = choice === "new"
      ? { action: "create", name: document.querySelector(".selection-list-name")?.value ?? "", heads }
      : { action: "add", list: Number(choice), heads };
    const answer = await changeList(change);
    if (answer) location.assign(answer.url);
    return;
  }
  const remove = target?.closest(".selection-list-remove");
  if (remove) {
    const answer = await changeList({ action: "remove", list: Number(remove.dataset.list), heads });
    if (answer) {
      selected.clear();
      saveSelection();
      location.reload();
    }
    return;
  }
  const drop = target?.closest(".saved-list-delete");
  if (!drop) return;
  // The first click asks; the second deletes.
  if (!drop.dataset.armed) {
    drop.dataset.armed = "1";
    drop.textContent = drop.dataset.confirm ?? drop.textContent;
    return;
  }
  const answer = await changeList({ action: "delete", list: Number(drop.dataset.list) });
  if (answer) location.assign("/equipe/acervo");
});

// Esc closes the lending box of a pill first, before the family (interface §3 and §18.2).
document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || !(event.target instanceof Element)) return;
  const box = event.target.closest("details.lend-box[open]");
  if (!box) return;
  event.preventDefault();
  event.stopPropagation();
  box.open = false;
  box.querySelector("summary")?.focus();
}, true);

document.addEventListener("click", (event) => {
  const box = event.target instanceof Element && event.target.closest("[data-lend-cancel]")?.closest("details.lend-box");
  if (!box) return;
  box.open = false;
  box.querySelector("summary")?.focus();
});

// The export menu says, when it opens, what this record would lose in MARC. The link that
// is there from the start stays when the answer does not come.
document.addEventListener("toggle", async (event) => {
  const menu = event.target;
  if (!(menu instanceof HTMLDetailsElement) || !menu.dataset.leftOut || !menu.open) return;
  try {
    const answer = await fetch(menu.dataset.leftOut, { headers: { accept: "text/html" } });
    const note = menu.querySelector(".left-out-note");
    if (answer.ok && note) note.innerHTML = await answer.text();
  } catch {
    // Offline: the link stays.
  }
}, true);

// A box that opens takes the card number at once; one swapped in after a refusal too. One
// that closes forgets who was being served: no name stays in the catalog (§24.4, item 5).
document.addEventListener("toggle", (event) => {
  const box = event.target;
  if (box instanceof HTMLDetailsElement && box.classList.contains("lend-box") && !box.open) {
    box.querySelector(".lend-ask")?.replaceChildren();
  }
  if (box instanceof HTMLDetailsElement && box.classList.contains("lend-box") && box.open) {
    box.querySelector("input[name=cardnumber]")?.focus();
  }
}, true);
document.addEventListener("htmx:afterSwap", (event) => {
  event.target?.querySelector?.("details.lend-box[open] input[type=text][name=cardnumber]")?.focus();
});
// The question takes the focus once htmx has taken over its form: an Enter before that would
// leave the catalog for the bare answer.
document.addEventListener("htmx:afterSettle", (event) => {
  if (!(event.target instanceof Element) || !event.target.matches(".lend-ask")) return;
  // The box may have been closed while the server was answering.
  if (event.target.closest("details.lend-box")?.open) event.target.querySelector("button")?.focus();
  else event.target.replaceChildren();
});

// The "Contained in" row that opened the find-a-record dialog (parts-and-host.md,
// item 21). A chosen record hides the row's description, which the server takes from the
// record; "Describe instead" shows it again.
let hostRow = null;

function chooseHost(row, chosen) {
  if (!row) return;
  const record = row.querySelector('[data-name="record"]');
  const label = row.querySelector(".host-label");
  if (!record || !label) return;
  record.value = chosen ? chosen.id : "";
  label.textContent = chosen ? chosen.title : "";
  label.hidden = !chosen;
  label.closest(".cell-host")?.classList.toggle("host-chosen", Boolean(chosen));
  row.querySelector(".host-unchoose").hidden = !chosen;
  row.querySelector(".host-choose").hidden = Boolean(chosen);
}

document.addEventListener("click", (event) => {
  const confirm = event.target instanceof Element ? event.target.closest(".host-confirm") : null;
  const form = confirm?.closest("form.host-form");
  if (!form || !form.dataset.to) return;
  event.preventDefault();
  const row = hostRow;
  hostRow = null;
  chooseHost(row, { id: form.dataset.to, title: form.dataset.title });
  form.closest("dialog")?.close();
  row?.querySelector('[data-name="place"]')?.focus();
});

// Moving an Item to another record (moving.md, items 10 to 13): the pill is dragged onto
// an Instance block, or its "Move to…" button asks where it goes. Either way the dialog
// shows the server's reading of both records and what moves with the Item.
const itemMover = (item) => `/equipe/acervo/exemplar/${encodeURIComponent(item)}/mover`;
const instanceMover = (instance) => `/equipe/acervo/instancia/${encodeURIComponent(instance)}/mover`;
const workMover = (work) => `/equipe/acervo/obra/${encodeURIComponent(work)}/mover`;
const MOVERS = { work: workMover, instance: instanceMover };

// A destination chosen from the list or dropped is sent as its record number; the field
// keeps what the person typed, never that number.
async function openMove(endpoint, destination, typed) {
  const dialog = document.querySelector("dialog.move-dialog");
  if (!dialog || !endpoint) return;
  const query = destination ? `?para=${encodeURIComponent(destination)}` : "";
  let response;
  try {
    response = await fetch(`${endpoint}${query}`, { credentials: "same-origin" });
  } catch {
    return;
  }
  if (!response.ok) return;
  dialog.innerHTML = await response.text();
  const field = dialog.querySelector("[name=para]");
  if (field instanceof HTMLInputElement && destination?.startsWith("bf:")) field.value = typed ?? "";
  if (!dialog.open) dialog.showModal();
  // Focus stays in the dialog when its content is replaced: the field, Move, or the
  // first answer to "Remove the Work?".
  const focus = dialog.querySelector("[autofocus]") ?? dialog.querySelector("[name=emptied]:not(:disabled)") ?? dialog.querySelector(".move-choice") ?? dialog.querySelector("[name=para]") ?? dialog.querySelector("[name=work]") ?? dialog.querySelector("button");
  if (focus instanceof HTMLElement) focus.focus();
}

async function confirmMove(form) {
  if (form.classList.contains("delete-form")) {
    deleteBlock(form);
    return;
  }
  if (form.classList.contains("record-merge-form")) {
    mergeRecords(form);
    return;
  }
  const confirm = form.querySelector(".move-confirm");
  const problem = form.querySelector(".move-problem");
  // The lists of likely duplicates and of headings without a record open the merge dialog
  // outside the catalog screen.
  const token = document.querySelector(".catalog, .authority-duplicates, .authority-unrecorded")?.dataset.csrf ?? "";
  confirm.disabled = true;
  let response;
  try {
    response = await fetch(form.dataset.endpoint, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": token },
      body: JSON.stringify(moveBody(form)),
    });
  } catch {
    problem.textContent = form.dataset.failed;
    confirm.disabled = false;
    return;
  }
  if (response.ok) {
    offerUndo(response);
    // An Instance opens the destination's family; an Item's records are read again, and
    // the open family stays open by its fragment.
    if (form.dataset.family) goTo(form.dataset.family);
    else location.reload();
    return;
  }
  if (response.status === 409) problem.textContent = form.dataset.stale;
  else if (response.status === 422) {
    const answer = await response.json().catch(() => null);
    problem.textContent = answer?.errors?.[0]?.message ?? form.dataset.failed;
  } else problem.textContent = form.dataset.failed;
}

// The command as the dialog sends it; "Remove the Work?" is answered only when asked.
// Unlinking sends the checked Works with the versions the dialog read (authorities.md,
// item 20).
// The series dialog sends the title and each Work's number (series.md, item 6).
// Merging names the authority kept and both versions the dialog read (authority-merge.md,
// item 16).
function moveBody(form) {
  if (form.classList.contains("merge-form")) {
    return { into: Number(form.dataset.to), from_version: Number(form.dataset.version), into_version: Number(form.dataset.toVersion) };
  }
  if (form.classList.contains("unlink-form")) {
    const checked = (name, key) => [...form.querySelectorAll(`[name=${name}]:checked`)].map((input) => ({ [key]: Number(input.value), version: Number(input.dataset.version) }));
    return { works: checked("work", "work"), editions: checked("edition", "instance") };
  }
  if (form.classList.contains("in-work-form")) {
    const work = form.querySelector("[name=work]:checked");
    return { work: Number(work.value), version: Number(work.dataset.version), heading: form.querySelector("[name=heading]").value };
  }
  if (form.classList.contains("series-form")) {
    return {
      version: Number(form.dataset.version),
      title: form.querySelector("[name=title]").value,
      volumes: [...form.querySelectorAll("[name=enumeration]")].map((input) => ({
        work: Number(input.dataset.work),
        version: Number(input.dataset.version),
        enumeration: input.value,
      })),
    };
  }
  // A Work may go to no Hub at all (moving.md, item 42).
  const body = { version: Number(form.dataset.version), to: form.dataset.to ? Number(form.dataset.to) : null };
  const emptied = form.querySelector("[name=emptied]:checked");
  if (emptied) body.emptied = emptied.value;
  return body;
}

function goTo(page) {
  const target = new URL(page, location.href);
  if (target.pathname === location.pathname && target.search === location.search) {
    location.hash = target.hash;
    location.reload();
  } else location.assign(target);
}

document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  const unlink = target?.closest('[data-action="unlink-authority"]');
  if (unlink) {
    event.preventDefault();
    openMove(`${unlink.dataset.unlink}?${familyWorks(unlink)}`);
    return;
  }
  // "Correct in one Work only" takes the name already typed in the block (authorities.md,
  // item 49).
  const inWork = target?.closest('[data-action="name-in-work"]');
  if (inWork) {
    event.preventDefault();
    const typed = inWork.closest("form")?.querySelector('[data-change="Heading"] input')?.value ?? "";
    openMove(`${inWork.dataset.inWork}?${familyWorks(inWork)}&nome=${encodeURIComponent(typed)}`);
    return;
  }
  const merge = target?.closest('[data-action="merge-authority"]');
  if (merge) {
    event.preventDefault();
    // The list of likely duplicates opens it with the most used authority chosen.
    openMove(merge.dataset.merge, merge.dataset.choose);
    return;
  }
  // An authority's Works, from its block, a suggestion or the list of likely duplicates
  // (authorities.md, items 28 to 31).
  const works = target?.closest('[data-action="authority-works"]');
  if (works) {
    event.preventDefault();
    event.stopPropagation();
    openMove(works.dataset.works);
    return;
  }
  // A link opened in a new tab or window is the list's own page.
  if (!event.ctrlKey && !event.metaKey && !event.shiftKey) {
    const cords = target?.closest('[data-action="cords"], dialog .cord-pages a');
    if (cords) {
      event.preventDefault();
      openCords(cords.href);
      return;
    }
    const cord = target?.closest("dialog a.cord-line");
    if (cord) {
      event.preventDefault();
      followCord(cord);
      return;
    }
  }
  const parts = target?.closest('[data-action="host-parts"]');
  if (parts) {
    event.preventDefault();
    event.stopPropagation();
    openMove(parts.dataset.parts);
    return;
  }
  // An Instance's subscriptions (history-and-alerts.md, item 9).
  const subscriptions = target?.closest('[data-action="instance-subscriptions"]');
  if (subscriptions) {
    event.preventDefault();
    event.stopPropagation();
    openMove(subscriptions.dataset.subscriptions);
    return;
  }
  const series = target?.closest('[data-action="hub-series"]');
  if (series) {
    event.preventDefault();
    openMove(`/equipe/acervo/matriz/${encodeURIComponent(series.dataset.hub)}/serie`);
    return;
  }
  const work = target?.closest('[data-action="move-work"]');
  if (work) {
    event.preventDefault();
    openMove(workMover(work.dataset.work));
    return;
  }
  const open = target?.closest('[data-action="move-item"], [data-action="move-instance"]');
  if (open) {
    event.preventDefault();
    openMove(open.dataset.item ? itemMover(open.dataset.item) : instanceMover(open.dataset.instance));
    return;
  }
  const form = target?.closest("form.move-form");
  if (!form) return;
  const choice = target.closest(".move-choice");
  // "Swap" opens the other authority's dialog with this one chosen (item 14).
  const swap = target.closest(".merge-swap");
  if (swap) openMove(swap.dataset.endpoint, swap.dataset.choose);
  else if (choice) openMove(form.dataset.endpoint, choice.dataset.choose, form.querySelector("[name=para]")?.value);
  else if (target.closest(".move-search")) openMove(form.dataset.endpoint, form.querySelector("[name=para]").value);
  else if (target.closest(".move-confirm")) confirmMove(form);
});

// Deleting a block (record-bin.md, item 30): the server draws the preview, and the answer to
// the deletion, which is the preview again when nothing was deleted.
async function showDeletion(request, failed) {
  const dialog = document.querySelector("dialog.move-dialog");
  let response;
  try {
    response = await request;
  } catch {
    response = null;
  }
  if (!dialog || !response || !(response.ok || [404, 409, 422].includes(response.status))) {
    failed();
    return;
  }
  dialog.innerHTML = await response.text();
  offerUndo(response);
  // The families that are gone leave the selection (record-bin.md, item 34).
  for (const head of JSON.parse(dialog.querySelector("[data-gone]")?.dataset.gone ?? "[]")) selected.delete(head);
  saveSelection();
  showSelection();
  if (!dialog.open) dialog.showModal();
  dialog.querySelector("[autofocus]")?.focus();
  // The answers given before a refusal are still there.
  const merging = dialog.querySelector("form.record-merge-form");
  if (merging) mergeReady(merging);
}

const catalogToken = () => document.querySelector(".catalog, .record-duplicates")?.dataset.csrf ?? "";

const postDeletion = (address, body) =>
  fetch(address, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": catalogToken() },
    body: JSON.stringify(body),
  });

function deleteBlock(form) {
  const confirm = form.querySelector(".move-confirm");
  const emptied = form.querySelector("[name=emptied]:checked");
  confirm.disabled = true;
  const problem = form.querySelector(".move-problem");
  problem.textContent = form.dataset.busy ?? "";
  // A selection sends its families; a block, what the preview read of it.
  const body = form.dataset.families
    ? { families: JSON.parse(form.dataset.families) }
    : { read: JSON.parse(form.dataset.read), with_items: Boolean(form.dataset.items), emptied: emptied?.value ?? null };
  const request = postDeletion(form.dataset.endpoint, body);
  showDeletion(request, () => {
    problem.textContent = form.dataset.failed;
    confirm.disabled = false;
  });
}

document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest(".selection-delete")) {
    showDeletion(postDeletion("/equipe/acervo/lote/exclusao/previa", { heads: selectedHeads() }), () => {});
    return;
  }
  const open = target?.closest('[data-action="delete-block"]');
  if (!open) return;
  event.preventDefault();
  event.stopPropagation();
  showDeletion(fetch(open.dataset.delete, { credentials: "same-origin" }), () => {});
});

// Merging two blocks (record-merge.md, items 27 to 32): the server draws the two side by
// side, and the answer to the merge, which is the dialog again when nothing was merged.
const owedChoices = (form) => {
  const names = new Set([...form.querySelectorAll("input[type=radio]")].map((input) => input.name));
  return [...names].filter((name) => !form.querySelector(`input[name="${CSS.escape(name)}"]:checked`));
};

function mergeReady(form) {
  const confirm = form.querySelector(".move-confirm");
  if (confirm) confirm.disabled = owedChoices(form).length > 0;
}

function mergeRecords(form) {
  const confirm = form.querySelector(".move-confirm");
  if (!confirm || confirm.disabled || owedChoices(form).length > 0) return;
  confirm.disabled = true;
  const decisions = [...form.querySelectorAll('input[name^="decide-"]:checked')].map((input) => ({ part: input.name.slice("decide-".length), side: input.value }));
  const request = postDeletion(form.dataset.endpoint, {
    into: Number(form.dataset.to),
    from_version: Number(form.dataset.version),
    into_version: Number(form.dataset.toVersion),
    decisions,
    emptied: form.querySelector("[name=emptied]:checked")?.value ?? null,
  });
  showDeletion(request, () => {
    form.querySelector(".move-problem").textContent = form.dataset.failed;
    confirm.disabled = false;
  });
}

document.addEventListener("change", (event) => {
  const form = event.target instanceof HTMLInputElement ? event.target.closest("form.record-merge-form") : null;
  if (form && event.target.type === "radio") mergeReady(form);
});

document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  const open = target?.closest('[data-action="merge-record"]');
  if (open) {
    event.preventDefault();
    event.stopPropagation();
    // The list of possible duplicates opens it with the one that stays chosen.
    openMove(open.dataset.merge, open.dataset.choose);
    return;
  }
  const all = target?.closest(".merge-all-kept");
  if (!all) return;
  const form = all.closest("form");
  for (const input of form.querySelectorAll('input[name^="decide-"][value="kept"]')) input.checked = true;
  mergeReady(form);
  (form.querySelector(".move-confirm:not(:disabled)") ?? form.querySelector("[name=emptied]:not(:disabled)"))?.focus();
});

// Once something was deleted or merged, closing the dialog reads the listing again.
document.addEventListener("close", (event) => {
  if (event.target instanceof Element && event.target.querySelector(".delete-done")) location.reload();
}, true);

// The Works of an authority block's family, for the dialogs that list those that name it
// (authorities.md, items 17, 18 and 49).
function familyWorks(button) {
  const family = button.closest(".family-grid");
  const works = [...(family?.querySelectorAll(".card-work[data-node]") ?? [])].map((card) => card.dataset.node.slice(1));
  return `obras=${works.slice(0, 64).join(",")}`;
}

// "Unlink" waits for a Work or an edition, and warns when a checked Work loses its main entry
// (items 18 and 19).
document.addEventListener("change", (event) => {
  const input = event.target;
  if (!(input instanceof HTMLInputElement) || !["work", "edition"].includes(input.name)) return;
  const form = input.closest("form.unlink-form");
  if (!form) return;
  const checked = [...form.querySelectorAll("[name=work]:checked, [name=edition]:checked")];
  form.querySelector(".move-confirm").disabled = checked.length === 0;
  form.querySelector(".unlink-main").hidden = !checked.some((box) => box.dataset.main);
});

// "Move" waits for the answer to "Remove the Work?" (moving.md, item 25).
document.addEventListener("change", (event) => {
  const input = event.target;
  if (!(input instanceof HTMLInputElement) || input.name !== "emptied") return;
  const form = input.closest("form.move-form");
  const confirm = form?.querySelector(".move-confirm");
  if (confirm && form.dataset.ready) confirm.disabled = false;
});

// A name typed again after a refusal can be sent again (authorities.md, item 54).
document.addEventListener("input", (event) => {
  const form = event.target instanceof HTMLInputElement ? event.target.closest("form.in-work-form") : null;
  if (!form || !form.querySelector("[name=work]:checked")) return;
  form.querySelector(".move-confirm").disabled = false;
  form.querySelector("[role=alert]").textContent = "";
});

// Enter in the series dialog turns the Hub into a series, and in the name of one Work
// corrects it; it never submits the cancel.
document.addEventListener("keydown", (event) => {
  const input = event.target;
  if (event.key !== "Enter" || !(input instanceof HTMLInputElement)) return;
  const form = input.closest("form.series-form, form.in-work-form");
  if (!form) return;
  event.preventDefault();
  // Without a Work chosen there is nothing to correct yet.
  if (form.classList.contains("in-work-form") && !form.querySelector("[name=work]:checked")) return;
  confirmMove(form);
});

document.addEventListener("keydown", (event) => {
  const input = event.target;
  if (event.key !== "Enter" || !(input instanceof HTMLInputElement) || input.name !== "para") return;
  const form = input.closest("form.move-form");
  if (!form) return;
  // Enter looks the destination up; it never submits the dialog's cancel.
  event.preventDefault();
  openMove(form.dataset.endpoint, input.value);
});

// An Item pill drops on an Instance block (moving.md, item 10); a Hub, a Work or an
// Instance, by its top bar, on another of its level, which merges the two (record-merge.md,
// item 34); an Instance also on a Work block (moving.md, item 23). A drop only opens the
// decision, and a line says which one while the block is over a card.
let dragged = null;

function dropTarget(event) {
  const card = event.target instanceof Element && dragged ? event.target.closest(".card") : null;
  const way = card && dragged.find(({ cards }) => cards.includes(card));
  return way ? { card, way } : null;
}

document.addEventListener("dragstart", (event) => {
  const element = event.target instanceof Element ? event.target : null;
  if (!element?.matches('li.item-pill[draggable="true"], .card > .card-top[draggable="true"]')) return;
  const block = blockOf(element);
  if (!block) return;
  dragged = waysOf(block);
  event.dataTransfer.effectAllowed = "move";
  event.dataTransfer.setData("text/plain", block.dataset.block ?? "");
  showReceivers(dragged.flatMap(({ cards }) => cards));
});

document.addEventListener("dragend", () => {
  if (!dragged) return;
  dragged = null;
  keysStatus(null);
  document.querySelector(".catalog")?.classList.remove("moving-item");
  for (const card of document.querySelectorAll(".drop-ready, .drop-over")) card.classList.remove("drop-ready", "drop-over");
});

document.addEventListener("dragover", (event) => {
  const target = dropTarget(event);
  if (!target) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = "move";
  if (target.card.classList.contains("drop-over")) return;
  for (const other of document.querySelectorAll(".drop-over")) other.classList.remove("drop-over");
  target.card.classList.add("drop-over");
  keysStatus(target.way.drops, true);
});

document.addEventListener("dragleave", (event) => {
  const card = event.target instanceof Element ? event.target.closest(".drop-over") : null;
  if (!card || card.contains(event.relatedTarget)) return;
  card.classList.remove("drop-over");
  if (dragged) keysStatus(null);
});

document.addEventListener("drop", (event) => {
  const target = dropTarget(event);
  if (!target) return;
  event.preventDefault();
  target.way.open(target.card);
});

// A line's name that is an IRI shows the link that opens it (editing.md, item 57).
document.addEventListener("input", (event) => {
  const field = event.target;
  if (!(field instanceof HTMLInputElement) || field.dataset.kind !== "named") return;
  const link = field.parentElement?.querySelector(".detail-link");
  if (!link) return;
  const name = field.value.trim();
  link.hidden = !isLink(name);
  if (!link.hidden) link.href = name;
});

// The viewer inside a "Digital files" card (deposit.md, stage 5, item 16): "View" shows a
// PDF in a frame for the browser's own viewer, an image, or a recording in the browser's own
// player, in the card itself, which grows like the item grid. Esc closes it before anything else. Without this script the link
// opens the file in a new tab.
let cardViewerLink = null;
function closeCardViewer() {
  const card = document.querySelector(".digital-card.viewing");
  if (!card) return false;
  card.classList.remove("viewing");
  const viewer = card.querySelector(".digital-viewer");
  if (viewer instanceof HTMLElement) {
    viewer.hidden = true;
    // A closed viewer lets go of the file, so a long PDF stops loading.
    viewer.querySelector(".digital-viewer-body")?.replaceChildren();
  }
  if (cardViewerLink?.isConnected) cardViewerLink.focus();
  cardViewerLink = null;
  return true;
}
document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  if (!target) return;
  if (target.closest("[data-card-viewer-close]")) {
    closeCardViewer();
    return;
  }
  const link = target.closest("a[data-card-viewer]");
  if (!(link instanceof HTMLAnchorElement) || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const card = link.closest(".digital-card");
  const viewer = card?.querySelector(".digital-viewer");
  const body = viewer?.querySelector(".digital-viewer-body");
  if (!card || !(viewer instanceof HTMLElement) || !body) return;
  event.preventDefault();
  closeCardViewer();
  const label = link.dataset.label ?? "";
  const title = viewer.querySelector(".digital-viewer-title");
  if (title) title.textContent = label;
  const parts = link.parentElement?.querySelector("template.player-parts");
  if (link.dataset.cardViewer === "player" && parts instanceof HTMLTemplateElement) {
    body.replaceChildren(document.importNode(parts.content, true));
  } else {
    const shown = document.createElement(link.dataset.cardViewer === "image" ? "img" : "iframe");
    shown.setAttribute("src", link.getAttribute("href") ?? link.href);
    if (shown instanceof HTMLImageElement) shown.alt = label;
    else shown.title = label;
    body.replaceChildren(shown);
  }
  viewer.hidden = false;
  card.classList.add("viewing");
  cardViewerLink = link;
  const close = viewer.querySelector("[data-card-viewer-close]");
  if (close instanceof HTMLElement) close.focus();
});
