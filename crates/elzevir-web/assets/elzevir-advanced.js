// SPDX-License-Identifier: GPL-3.0-or-later
// The advanced search panel's one state (docs/specs/catalog/advanced-search.md, items 14
// to 16). The panel's form is the only source of truth: the strip's chips, the expression
// preview and the counts are drawn from it. A change redraws chips and preview at once and
// asks the server for the counts 300 ms after the last change; a chip's × changes the form.
// The list moves only when the form is sent (Search or Enter), and while the form differs
// from the list's search the strip says so. Without this script the panel is a plain form.
// No inline script or style: the CSP forbids them.
const COUNT_DELAY = 300;
const ROW_NAMES = ["op", "in", "m", "q"];

// The staff catalog and the OPAC share the panel (item 38): the form names where it counts,
// which header bar holds row 1 and in which of the bar's scopes.
const form = document.getElementById("advanced-form");
const BAR = form?.dataset.bar ?? "#staff-bar";
const SCOPES = (form?.dataset.scopes ?? "acervo").split(" ");

// Row 1's suffix is empty; row n from 2 on is "n".
const suffix = (index) => (index === 0 ? "" : String(index + 1));
const hasText = (text) => /[\p{L}\p{N}]/u.test(text);
const fill = (template, name, value) => (template ?? "").replace(`{${name}}`, value);

function rows() {
  return [...form.querySelectorAll(".advanced-rows > .advanced-row")];
}

function control(row, name) {
  return row.querySelector(`[name^="${name}"]`);
}

// A row as the server reads it, with the labels the panel shows for its choices.
function readRow(row, index) {
  const pick = (name) => {
    const select = control(row, name);
    if (!(select instanceof HTMLSelectElement)) return { value: "", label: "" };
    return { value: select.value, label: select.selectedOptions[0]?.textContent ?? "" };
  };
  const text = control(row, "q")?.value.trim().slice(0, 256) ?? "";
  return { row, index, operator: pick("op"), field: pick("in"), mode: pick("m"), text };
}

// The parameters the form sends, without the rows that have no text and the empty fields,
// so the address, the count and the comparison with the list's search agree. While the
// form builds its own entries (`formdata`), those are passed in: a new `FormData` of the
// form would throw then.
function parameters(entries = null) {
  const skipped = new Set();
  rows().forEach((row, index) => {
    // Row 1 browses from the first heading when it has no text (item 58).
    const browsing = index === 0 && control(row, "m")?.value === "browse";
    if (!browsing && !hasText(control(row, "q")?.value ?? "")) {
      for (const name of ROW_NAMES) skipped.add(name + suffix(index));
    }
  });
  const sent = new URLSearchParams();
  for (const [name, value] of entries ?? new FormData(form)) {
    if (typeof value === "string" && value.trim() !== "" && !skipped.has(name)) sent.append(name, value);
  }
  return sent;
}

// Rows are named by their place, so removing one numbers the rows below it again (rule 5).
function renumber() {
  rows().forEach((row, index) => {
    for (const name of ROW_NAMES) {
      const field = control(row, name);
      if (field) field.name = name + suffix(index);
    }
  });
  const full = rows().length >= Number(form.dataset.maxRows);
  const add = form.querySelector(".advanced-add-row");
  if (add instanceof HTMLElement) add.hidden = full;
}

function addRow() {
  const template = form.querySelector("template.advanced-row-template");
  const add = form.querySelector(".advanced-add-row");
  if (!(template instanceof HTMLTemplateElement) || !add) return;
  const row = template.content.firstElementChild?.cloneNode(true);
  if (!(row instanceof HTMLElement)) return;
  template.before(row);
  renumber();
  control(row, "q")?.focus();
  changed();
}

function removeRow(row) {
  row.remove();
  renumber();
  changed();
}

