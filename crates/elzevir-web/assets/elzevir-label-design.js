// SPDX-License-Identifier: GPL-3.0-or-later
// The label design editor (docs/specs/catalog/labels.md, item 49). Without this script
// every button posts the form and the server answers with the change and a new preview,
// nothing saved. With it, the preview follows each change: 400 ms after the last one the
// form is posted to the server's preview in the background, and its drawing and warnings
// replace the old ones. "Move up", "Move down", "Remove" and "Add an element" act at once,
// `Alt+↑` and `Alt+↓` move the element that has the focus, and an element is dragged by its
// handle with the mouse or by touch (Pointer Events). After each change the fields are
// numbered again in order, so what the form posts is what the reader sees. No inline script
// or style: the CSP forbids them.
const PREVIEW_DELAY = 400;

const form = document.querySelector("form[data-label-design]");
const list = form?.querySelector(".label-element-list");
if (form && list instanceof HTMLOListElement) start(form, list);

function start(form, list) {
  const announcer = form.querySelector("#label-announce");
  const drawing = form.querySelector(".label-design-drawing");
  const preview = form.querySelector(".print-preview");
  const max = Number(list.dataset.max ?? "20");
  // The buttons are named "action", which hides form.action behind them.
  const target = new URL(form.getAttribute("action") ?? "", window.location.href);
  const update = form.querySelector("button[name=action][value=preview]");
  if (update) update.hidden = true;
  form.classList.add("is-scripted");

  const fill = (template, values) =>
    Object.entries(values).reduce((text, [name, value]) => text.replaceAll(`{${name}}`, String(value)), template ?? "");
  const elements = () => [...list.querySelectorAll(":scope > .label-element")];
  const legend = (index) => fill(list.dataset.legend, { number: index + 1 });
  const announce = (text) => {
    if (!announcer) return;
    // Emptying first makes screen readers speak the same sentence twice in a row.
    announcer.textContent = "";
    window.setTimeout(() => {
      announcer.textContent = text;
    }, 50);
  };

  let timer = 0;
  let pending = null;
  async function refresh() {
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
    const fresh = page.querySelector("form[data-label-design]");
    const freshDrawing = fresh?.querySelector(".label-design-drawing");
    if (!fresh || !freshDrawing || !drawing || !preview) return;
    drawing.replaceChildren(...[...freshDrawing.childNodes].map((node) => document.importNode(node, true)));
    for (const old of preview.querySelectorAll(".print-warning")) old.remove();
    for (const warning of fresh.querySelectorAll(".print-preview .print-warning")) {
      preview.append(document.importNode(warning, true));
    }
    form.dataset.previewed = String(Number(form.dataset.previewed ?? 0) + 1);
  }
  const changed = (delay = 0) => {
    window.clearTimeout(timer);
    timer = window.setTimeout(refresh, delay);
  };

  // Gives each element its place in the field names, its legend, its handle's name and
  // the move buttons that make sense where it is.
  function renumber() {
    const all = elements();
    all.forEach((element, index) => {
      for (const field of element.querySelectorAll("[name]")) {
        field.name = field.name.replace(/^element-\d+/, `element-${index}`);
      }
      for (const button of element.querySelectorAll("button[name=action]")) {
        button.value = button.value.replace(/-\d+$/, `-${index}`);
        if (button.value.startsWith("up-")) button.hidden = index === 0;
        if (button.value.startsWith("down-")) button.hidden = index === all.length - 1;
      }
      const title = element.querySelector("legend");
      if (title) title.textContent = legend(index);
      element.querySelector(".label-handle")?.setAttribute("aria-label", fill(list.dataset.drag, { element: legend(index) }));
    });
    const add = form.querySelector("button[name=action][value=add]");
    if (add) add.hidden = all.length >= max;
  }

  function announceMove(element) {
    const all = elements();
    const position = all.indexOf(element);
    announce(fill(list.dataset.moved, { element: legend(position), position: position + 1, count: all.length }));
  }

  // Moves `element` one place up or down; a move past an end does nothing.
  function move(element, step) {
    const all = elements();
    const index = all.indexOf(element);
    const to = index + step;
    if (to < 0 || to >= all.length) return;
    if (step < 0) all[to].before(element);
    else all[to].after(element);
    renumber();
    changed();
    announceMove(element);
  }

  function remove(element) {
    const all = elements();
    const index = all.indexOf(element);
    const name = legend(index);
    element.remove();
    renumber();
    changed();
    announce(fill(list.dataset.removed, { element: name }));
    const next = elements()[Math.min(index, elements().length - 1)];
    (next?.querySelector("select") ?? form.querySelector("button[name=action][value=add]"))?.focus();
  }

  // A new element copies the last one's fields, emptied: no part, regular, one line.
  function add() {
    const last = elements().at(-1);
    if (!last || elements().length >= max) return false;
    const copy = last.cloneNode(true);
    copy.removeAttribute("aria-invalid");
    for (const error of copy.querySelectorAll(".print-error")) error.remove();
    for (const select of copy.querySelectorAll("select")) {
      select.value = select.name.endsWith("-style") ? "regular" : "";
    }
    for (const input of copy.querySelectorAll("input")) {
      if (input.type === "checkbox") input.checked = false;
      else if (input.type === "hidden") continue;
      else input.value = input.name.endsWith("-lines") ? "1" : "";
    }
    last.after(copy);
    renumber();
    changed();
    announceMove(copy);
    copy.querySelector("select")?.focus();
    return true;
  }

  // Dragging by the handle: a line shows where the element lands.
  function drag(element, handle, down) {
    if (down.button !== 0) return;
    down.preventDefault();
    handle.setPointerCapture(down.pointerId);
    const line = document.createElement("li");
    line.className = "label-drop-line";
    line.setAttribute("aria-hidden", "true");
    element.classList.add("is-dragging");
    let before;
    const others = () => elements().filter((other) => other !== element);
    const track = (y) => {
      before = others().find((other) => {
        const box = other.getBoundingClientRect();
        return y < box.top + box.height / 2;
      }) ?? null;
      if (before) before.before(line);
      else list.append(line);
    };
    const moved = (event) => track(event.clientY);
    const finish = (event) => {
      handle.removeEventListener("pointermove", moved);
      handle.removeEventListener("pointerup", finish);
      handle.removeEventListener("pointercancel", finish);
      line.remove();
      element.classList.remove("is-dragging");
      if (event.type !== "pointerup" || before === undefined) return;
      const from = elements().indexOf(element);
      if (before) before.before(element);
      else list.append(element);
      if (elements().indexOf(element) === from) return;
      renumber();
      changed();
      announceMove(element);
      handle.focus();
    };
    handle.addEventListener("pointermove", moved);
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
  }

  // Each element gets a handle to drag it; `Alt+↑` and `Alt+↓` also work on the handle.
  function prepare(element) {
    if (element.querySelector(".label-handle")) return;
    const handle = document.createElement("button");
    handle.type = "button";
    handle.className = "label-handle";
    handle.textContent = "⠿";
    element.prepend(handle);
  }
  for (const element of elements()) prepare(element);
  renumber();

  form.addEventListener("click", (event) => {
    const button = event.target instanceof Element ? event.target.closest("button[name=action]") : null;
    if (!(button instanceof HTMLButtonElement)) return;
    const element = button.closest(".label-element");
    const [operation] = button.value.split("-");
    if (button.value === "add") {
      if (add()) event.preventDefault();
      return;
    }
    if (!element || !["up", "down", "remove"].includes(operation)) return;
    event.preventDefault();
    if (operation === "remove") {
      remove(element);
    } else {
      move(element, operation === "up" ? -1 : 1);
      // The button may be hidden at the new place: keep the focus on the element.
      (button.hidden ? element.querySelector(".label-handle") : button)?.focus();
    }
  });

  form.addEventListener("pointerdown", (event) => {
    const handle = event.target instanceof Element ? event.target.closest(".label-handle") : null;
    const element = handle?.closest(".label-element");
    if (handle && element) drag(element, handle, event);
  });

  form.addEventListener("keydown", (event) => {
    if (!event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    const element = target?.closest(".label-element");
    // Alt+↓ opens a select on some systems, so selects keep it.
    if (!element || target instanceof HTMLSelectElement) return;
    event.preventDefault();
    move(element, event.key === "ArrowUp" ? -1 : 1);
    target.focus();
  });

  form.addEventListener("input", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.type !== "checkbox") changed(PREVIEW_DELAY);
  });
  form.addEventListener("change", (event) => {
    if (event.target instanceof HTMLSelectElement || event.target instanceof HTMLInputElement) changed();
  });
}
