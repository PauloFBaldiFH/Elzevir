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
//
// On the preview each element of the first card gets a handle (item 52): dragged with the
// mouse, a finger or a pen, or moved by the arrow keys (Shift: ten steps), it writes the
// element's position fields in the design's unit, rounded to the unit's step and kept on
// the card, and the preview is drawn again. Selecting a handle selects its row and the
// other way round.
const PREVIEW_DELAY = 400;

// Micrometres in one unit, the step a handle moves by and the decimals the step needs.
const UNITS = {
  mm: { per: 1000, step: 0.1, decimals: 1 },
  cm: { per: 10000, step: 0.01, decimals: 2 },
  in: { per: 25400, step: 0.01, decimals: 2 },
  pt: { per: 25400 / 72, step: 0.5, decimals: 1 },
};
// The smallest handle, in pixels, so a thin element can still be grabbed.
const SMALLEST_HANDLE = 12;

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
    let text;
    try {
      const response = await fetch(target, {
        method: "POST",
        body,
        signal: pending.signal,
        headers: { Accept: "text/html" },
      });
      if (!response.ok) return null;
      // Reading the body is aborted too when a newer request replaces this one.
      text = await response.text();
    } catch {
      // An aborted request was replaced by a newer one; a lost connection leaves the
      // page as it was, and the form still saves.
      return null;
    }
    const page = new DOMParser().parseFromString(text, "text/html");
    return page.querySelector("form[data-card-design]");
  }

  // The drawing and the warnings of `fresh` take the place of the old ones.
  function show(fresh) {
    const freshDrawing = fresh.querySelector(".card-design-drawing");
    if (!freshDrawing || !drawing || !preview) return;
    // The handle that has the focus is drawn again with it.
    const refocus = activeHandle();
    drawing.replaceChildren(...[...freshDrawing.childNodes].map((node) => document.importNode(node, true)));
    for (const old of preview.querySelectorAll(".print-warning")) old.remove();
    for (const warning of fresh.querySelectorAll(".print-preview .print-warning")) {
      preview.append(document.importNode(warning, true));
    }
    place(refocus);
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
    // The handles stand for the elements in the preview's order: until the next preview
    // they would move the wrong rows.
    layer?.replaceChildren();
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
  // The handles over the preview's first card (item 52).
  const hint = form.querySelector("#card-drag-hint");
  let layer = null;
  let selected = -1;
  const unit = () => UNITS[form.querySelector("input[name=typed_in]")?.value ?? ""] ?? UNITS.mm;
  const numbers = (text) => (text ?? "").trim().split(/\s+/).map(Number);
  const field = (index, name) => form.querySelector(`input[name=element-${index}-${name}]`);
  const read = (input) => Number((input?.value ?? "").trim().replace(",", "."));
  const write = (value) => {
    const { decimals } = unit();
    const text = String(Number(value.toFixed(decimals)));
    return drawing?.dataset.separator === "," ? text.replace(".", ",") : text;
  };
  const rounded = (value) => Math.round(value / unit().step) * unit().step;
  const handles = () => (layer ? [...layer.querySelectorAll(".card-drag-handle")] : []);
  // The place of the handle that has the focus, or -1.
  const activeHandle = () => {
    const active = document.activeElement;
    return active instanceof HTMLElement && active.classList.contains("card-drag-handle") ? Number(active.dataset.index) : -1;
  };

  // Marks the element at `index` selected on the preview and in the form.
  function select(index) {
    selected = index;
    elements().forEach((element, at) => element.classList.toggle("is-selected", at === index));
    for (const handle of handles()) handle.classList.toggle("is-selected", Number(handle.dataset.index) === index);
  }

  // The handle's accessible name: its row's legend and, for a text, its first part.
  function handleName(element, index) {
    const part = element.querySelector("select[name$='-part-0']");
    const chosen = part instanceof HTMLSelectElement && part.value ? part.selectedOptions[0]?.textContent : "";
    return chosen ? fill(drawing?.dataset.name, { element: legend(element, index), part: chosen }) : legend(element, index);
  }

  // Puts a handle over each element of the first card, from the data the preview carries.
  function place(refocus = activeHandle()) {
    const data = drawing?.querySelector(".card-drag-data");
    const svg = drawing?.querySelector("svg");
    layer?.remove();
    layer = null;
    if (!data || !svg || !drawing) return;
    const [pageWidth, pageHeight] = numbers(data.dataset.page);
    const [cardLeft, cardTop, cardWidth, cardHeight] = numbers(data.dataset.card);
    const boxes = (data.dataset.elements ?? "").split(";").filter(Boolean).map(numbers);
    const rows = elements();
    if (!pageWidth || !pageHeight || boxes.length !== rows.length) return;
    const frame = drawing.getBoundingClientRect();
    const drawn = svg.getBoundingClientRect();
    // The page keeps its proportions inside the drawing's box.
    const scale = Math.min(drawn.width / pageWidth, drawn.height / pageHeight);
    const left = drawn.left - frame.left + (drawn.width - pageWidth * scale) / 2 + cardLeft * scale;
    const top = drawn.top - frame.top + (drawn.height - pageHeight * scale) / 2 + cardTop * scale;
    layer = document.createElement("div");
    layer.className = "card-drag-layer";
    layer.dataset.scale = String(scale);
    layer.dataset.card = `${cardWidth} ${cardHeight}`;
    Object.assign(layer.style, {
      left: `${left}px`,
      top: `${top}px`,
      width: `${cardWidth * scale}px`,
      height: `${cardHeight * scale}px`,
    });
    boxes.forEach(([x, y, width, height], index) => {
      const handle = document.createElement("button");
      handle.type = "button";
      handle.className = "card-drag-handle";
      handle.dataset.index = String(index);
      handle.setAttribute("aria-label", handleName(rows[index], index));
      Object.assign(handle.style, {
        left: `${x * scale}px`,
        top: `${y * scale}px`,
        width: `${Math.max(width * scale, SMALLEST_HANDLE)}px`,
        height: `${Math.max(height * scale, SMALLEST_HANDLE)}px`,
      });
      layer.append(handle);
    });
    drawing.append(layer);
    if (hint) hint.hidden = false;
    select(selected);
    const again = handles()[refocus];
    if (again) {
      again.focus();
      showAt(again, where(refocus));
    }
  }

  // Moves the element at `index` to `across` and `down`, in the unit, rounded to its step
  // and kept on the card; answers the text that says where it now stands.
  function moveTo(index, across, down) {
    const [cardWidth, cardHeight] = numbers(layer?.dataset.card).map((micrometres) => micrometres / unit().per);
    // The last whole step on the card: the corner may reach its edge, never pass it.
    const last = (most) => Math.floor(most / unit().step + 1e-9) * unit().step;
    const kept = (value, most) => Math.min(Math.max(rounded(value), 0), last(most));
    const acrossField = field(index, "across");
    const downField = field(index, "down");
    if (!acrossField || !downField) return "";
    acrossField.value = write(kept(across, cardWidth));
    downField.value = write(kept(down, cardHeight));
    return where(index);
  }

  // Where the element at `index` stands, as its fields say.
  const where = (index) => fill(drawing?.dataset.at, { across: field(index, "across")?.value ?? "", down: field(index, "down")?.value ?? "" });

  // Shows `text` next to `handle` while it moves.
  function showAt(handle, text) {
    let at = handle.querySelector(".card-drag-at");
    if (!at) {
      at = document.createElement("span");
      at.className = "card-drag-at";
      at.setAttribute("aria-hidden", "true");
      handle.append(at);
    }
    at.textContent = text;
  }

  // Dragging a handle: the handle follows the pointer by whole steps, the fields follow
  // the handle, and dropping it draws the preview again.
  function dragHandle(handle, down) {
    if (down.button !== 0 || !layer) return;
    down.preventDefault();
    const index = Number(handle.dataset.index);
    const across = read(field(index, "across"));
    const downValue = read(field(index, "down"));
    if (!Number.isFinite(across) || !Number.isFinite(downValue)) return;
    handle.setPointerCapture(down.pointerId);
    handle.focus();
    select(index);
    const scale = Number(layer.dataset.scale);
    const [startLeft, startTop] = [handle.offsetLeft, handle.offsetTop];
    handle.classList.add("is-dragging");
    let moved = false;
    const follow = (event) => {
      const perPixel = unit().per * scale;
      const text = moveTo(index, across + (event.clientX - down.clientX) / perPixel, downValue + (event.clientY - down.clientY) / perPixel);
      const [nowAcross, nowDown] = [read(field(index, "across")), read(field(index, "down"))];
      handle.style.left = `${startLeft + (nowAcross - across) * perPixel}px`;
      handle.style.top = `${startTop + (nowDown - downValue) * perPixel}px`;
      showAt(handle, text);
      moved = true;
    };
    const finish = () => {
      handle.removeEventListener("pointermove", follow);
      handle.removeEventListener("pointerup", finish);
      handle.removeEventListener("pointercancel", finish);
      handle.classList.remove("is-dragging");
      if (moved) changed();
    };
    handle.addEventListener("pointermove", follow);
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
  }

  const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  function nudge(handle, event) {
    const arrow = ARROWS[event.key];
    if (!arrow || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const index = Number(handle.dataset.index);
    const across = read(field(index, "across"));
    const downValue = read(field(index, "down"));
    if (!Number.isFinite(across) || !Number.isFinite(downValue)) return;
    const steps = (event.shiftKey ? 10 : 1) * unit().step;
    const text = moveTo(index, across + arrow[0] * steps, downValue + arrow[1] * steps);
    const perPixel = unit().per * Number(layer?.dataset.scale ?? 0);
    handle.style.left = `${handle.offsetLeft + (read(field(index, "across")) - across) * perPixel}px`;
    handle.style.top = `${handle.offsetTop + (read(field(index, "down")) - downValue) * perPixel}px`;
    showAt(handle, text);
    announce(text);
    changed(PREVIEW_DELAY);
  }

  if (drawing) {
    drawing.addEventListener("pointerdown", (event) => {
      const handle = event.target instanceof Element ? event.target.closest(".card-drag-handle") : null;
      if (handle instanceof HTMLElement) dragHandle(handle, event);
    });
    drawing.addEventListener("keydown", (event) => {
      const handle = event.target instanceof Element ? event.target.closest(".card-drag-handle") : null;
      if (handle instanceof HTMLElement) nudge(handle, event);
    });
    drawing.addEventListener("focusin", (event) => {
      const handle = event.target instanceof Element ? event.target.closest(".card-drag-handle") : null;
      if (handle instanceof HTMLElement) select(Number(handle.dataset.index));
    });
    new ResizeObserver(() => place()).observe(drawing);
  }
  list.addEventListener("focusin", (event) => {
    const element = event.target instanceof Element ? event.target.closest(".card-element") : null;
    if (element) select(elements().indexOf(element));
  });

  for (const element of elements()) prepare(element);
  renumber();
  place();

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
