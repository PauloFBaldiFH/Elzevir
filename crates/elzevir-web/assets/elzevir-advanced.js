// SPDX-License-Identifier: GPL-3.0-or-later
// The advanced search panel's one state (docs/specs/catalog/advanced-search.md, items 14
// to 16). The panel's form is the only source of truth: the strip's chips, the expression
// preview and the counts are drawn from it. A change redraws chips and preview at once and
// asks the server for the counts 300 ms after the last change; a chip's × changes the form.
// The list moves only when the form is sent (Search or Enter), and while the form differs
// from the list's search the strip says so. Without this script the panel is a plain form.
// No inline script or style: the CSP forbids them.
const COUNT_URL = "/equipe/acervo/contagem";
const COUNT_DELAY = 300;
const ROW_NAMES = ["op", "in", "m", "q"];

const form = document.getElementById("advanced-form");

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
    if (!hasText(control(row, "q")?.value ?? "")) {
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
  const key = { phrase: words, any: words, start }[read.mode.value] ? `labelRow${read.mode.value[0].toUpperCase()}${read.mode.value.slice(1)}` : "";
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

// The bar's text box mirrors row 1 until the catalog row goes (item 12).
const box = () => document.querySelector(".catalog-search input[name=q]");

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
  const from = form.querySelector("input[name=year_from]");
  const to = form.querySelector("input[name=year_to]");
  if (!(from instanceof HTMLInputElement) || !(to instanceof HTMLInputElement)) return [];
  const year = (input) => (/^[12]\d{3}$/.test(input.value.trim()) ? Number(input.value.trim()) : null);
  // A range whose start is after its end is read with the ends swapped (item 3).
  const [start, end] = [year(from), year(to)].sort((a, b) => (a === null || b === null ? 0 : a - b));
  let text = "";
  if (start !== null && end !== null) text = start === end ? String(start) : `${start}–${end}`;
  else if (start !== null) text = fill(form.dataset.labelYearsFrom, "year", String(start));
  else if (end !== null) text = fill(form.dataset.labelYearsUntil, "year", String(end));
  if (text === "") return [];
  return [chip(`${form.dataset.labelYears}: ${text}`, () => {
    from.value = "";
    to.value = "";
  })];
}

function filterChips() {
  const checked = [...form.querySelectorAll("input[type=checkbox][name=f]:checked")].map((box) =>
    chip(box.dataset.label ?? box.value, () => {
      box.checked = false;
    }),
  );
  const kept = [...form.querySelectorAll("input[type=hidden][name=f]")].map((input) =>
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
    for (const input of form.querySelectorAll("input[type=hidden][name=f]")) input.remove();
    for (const input of form.querySelectorAll("input[name=year_from], input[name=year_to]")) input.value = "";
    changed();
  });
  return button;
}

// The list's search, as the page was loaded or last searched.
let shownSearch = "";

function draw() {
  const read = rows().map(readRow).filter((row) => hasText(row.text));
  const preview = form.querySelector(".advanced-preview");
  if (preview instanceof HTMLElement) {
    preview.textContent = expression(read);
    preview.hidden = preview.textContent === "";
  }
  const chips = document.querySelector(".facet-strip .facet-chips");
  if (chips) {
    const filters = [...filterChips(), ...yearChip()];
    const drawn = [...rowChips(read), ...filters, ...(filters.length > 0 ? [clearButton()] : [])];
    // Unchanged chips stay in place: a field's `change` on blur redraws while the pointer
    // is down on a chip, and a replaced chip would lose that click.
    const same = (node, index) => node.textContent === drawn[index]?.textContent && node.tagName === "BUTTON";
    if (chips.children.length !== drawn.length || ![...chips.children].every(same)) chips.replaceChildren(...drawn);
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
    const response = await fetch(`${COUNT_URL}?${parameters()}`, {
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

function start() {
  for (const button of form.querySelectorAll(".advanced-remove-row")) {
    if (button instanceof HTMLElement) button.hidden = false;
  }
  renumber();
  shownSearch = parameters().toString();
  form.addEventListener("input", (event) => {
    const first = rows()[0];
    const mirrored = box();
    if (first && mirrored && event.target === control(first, "q")) mirrored.value = event.target.value;
    changed();
  });
  form.addEventListener("change", changed);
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
  // Typing in the catalog's box types row 1, and Enter there searches the whole state.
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
      if (!(event.target instanceof Element) || !event.target.matches(".catalog-search")) return;
      // Before htmx sees it: the panel's form sends the box's text with everything else.
      event.preventDefault();
      event.stopPropagation();
      form.requestSubmit();
    },
    true,
  );
  // A page of the same search swapped in by htmx brings the server's chips back.
  document.addEventListener("htmx:afterSettle", draw);
  draw();
}

if (form) start();
