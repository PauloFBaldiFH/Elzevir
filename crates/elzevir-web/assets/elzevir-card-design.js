// SPDX-License-Identifier: GPL-3.0-or-later
// The card design editor (docs/specs/circulation/patron-cards.md, item 26). Without this
// script every button posts the form and the server answers with the change and a new
// preview, nothing saved. With it, the preview follows each change: 400 ms after the last
// one the form is posted to the server's preview in the background, and its drawing and
// warnings replace the old ones. "Move up", "Move down" and "Remove" act at once, `Alt+↑`
// and `Alt+↓` move the element that has the focus, and an element is dragged by its handle
// with the mouse or by touch (Pointer Events). Adding an element and changing the unit ask
// the server for the new list, so a new element starts with the server's settings and the
// lengths shown are converted by the same rule as without script. After each change the
// fields are numbered again in order, so what the form posts is what the reader sees. No
// inline script or style: the CSP forbids them.
const PREVIEW_DELAY = 400;

const form = document.querySelector("form[data-card-design]");
const list = form?.querySelector(".card-element-list");
if (form && list instanceof HTMLOListElement) start(form, list);

function start(form, list) {
  const announcer = form.querySelector("#card-announce");
  const drawing = form.querySelector(".card-design-drawing");
  const preview = form.querySelector(".print-preview");
  // The buttons are named "action", which hides form.action behind them.
  const target = new URL(form.getAttribute("action") ?? "", window.location.href);
  const update = form.querySelector("button[name=action][value=preview]");
  if (update) update.hidden = true;
  form.classList.add("is-scripted");

  const fill = (template, values) =>
    Object.entries(values).reduce((text, [name, value]) => text.replaceAll(`{${name}}`, String(value)), template ?? "");
  const elements = () => [...list.querySelectorAll(":scope > .card-element")];
  const legend = (element, index) => fill(list.dataset.legend, { number: index + 1, kind: element.dataset.kind ?? "" });
  const announce = (text) => {
    if (!announcer) return;
    // Emptying first makes screen readers speak the same sentence twice in a row.
    announcer.textContent = "";
    window.setTimeout(() => {
      announcer.textContent = text;
    }, 50);
  };

  // Posts the form with `action` in the background and answers the page it gets back,
  // or null when a newer request replaced it or the connection failed.
  let pending = null;
  async function ask(action) {
    pending?.abort();
    pending = new AbortController();
    const body = new URLSearchParams(new FormData(form));
    body.set("action", action);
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
      // page as it was, and the form still saves.
      return null;
    }
    if (!response.ok) return null;
    const page = new DOMParser().parseFromString(await response.text(), "text/html");
    return page.querySelector("form[data-card-design]");
  }

  // The drawing and the warnings of `fresh` take the place of the old ones.
  function show(fresh) {
    const freshDrawing = fresh.querySelector(".card-design-drawing");
    if (!freshDrawing || !drawing || !preview) return;
    drawing.replaceChildren(...[...freshDrawing.childNodes].map((node) => document.importNode(node, true)));
    for (const old of preview.querySelectorAll(".print-warning")) old.remove();
    for (const warning of fresh.querySelectorAll(".print-preview .print-warning")) {
      preview.append(document.importNode(warning, true));
    }
    form.dataset.previewed = String(Number(form.dataset.previewed ?? 0) + 1);
  }

  async function refresh() {
    const fresh = await ask("preview");
    if (fresh) show(fresh);
  }

  // The elements, the add buttons and the unit the lengths are written in come from
  // `fresh`, as the server answered a button or a change of unit.
  function replaceList(fresh) {
    const freshList = fresh.querySelector(".card-element-list");
    const freshAdds = fresh.querySelector(".card-element-adds");
    const adds = form.querySelector(".card-element-adds");
    if (!freshList) return false;
    list.replaceChildren(...[...freshList.childNodes].map((node) => document.importNode(node, true)));
    if (adds && freshAdds) adds.replaceChildren(...[...freshAdds.childNodes].map((node) => document.importNode(node, true)));
    const typedIn = form.querySelector("input[name=typed_in]");
    const freshTypedIn = fresh.querySelector("input[name=typed_in]");
    if (typedIn instanceof HTMLInputElement && freshTypedIn instanceof HTMLInputElement) typedIn.value = freshTypedIn.value;
    for (const element of elements()) prepare(element);
    renumber();
    show(fresh);
    return true;
  }

  let timer = 0;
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
      if (title) title.textContent = legend(element, index);
      element.querySelector(".label-handle")?.setAttribute("aria-label", fill(list.dataset.drag, { element: legend(element, index) }));
    });
  }

  function announceMove(element) {
    const all = elements();
    const position = all.indexOf(element);
    announce(fill(list.dataset.moved, { element: legend(element, position), position: position + 1, count: all.length }));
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

  // Removing asks the server for the add buttons, since a kind may be addable again.
  async function remove(element, button) {
    const all = elements();
    const index = all.indexOf(element);
    const name = legend(element, index);
    const fresh = await ask(button.value);
    if (!fresh || !replaceList(fresh)) return;
    announce(fill(list.dataset.removed, { element: name }));
    const next = elements()[Math.min(index, elements().length - 1)];
    (next?.querySelector("input:not([type=hidden]), select") ?? form.querySelector(".card-element-adds button"))?.focus();
  }

  async function add(button) {
    const fresh = await ask(button.value);
    if (!fresh || !replaceList(fresh)) return;
    const added = elements().at(-1);
    if (!added) return;
    announceMove(added);
    added.querySelector("select, input:not([type=hidden])")?.focus();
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
    const [operation] = button.value.split("-");
    if (operation === "add") {
      event.preventDefault();
      add(button);
      return;
    }
    const element = button.closest(".card-element");
    if (!element || !["up", "down", "remove"].includes(operation)) return;
    event.preventDefault();
    if (operation === "remove") {
      remove(element, button);
    } else {
      move(element, operation === "up" ? -1 : 1);
      // The button may be hidden at the new place: keep the focus on the element.
      (button.hidden ? element.querySelector(".label-handle") : button)?.focus();
    }
  });

  form.addEventListener("pointerdown", (event) => {
    const handle = event.target instanceof Element ? event.target.closest(".label-handle") : null;
    const element = handle?.closest(".card-element");
    if (handle && element) drag(element, handle, event);
  });

  form.addEventListener("keydown", (event) => {
    if (!event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    const element = target?.closest(".card-element");
    // Alt+↓ opens a select on some systems, so selects keep it.
    if (!element || target instanceof HTMLSelectElement) return;
    event.preventDefault();
    move(element, event.key === "ArrowUp" ? -1 : 1);
    target.focus();
  });

  form.addEventListener("input", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.type !== "checkbox") changed(PREVIEW_DELAY);
  });
  form.addEventListener("change", async (event) => {
    const field = event.target;
    if (field instanceof HTMLSelectElement && field.name === "unit") {
      // The server writes every length again in the new unit, as without script.
      window.clearTimeout(timer);
      const fresh = await ask("preview");
      if (fresh) replaceList(fresh);
      return;
    }
    if (field instanceof HTMLSelectElement || field instanceof HTMLInputElement) changed();
  });
}
