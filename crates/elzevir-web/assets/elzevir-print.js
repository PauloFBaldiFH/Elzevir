// SPDX-License-Identifier: GPL-3.0-or-later
// The sheet form's live preview (docs/specs/catalog/labels.md, item 23). Without this
// script, "Update preview" posts the form and the server draws the preview again; with it,
// the same request is sent in the background after each change, and the server's answer
// gives the new drawing and warnings. When the unit or the page size changes, the lengths
// shown are replaced by the server's, written in the new unit, so the conversion rules stay
// in one place.

const form = document.querySelector("form[data-print-sheet]");

if (form) {
  const drawing = form.querySelector(".print-preview-drawing");
  const update = form.querySelector("button[name=action][value=preview]");
  if (update) update.hidden = true;
  form.classList.add("is-scripted");

  // The buttons are named "action", which hides form.action behind them.
  const target = new URL(form.getAttribute("action") ?? "", window.location.href);
  let timer = 0;
  let pending = null;

  const replaceWarnings = (fresh) => {
    for (const old of form.querySelectorAll(".print-warning")) old.remove();
    const buttons = form.querySelector(".print-form .currency-buttons");
    for (const warning of fresh.querySelectorAll(".print-warning")) {
      buttons.before(document.importNode(warning, true));
    }
  };

  const takeValues = (fresh) => {
    const typedIn = form.querySelector("input[name=typed_in]");
    const freshTypedIn = fresh.querySelector("input[name=typed_in]");
    if (typedIn && freshTypedIn) typedIn.value = freshTypedIn.value;
    for (const field of form.querySelectorAll("input[data-length]")) {
      const theirs = fresh.querySelector(`input[name="${field.name}"]`);
      if (theirs) field.value = theirs.value;
    }
  };

  const refresh = async (convert) => {
    pending?.abort();
    pending = new AbortController();
    const body = new URLSearchParams(new FormData(form));
    body.set("action", "preview");
    let response;
    try {
      response = await fetch(target, {
        method: "POST",
        body,
        signal: pending.signal,
        headers: { Accept: "text/html" },
      });
    } catch {
      // An aborted request was replaced by a newer one; a lost connection leaves the
      // preview as it was, and the form still saves.
      return;
    }
    if (!response.ok) return;
    const page = new DOMParser().parseFromString(await response.text(), "text/html");
    const fresh = page.querySelector("form[data-print-sheet]");
    if (!fresh) return;
    const freshDrawing = fresh.querySelector(".print-preview-drawing");
    if (freshDrawing) {
      const nodes = [...freshDrawing.childNodes].map((node) => document.importNode(node, true));
      drawing.replaceChildren(...nodes);
    }
    replaceWarnings(fresh);
    if (convert) takeValues(fresh);
    form.dataset.previewed = String(Number(form.dataset.previewed ?? 0) + 1);
  };

  form.addEventListener("input", (event) => {
    if (!(event.target instanceof HTMLInputElement)) return;
    window.clearTimeout(timer);
    timer = window.setTimeout(() => refresh(false), 300);
  });

  form.addEventListener("change", (event) => {
    if (!(event.target instanceof HTMLSelectElement)) return;
    window.clearTimeout(timer);
    const convert = event.target.name === "unit" || event.target.name === "page_size";
    refresh(convert);
  });
}
