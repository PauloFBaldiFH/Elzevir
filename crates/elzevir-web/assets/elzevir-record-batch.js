// SPDX-License-Identifier: GPL-3.0-or-later
// Changing one property in many records at once (docs/specs/catalog/record-batches.md, items
// 28 to 33): the value is typed in the fields of the record form, the server counts what would
// change, and the button sends the records with the versions it counted. The same page takes a
// template instead of a value, and saves the change previewed as one (items 43 and 44).
import { filled } from "/static/elzevir-catalog.js";

const form = document.querySelector("form.record-batch-values");
const answer = document.querySelector(".record-batch-answer");
const choice = document.querySelector("form.record-batch-what");

/** What the form asks, as the server reads it. */
function asked() {
  if (form.dataset.template) return { which: form.dataset.which, template: Number(form.dataset.template) };
  const body = { which: form.dataset.which, what: form.dataset.what, how: form.dataset.how };
  for (const side of form.querySelectorAll("[data-side]")) body[side.dataset.side] = filled(side);
  for (const input of form.querySelectorAll("[data-text]")) {
    body[input.dataset.text] = input.type === "checkbox" ? input.checked : input.value;
  }
  return body;
}

/** The body of the preview on the page; the button sends this one, not what was typed since. */
let previewed = null;
let leaving = false;

async function send(address, body) {
  const status = form.querySelector(".record-batch-status");
  const buttons = [...document.querySelectorAll(".record-batch button")];
  status.textContent = form.dataset.working;
  for (const button of buttons) button.disabled = true;
  try {
    const response = await fetch(address, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": form.dataset.csrf },
      body: JSON.stringify(body),
    });
    const type = response.headers.get("Content-Type") ?? "";
    if (type.startsWith("application/json")) {
      leaving = true;
      window.location.assign((await response.json()).url);
      return;
    }
    if (!type.startsWith("text/html")) throw new Error(String(response.status));
    answer.innerHTML = await response.text();
    status.textContent = "";
    answer.querySelector("h2")?.focus();
  } catch {
    status.textContent = form.dataset.failed;
  } finally {
    if (!leaving) for (const button of buttons) button.disabled = false;
  }
}

/** Saves the change previewed under a name, or in place of the template that has it. */
async function keep(box, body) {
  const said = box.querySelector(".record-template-answer");
  try {
    const response = await fetch("/equipe/acervo/registros/modelos", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", "X-Elzevir-Csrf": form.dataset.csrf },
      body: JSON.stringify(body),
    });
    if (!(response.headers.get("Content-Type") ?? "").startsWith("text/html")) throw new Error(String(response.status));
    said.innerHTML = await response.text();
    said.querySelector("button")?.focus();
  } catch {
    said.textContent = form.dataset.failed;
  }
}

if (form) {
  const before = JSON.stringify(asked());
  // The page comes with the button off: an Enter pressed before this script runs would leave
  // the page and lose what was typed.
  form.querySelector("button[type=submit]").disabled = false;
  form.querySelector("input:not([type=hidden]), select, textarea, button")?.focus();
  // The catalog's own script saves a record form: this one is only counted.
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    event.stopPropagation();
    previewed = asked();
    answer.textContent = "";
    void send("/equipe/acervo/registros/lote/previa", previewed);
  });
  answer.addEventListener("click", (event) => {
    const replace = event.target.closest(".record-template-replace");
    if (replace && previewed) {
      const replaces = { id: Number(replace.dataset.template), row_version: Number(replace.dataset.version) };
      void keep(replace.closest(".record-template"), { ...previewed, replaces });
      return;
    }
    const button = event.target.closest(".record-batch-do");
    if (!button || !previewed) return;
    void send("/equipe/acervo/registros/lote", { ...previewed, seen: JSON.parse(button.dataset.seen) });
  });
  answer.addEventListener("submit", (event) => {
    event.preventDefault();
    const box = event.target.closest(".record-template");
    if (box && previewed) void keep(box, { ...previewed, name: event.target.elements.name.value });
  });
  // A preview of what is no longer typed would mislead.
  form.addEventListener("input", () => {
    answer.textContent = "";
    previewed = null;
  });
  window.addEventListener("beforeunload", (event) => {
    if (!leaving && JSON.stringify(asked()) !== before) event.preventDefault();
  });
}

// Another property or action has other fields, which "Continue" brings: until then the ones
// on the page are of the choice before, and stay out of sight with their preview.
function choose() {
  const now = new FormData(choice);
  const what = now.get("what") === form.dataset.what;
  for (const actions of choice.querySelectorAll("fieldset")) actions.hidden = !what;
  form.hidden = !what || now.get("how") !== form.dataset.how;
  answer.hidden = form.hidden;
}
if (form && choice && !form.dataset.template) {
  choice.addEventListener("change", choose);
  choose();
}