// A row as its chip says it, as the server's `row_label` does.
function rowLabel(read) {
  const words = (form.dataset.wordFields ?? "").split(" ").includes(read.field.value);
  const start = (form.dataset.startFields ?? "").split(" ").includes(read.field.value);
  const exact = (form.dataset.exactFields ?? "").split(" ").includes(read.field.value);
  const browse = read.index === 0 && (form.dataset.browseFields ?? "").split(" ").includes(read.field.value);
  const key = { phrase: words, any: words, approximate: words, start, exact, browse }[read.mode.value] ? `labelRow${read.mode.value[0].toUpperCase()}${read.mode.value.slice(1)}` : "";
  return key ? fill(form.dataset[key], "text", read.text) : read.text;
}

// The rows as one expression, read top to bottom (item 7): "(A or B) and C".
function expression(read) {
  let shown = "";
  let last = "";
  for (const row of read) {
    const term = `${row.field.label}: ${rowLabel(row)}`;
    if (shown === "") {
      shown = row.index > 0 && row.operator.value === "not" ? `${row.operator.label} ${term}` : term;
      continue;
    }
    if (last && last !== row.operator.value) shown = `(${shown})`;
    shown = `${shown} ${row.operator.label} ${term}`;
    last = row.operator.value;
  }
  return shown;
}

function chip(text, remove) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "chip chip-filter";
  button.title = form.dataset.remove ?? "";
  button.append(`${text} `);
  const cross = document.createElement("span");
  cross.setAttribute("aria-hidden", "true");
  cross.textContent = "×";
  button.append(cross);
  button.addEventListener("click", () => {
    remove();
    changed();
  });
  return button;
}

// The header bar is the catalog's only text box: in the Catalog scope, and on the staff
// side in the Repository scope that is the same listing with a deposit filter (deposit.md,
// stage 5, item 15), it is row 1 (item 12). Before htmx brings the full staff header, the
// plain one has a scope select.
function catalogScope() {
  const chosen = document.querySelector(`${BAR} input[name=escopo]:checked, ${BAR} select[name=escopo]`);
  return !(chosen instanceof HTMLInputElement || chosen instanceof HTMLSelectElement)
    || SCOPES.includes(chosen.value);
}

function box() {
  const input = document.querySelector(`${BAR} input[name=q]`);
  return input instanceof HTMLInputElement && catalogScope() ? input : null;
}

// The bar names row 1's field when it is not "any" ("in Title", item 14), and shows its text.
function drawBar(first) {
  const input = box();
  if (input && first && input.value !== first.text && document.activeElement !== input) input.value = first.text;
  const field = document.querySelector(`${BAR} .bar-field`);
  if (!(field instanceof HTMLElement)) return;
  const named = first && first.field.value !== "any" && catalogScope();
  field.textContent = named ? fill(form.dataset.labelBarField, "field", first.field.label) : "";
  field.hidden = !named;
}

function rowChips(read) {
  const chips = [];
  for (const row of read) {
    if (row.index === 0) {
      if (row.field.value === "any" && row.mode.value === "all") continue;
      chips.push(chip(`${row.field.label}: ${rowLabel(row)}`, () => {
        const text = control(row.row, "q");
        if (text) text.value = "";
        const mirrored = box();
        if (mirrored) mirrored.value = "";
      }));
      continue;
    }
    const shown = rowLabel(row);
    const label = { or: form.dataset.labelRowOr, not: form.dataset.labelRowNot }[row.operator.value];
    chips.push(chip(`${row.field.label}: ${label ? fill(label, "text", shown) : shown}`, () => removeRow(row.row)));
  }
  return chips;
}

function yearChip() {
  const year = (input) => (/^[12]\d{3}$/.test(input.value.trim()) ? Number(input.value.trim()) : null);
  return rangeChip("year", year, String, form.dataset.labelYears);
}

