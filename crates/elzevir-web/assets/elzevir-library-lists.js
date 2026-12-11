// SPDX-License-Identifier: GPL-3.0-or-later
// Adding to the library's lists from the catalog (docs/specs/opac/lists.md, item 10): an
// Instance from its card, or every Instance of the selected families, joins an existing
// list or a new one. The dialog is read from the server each time, so it offers the
// lists as they are now.
import { selectedHeads } from "/static/elzevir-catalog.js";

const dialog = () => document.querySelector("dialog.library-list-dialog");

// What the dialog adds: the card's Instance or the selection.
let adding = null;

async function open(button) {
  const box = dialog();
  if (!box) return;
  const instance = button.dataset.instance;
  const heads = instance ? [] : selectedHeads();
  if (!instance && heads.length === 0) return;
  let response;
  try {
    response = await fetch("/equipe/listas/escolha", { credentials: "same-origin" });
  } catch {
    return;
  }
  if (!response.ok) return;
  box.innerHTML = await response.text();
  adding = instance ? { instance: Number(instance) } : { heads };
  const what = box.querySelector(".library-list-join-what");
  if (what) {
    what.textContent = (instance ? box.dataset.instance : box.dataset.selection) ?? "";
  }
  if (!box.open) box.showModal();
  box.querySelector("[autofocus]")?.focus();
}

function shown(message, url) {
  const status = dialog()?.querySelector(".library-list-join-status");
  if (!status) return;
  status.textContent = message;
  if (url) {
    const link = document.createElement("a");
    link.href = url;
    link.textContent = dialog()?.dataset.open ?? url;
    status.append(" ", link);
  }
}

async function apply() {
  const box = dialog();
  const form = box?.querySelector("form.library-list-join");
  if (!form || !adding) return;
  const choice = form.elements.namedItem("list")?.value ?? "new";
  const body = choice === "new"
    ? { ...adding, name: form.elements.namedItem("name")?.value ?? "" }
    : { ...adding, list: Number(choice) };
  const token = document.querySelector(".catalog")?.dataset.csrf ?? "";
  let response;
  try {
    response = await fetch("/equipe/listas/juntar", {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json", "x-elzevir-csrf": token },
      body: JSON.stringify(body),
    });
  } catch {
    shown(box.dataset.failed ?? "");
    return;
  }
  const answer = response.headers.get("content-type")?.includes("json")
    ? await response.json()
    : null;
  if (!answer) {
    shown(box.dataset.failed ?? "");
    return;
  }
  shown(answer.message ?? "", response.ok ? answer.url : null);
  if (response.ok && choice === "new") {
    // The new list joins the choices, so a second click adds to it and not to another.
    const select = form.elements.namedItem("list");
    const option = new Option(body.name.trim(), String(answer.url.split("/").pop()), true, true);
    select?.prepend(option);
    form.querySelector(".library-list-join-name")?.setAttribute("hidden", "");
  }
}

document.addEventListener("change", (event) => {
  const choice = event.target;
  if (!(choice instanceof HTMLSelectElement) || !choice.closest("form.library-list-join")) return;
  const name = choice.form?.querySelector(".library-list-join-name");
  if (name) name.hidden = choice.value !== "new";
});

// Enter in the name adds, as the button does; only "Close" closes the dialog.
document.addEventListener("submit", (event) => {
  const form = event.target;
  if (!(form instanceof HTMLFormElement) || !form.matches("form.library-list-join")) return;
  if (event.submitter?.value === "cancel") return;
  event.preventDefault();
  apply();
});

document.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : null;
  const opener = target?.closest("[data-action='library-list']");
  if (opener) {
    event.preventDefault();
    open(opener);
    return;
  }
  if (target?.closest(".library-list-join-apply")) apply();
});
