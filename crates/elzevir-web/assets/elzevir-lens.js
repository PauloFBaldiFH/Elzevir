// SPDX-License-Identifier: GPL-3.0-or-later
// The record template a form is drawn by (docs/specs/catalog/record-templates.md, items 1b
// to 1e, 4 and 6). Every field is in the page with its value: what the template does not
// show is hidden, and changing the template moves the same fields to other sections.

import { showAlert } from "/static/elzevir-catalog.js";
import { enter, filled, mark, showAll } from "/static/elzevir-form.js";

const barOf = (form) => form.querySelector(".form-lens");
const choiceOf = (form) => barOf(form)?.querySelector(".form-lens-choice") ?? null;
const asked = new WeakMap();

/** A field by its block, its change and its property: a new family has a Title in both. */
export function fieldKey(field) {
  return `${field.closest("[data-part]")?.dataset.part ?? ""}|${field.dataset.change}|${field.dataset.property ?? ""}`;
}

/** The fields out of sight that hold a value. */
const outside = (form) => [...form.querySelectorAll(".form-section-out .form-field")].filter(filled);

/** Names, above the buttons, the fields with a value that do not show. */
export function tellOutside(form) {
  const notice = form.querySelector(".form-outside");
  if (!notice) return;
  const fields = form.classList.contains("shows-all") ? [] : outside(form);
  const list = notice.querySelector(".form-outside-list");
  const told = [...list.children];
  if (told.length !== fields.length || told.some((button, at) => button.field !== fields[at])) {
    list.replaceChildren(
      ...fields.map((field) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "quiet";
        button.textContent = field.dataset.name;
        button.field = field;
        return button;
      }),
    );
  }
  notice.hidden = fields.length === 0;
}

/** The sections of a form by block; a form that edits has one block. */
function blocks(form) {
  const parts = [...form.querySelectorAll(".form-part")];
  return new Map((parts.length ? parts : [form.querySelector(".form-parts")]).map((part) => [part.dataset.part ?? "", part]));
}

/** Puts the fields of `form`, with what was typed, in the sections of `drawn`. */
function move(form, drawn) {
  const live = new Map([...form.querySelectorAll(".form-field")].map((field) => [fieldKey(field), field]));
  for (const field of drawn.querySelectorAll(".form-field")) {
    const key = fieldKey(field);
    const typed = live.get(key);
    if (!typed) continue;
    live.delete(key);
    field.replaceWith(typed);
  }
  const fresh = blocks(drawn);
  for (const [name, block] of blocks(form)) {
    const old = [...block.querySelectorAll(":scope > .form-section")];
    const sections = [...(fresh.get(name)?.querySelectorAll(":scope > .form-section") ?? [])];
    if (!old.length || !sections.length) continue;
    old[0].before(...sections);
    // A field the new drawing lacks stays with the first section: nothing typed is lost.
    for (const section of old) {
      sections[0].querySelector(".form-fields").append(...section.querySelectorAll(".form-field"));
      section.remove();
    }
  }
  const [index, other] = [form, drawn].map((one) => one.querySelector(".form-index-list"));
  if (index && other) index.replaceChildren(...other.childNodes);
  const [notice, told] = [form, drawn].map((one) => one.querySelector(".form-outside"));
  if (notice) notice.remove();
  if (told) form.querySelector(".form-discard")?.before(told);
}

/** The address the form came from: its panel's, for a new record, or its block's. */
const addressOf = (form) => form.closest(".new-record-panel")?.dataset.url ?? form.closest(".card")?.dataset.fields;

async function redraw(form) {
  const select = choiceOf(form);
  const from = addressOf(form);
  if (!select || !from) return;
  const turn = {};
  asked.set(form, turn);
  const address = new URL(from, location.href);
  address.searchParams.set("modelo", select.value);
  let drawn;
  try {
    const response = await fetch(address, { credentials: "same-origin", headers: { Accept: "text/html" } });
    if (!response.ok) throw new Error(String(response.status));
    const holder = document.createElement("template");
    // Server-rendered by Askama, which escapes every value.
    holder.innerHTML = await response.text();
    drawn = holder.content.querySelector(".record-form");
  } catch {
    drawn = null;
  }
  // Another choice was made meanwhile: its answer draws the form.
  if (asked.get(form) !== turn) return;
  if (!drawn || !barOf(drawn)) {
    // The form stays as it was, and so does the choice.
    select.value = select.dataset.drawn;
    showAlert(form, barOf(form).dataset.failed);
    return;
  }
  const focused = document.activeElement === select;
  move(form, drawn);
  const bar = barOf(form);
  choiceOf(drawn).replaceWith(select);
  bar.replaceChildren(...barOf(drawn).childNodes);
  if (focused) select.focus();
  select.dataset.drawn = select.value;
  showAll(form, false);
  mark(form);
  if (bar.dataset.remember && !(await remember(bar.dataset.remember, select.value))) showAlert(form, bar.dataset.failed);
}

/** Keeps the choice for a stored record. Answers whether it was kept. */
async function remember(address, choice) {
  try {
    const response = await fetch(address, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": document.querySelector(".catalog")?.dataset.csrf ?? "" },
      body: JSON.stringify({ modelo: choice }),
    });
    return response.ok && !response.redirected;
  } catch {
    return false;
  }
}

/** Keeps for the record just created what its form was drawn by. */
export async function rememberCreated(form, instance) {
  const choice = choiceOf(form)?.value;
  // The record is there; without its choice it opens by its kind.
  if (instance && choice && choice !== "tipo") await remember(`/equipe/acervo/instancia/${encodeURIComponent(instance)}/modelo`, choice);
}

/** Readies a form that has just opened. */
export function startLens(form) {
  const select = choiceOf(form);
  if (select) select.dataset.drawn = select.value;
  tellOutside(form);
}

document.addEventListener("change", (event) => {
  if (event.target instanceof Element && event.target.matches(".form-lens-choice")) redraw(event.target.closest(".record-form"));
});

document.addEventListener("elzevir-shown", (event) => tellOutside(event.target));

document.addEventListener("input", (event) => {
  const form = event.target instanceof Element ? event.target.closest(".record-form") : null;
  if (form) tellOutside(form);
});

document.addEventListener("click", (event) => {
  const form = event.target instanceof Element ? event.target.closest(".record-form") : null;
  if (!form) return;
  const all = event.target.closest(".form-show-all");
  const told = event.target.closest(".form-outside-list button");
  if (all) showAll(form, !form.classList.contains("shows-all"));
  else if (told?.field) enter(told.field);
  // A row added or removed changes what is filled.
  queueMicrotask(() => tellOutside(form));
});