// The staff's acquisition range (item 47): dates typed as YYYY-MM-DD.
function acquiredChip() {
  const day = (input) => (/^\d{4}-\d{2}-\d{2}$/.test(input.value) ? input.value : null);
  // A day as the server's chip writes it: dd/mm/yyyy in Portuguese, as typed otherwise.
  const shown = (value) => (document.documentElement.lang.startsWith("pt") ? value.split("-").reverse().join("/") : value);
  return rangeChip("acquired", day, shown, form.dataset.labelAcquired);
}

function rangeChip(name, read, show, title) {
  const from = form.querySelector(`input[name=${name}_from]`);
  const to = form.querySelector(`input[name=${name}_to]`);
  if (!(from instanceof HTMLInputElement) || !(to instanceof HTMLInputElement)) return [];
  // A range whose start is after its end is read with the ends swapped (items 3 and 47).
  const [start, end] = [read(from), read(to)].sort((a, b) => (a === null || b === null ? 0 : a < b ? -1 : a > b ? 1 : 0));
  let text = "";
  if (start !== null && end !== null) text = start === end ? show(start) : `${show(start)}–${show(end)}`;
  else if (start !== null) text = fill(form.dataset.labelYearsFrom, "year", show(start));
  else if (end !== null) text = fill(form.dataset.labelYearsUntil, "year", show(end));
  if (text === "") return [];
  return [chip(`${title}: ${text}`, () => {
    from.value = "";
    to.value = "";
  })];
}

// The filters the panel has no control for, "To fill in" among them (quality-rules.md,
// item 19).
const KEPT = "input[type=hidden]:is([name=f], [name=incomplete])";

function filterChips() {
  const checked = [...form.querySelectorAll("input[type=checkbox][name=f]:checked")].map((box) =>
    chip(box.dataset.label ?? box.value, () => {
      box.checked = false;
    }),
  );
  // The staff's deposit state is a radio, never a chip: the strip shows it as segmented
  // buttons (deposit.md, stage 5, items 15 and 22).
  const kept = [...form.querySelectorAll(KEPT)].map((input) =>
    chip(input.dataset.label ?? input.value, () => input.remove()),
  );
  return [...checked, ...kept];
}

function clearButton() {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "facet-clear";
  button.textContent = form.dataset.labelClear ?? "";
  button.addEventListener("click", () => {
    for (const box of form.querySelectorAll("input[type=checkbox][name=f]")) box.checked = false;
    for (const input of form.querySelectorAll(KEPT)) input.remove();
    for (const input of form.querySelectorAll("input[name=year_from], input[name=year_to], input[name=acquired_from], input[name=acquired_to]")) input.value = "";
    changed();
  });
  return button;
}

// The list's search, as the page was loaded or last searched.
let shownSearch = "";

function draw() {
  const all = rows().map(readRow);
  drawBar(all[0]);
  const read = all.filter((row) => hasText(row.text));
  const preview = form.querySelector(".advanced-preview");
  if (preview instanceof HTMLElement) {
    preview.textContent = expression(read);
    preview.hidden = preview.textContent === "";
  }
  const chips = document.querySelector(".facet-strip .facet-chips");
  if (chips) {
    const filters = [...filterChips(), ...yearChip(), ...acquiredChip()];
    const drawn = [...rowChips(read), ...filters, ...(filters.length > 0 ? [clearButton()] : [])];
    // Unchanged chips stay in place: a field's `change` on blur redraws while the pointer
    // is down on a chip, and a replaced chip would lose that click.
    const same = (node, index) => node.textContent === drawn[index]?.textContent && node.tagName === "BUTTON";
    if (chips.children.length !== drawn.length || ![...chips.children].every(same)) chips.replaceChildren(...drawn);
  }
  // Each group's badge counts what it has chosen, for the folded groups on a phone.
  for (const group of form.querySelectorAll(".advanced-group")) {
    const badge = group.querySelector(".advanced-chosen");
    if (!(badge instanceof HTMLElement)) continue;
    const years = [...group.querySelectorAll("input[type=number], input[type=date]")].some((input) => input.value.trim() !== "");
    const chosen = group.classList.contains("advanced-years") ? Number(years) : group.querySelectorAll("input:checked:not([value='deposit:any'])").length;
    badge.textContent = String(chosen);
    badge.hidden = chosen === 0;
    group.classList.toggle("advanced-active", chosen > 0);
  }
  const stale = document.querySelector(".facet-strip .advanced-stale");
  if (stale instanceof HTMLElement) stale.hidden = parameters().toString() === shownSearch;
}

