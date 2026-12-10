// SPDX-License-Identifier: GPL-3.0-or-later
// The catalog card and reference dialog (docs/specs/catalog/catalog-card.md, items 1 to
// 3, 14 and 17): opened from the record toolbar for the Instance in focus, or from an
// Instance's Export menu for that Instance.
import { focusedInstance } from "/static/elzevir-catalog.js";

const dialog = () => document.querySelector("dialog.card-dialog");

async function openCard(instance) {
  const box = dialog();
  if (!box || !instance) return;
  let response;
  try {
    response = await fetch(`/equipe/acervo/instancia/${encodeURIComponent(instance)}/ficha`, {
      credentials: "same-origin",
    });
  } catch {
    return;
  }
  if (!response.ok) return;
  box.innerHTML = await response.text();
  if (!box.open) box.showModal();
  box.querySelector("[autofocus]")?.focus();
}

// The reference goes out as formatted text too, so that its title stays bold in a word
// processor; plain text for the rest.
async function copy(button) {
  const text = button.dataset.text ?? "";
  const status = dialog()?.querySelector(".card-copied");
  try {
    const source = button.closest(".card-part")?.querySelector(".card-reference");
    if (button.dataset.html && source && window.ClipboardItem) {
      await navigator.clipboard.write([
        new ClipboardItem({
          "text/html": new Blob([source.innerHTML], { type: "text/html" }),
          "text/plain": new Blob([text], { type: "text/plain" }),
        }),
      ]);
    } else {
      await navigator.clipboard.writeText(text);
    }
  } catch {
    return;
  }
  if (status) status.textContent = status.dataset.copied ?? "";
}

document.addEventListener("click", (event) => {
  const action = event.target instanceof Element ? event.target.closest("[data-action]") : null;
  if (!action) return;
  switch (action.dataset.action) {
    case "card-dialog": {
      event.preventDefault();
      // An Export menu closes once its choice is made.
      action.closest("details.export-menu")?.removeAttribute("open");
      openCard(action.dataset.instance ?? focusedInstance(action));
      break;
    }
    case "card-copy":
      copy(action);
      break;
    case "card-close":
      dialog()?.close();
      break;
    default:
  }
});