// The counts of the panel's state: the family total and each value's families (item 15).
let timer = 0;
let pending = null;

async function count() {
  pending?.abort();
  pending = new AbortController();
  let answer;
  try {
    const response = await fetch(`${form.dataset.countUrl}?${parameters()}`, {
      credentials: "same-origin",
      headers: { Accept: "application/json" },
      signal: pending.signal,
    });
    if (!response.ok) return;
    answer = await response.json();
  } catch {
    // A newer change aborted this request, or the network failed: the counts stay as
    // they were until the next change.
    return;
  }
  for (const target of document.querySelectorAll(".advanced-families, .facet-strip .facet-families")) {
    target.textContent = answer.families_text ?? "";
  }
  const show = form.querySelector(".advanced-submit-phone");
  if (show && answer.show_text) show.textContent = answer.show_text;
  for (const box of form.querySelectorAll("input[type=checkbox][name=f]")) {
    const [facet, ...rest] = box.value.split(":");
    const families = answer.facets?.[facet]?.[rest.join(":")];
    const shown = box.closest("label")?.querySelector(".facet-count");
    if (shown) shown.textContent = families === undefined ? "" : String(families);
  }
}

function changed() {
  draw();
  window.clearTimeout(timer);
  timer = window.setTimeout(count, COUNT_DELAY);
}

// A group's longer list is narrowed by its filter box, ignoring case and accents (item 14).
const folded = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

function filterValues(input) {
  const wanted = folded(input.value.trim());
  const list = input.closest(".advanced-values");
  for (const label of list?.querySelectorAll("label") ?? []) {
    label.hidden = wanted !== "" && !folded(label.textContent ?? "").includes(wanted);
  }
}

// The phone sheet starts with its groups folded (item 18).
const PHONE = "(max-width: 700px)";

function start() {
  if (window.matchMedia(PHONE).matches) {
    for (const group of form.querySelectorAll("details.advanced-group")) group.open = false;
  }
  for (const button of form.querySelectorAll(".advanced-remove-row")) {
    if (button instanceof HTMLElement) button.hidden = false;
  }
  renumber();
  shownSearch = parameters().toString();
  for (const input of form.querySelectorAll(".advanced-filter")) {
    if (input instanceof HTMLElement) input.hidden = false;
  }
  // One filter menu open at a time; a long list's filter box takes the focus.
  form.addEventListener("toggle", (event) => {
    const menu = event.target;
    if (!(menu instanceof HTMLDetailsElement) || !menu.matches(".advanced-group") || !menu.open) return;
    for (const other of form.querySelectorAll("details.advanced-group[open]")) {
      if (other !== menu) other.open = false;
    }
    if (!window.matchMedia(PHONE).matches) menu.querySelector(".advanced-filter")?.focus();
  }, true);
  // A click outside an open menu closes it; Esc closes it before the panel.
  document.addEventListener("click", (event) => {
    if (window.matchMedia(PHONE).matches) return;
    for (const menu of form.querySelectorAll("details.advanced-group[open], details.advanced-save[open]")) {
      if (!(event.target instanceof Node) || !menu.contains(event.target)) menu.open = false;
    }
  });
  form.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    const menu = event.target instanceof Element ? event.target.closest("details.advanced-group[open], details.advanced-save[open]") : null;
    if (!menu) return;
    event.preventDefault();
    event.stopPropagation();
    menu.open = false;
    menu.querySelector(":scope > summary")?.focus();
  }, true);
  form.addEventListener("keydown", (event) => {
    // Enter in a filter box narrows the list; it does not send the search.
    if (event.key === "Enter" && event.target instanceof Element && event.target.matches(".advanced-filter")) {
      event.preventDefault();
    }
  });
  form.addEventListener("input", (event) => {
    // The saved search's name belongs to its own form, not to the search.
    if (event.target instanceof HTMLInputElement && event.target.form !== form) return;
    if (event.target instanceof HTMLInputElement && event.target.matches(".advanced-filter")) {
      filterValues(event.target);
      return;
    }
    const first = rows()[0];
    const mirrored = box();
    if (first && mirrored && event.target === control(first, "q")) mirrored.value = event.target.value;
    changed();
  });
  form.addEventListener("change", (event) => {
    if (!(event.target instanceof HTMLInputElement) || event.target.form === form) changed();
  });
  // Deleting a saved search asks first (item 54).
  form.addEventListener("click", (event) => {
    const button = event.target instanceof Element ? event.target.closest("button[data-confirm]") : null;
    if (button instanceof HTMLElement && !window.confirm(button.dataset.confirm ?? "")) event.preventDefault();
  });
  form.addEventListener("click", (event) => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest(".advanced-add-row")) addRow();
    const remove = event.target.closest(".advanced-remove-row");
    const row = remove?.closest(".advanced-row");
    if (row) removeRow(row);
  });
  // The address keeps only what the search holds.
  form.addEventListener("formdata", (event) => {
    const sent = parameters([...event.formData]);
    for (const name of [...new Set(event.formData.keys())]) event.formData.delete(name);
    for (const [name, value] of sent) event.formData.append(name, value);
  });
  // Typing in the bar types row 1, and Enter there searches the whole state.
  document.addEventListener("input", (event) => {
    const first = rows()[0];
    const text = first ? control(first, "q") : null;
    if (event.target === box() && text) {
      text.value = event.target.value;
      changed();
    }
  });
  document.addEventListener(
    "submit",
    (event) => {
      if (!(event.target instanceof Element) || !event.target.matches(`${BAR} .search-row`)) return;
      const input = box();
      const first = rows()[0];
      const text = first ? control(first, "q") : null;
      if (!input || !text) return;
      // The panel's form sends the bar's text with everything else.
      event.preventDefault();
      event.stopPropagation();
      text.value = input.value;
      form.requestSubmit();
    },
    true,
  );
  // A page of the same search swapped in by htmx brings the server's chips back; the
  // full header arrives the same way, and takes the focus the catalog's box had.
  document.addEventListener("htmx:afterSettle", (event) => {
    draw();
    const input = box();
    const panel = document.getElementById("advanced-panel");
    if (event.target instanceof Element && event.target.matches(BAR) && input && panel?.hidden && document.activeElement === document.body) input.focus();
  });
  // A scope picked in the bar changes whether it is row 1.
  document.addEventListener("change", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.name === "escopo") draw();
  });
  // While the panel is open the staff list's strip (views, saved lists, chips) sits at
  // its foot, and goes back above the list when it closes (item 14).
  const panel = document.getElementById("advanced-panel");
  if (panel) {
    new MutationObserver(placeStrip).observe(panel, { attributes: true, attributeFilter: ["hidden"] });
    document.addEventListener("htmx:afterSettle", placeStrip);
  }
  placeStrip();
  draw();
}

function placeStrip() {
  const panel = document.getElementById("advanced-panel");
  const slot = form.querySelector(".advanced-strip");
  const families = document.getElementById("families");
  if (!panel || !slot || !families) return;
  const listed = families.querySelector(":scope > .facet-strip");
  const moved = slot.querySelector(":scope > .facet-strip");
  if (!panel.hidden) {
    // A page swapped in brings a fresh strip: it replaces the one moved before.
    if (listed) {
      moved?.remove();
      slot.append(listed);
    }
  } else if (moved) {
    if (listed) moved.remove();
    else families.prepend(moved);
  }
}

if (form) start();
