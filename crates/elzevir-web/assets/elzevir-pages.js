// SPDX-License-Identifier: GPL-3.0-or-later
// The page editor's blocks (docs/specs/interface/page-builder.md, items 20, 21 and 25).
// Without this script the form works alone: every button posts and the server moves the
// blocks. With it, a block is a row that opens one at a time; "Move up", "Move down",
// "Duplicate" and "Remove" act at once, `Alt+↑` and `Alt+↓` move the focused block, and
// a block is dragged by its handle with the mouse or by touch (Pointer Events). After each
// change the fields are numbered again in page order, so what the form posts is what the
// reader sees, and the server's buttons (such as "Add block") keep working.
// No inline script or style: the CSP forbids them.
const UNDO_TIME = 10_000;
const EDGE = 64;
const SUMMARY_LENGTH = 60;

const editor = document.querySelector(".pb-editor");
if (editor instanceof HTMLFieldSetElement) start(editor);

function start(editor) {
  const form = editor.closest("form");
  const announcer = editor.querySelector("#pb-announce");
  const max = Number(editor.dataset.max ?? "40");
  let dirty = false;
  let sending = false;

  const fill = (template, values) =>
    Object.entries(values).reduce((text, [name, value]) => text.replaceAll(`{${name}}`, String(value)), template ?? "");
  const blocks = () => [...editor.querySelectorAll(":scope > .pb-edit-block")];
  const gapAfter = (block) => block.nextElementSibling?.classList.contains("pb-add") ? block.nextElementSibling : null;
  const announce = (text) => {
    if (!announcer) return;
    // A new text node makes screen readers speak the same sentence twice in a row.
    announcer.textContent = "";
    window.setTimeout(() => {
      announcer.textContent = text;
    }, 50);
  };
  const changed = () => {
    dirty = true;
  };

  // A block's heading becomes the button that opens it.
  function prepare(block) {
    const heading = block.querySelector(".pb-edit-title");
    const body = block.querySelector(".pb-edit-body");
    if (!heading || !body) return;
    let toggle = heading.querySelector(".pb-edit-toggle");
    if (!toggle) {
      toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "pb-edit-toggle";
      toggle.textContent = heading.textContent;
      heading.replaceChildren(toggle);
    }
    toggle.setAttribute("aria-controls", body.id);
    const handle = block.querySelector(".pb-handle");
    if (handle instanceof HTMLButtonElement) handle.hidden = false;
    const summary = block.querySelector(".pb-edit-summary");
    if (summary instanceof HTMLElement) summary.hidden = false;
    summarize(block);
  }

  // The start of the block's first text, shown while it is closed.
  function summarize(block) {
    const summary = block.querySelector(".pb-edit-summary");
    if (!summary) return;
    const fields = block.querySelectorAll(".pb-edit-body input[type=text], .pb-edit-body textarea");
    const text = [...fields].map((field) => field.value.trim()).find((value) => value) ?? "";
    const line = text.replace(/\s+/g, " ");
    summary.textContent = line.length > SUMMARY_LENGTH ? `${line.slice(0, SUMMARY_LENGTH)}…` : line;
  }

  function setOpen(block, open) {
    block.classList.toggle("is-closed", !open);
    block.querySelector(".pb-edit-toggle")?.setAttribute("aria-expanded", String(open));
  }

  // One block is open at a time; what was typed in the others stays in their fields.
  function open(block) {
    for (const other of blocks()) setOpen(other, other === block);
  }

  // Numbers every block's fields, buttons and labels by its place, and every "Add block"
  // gap by the blocks before it. A first pass gives temporary names, so two blocks never
  // share a name midway.
  function renumber() {
    const list = blocks();
    list.forEach((block, index) => rename(block, block.dataset.number, `n${index + 1}`));
    list.forEach((block, index) => rename(block, `n${index + 1}`, String(index + 1)));
    editor.querySelectorAll(":scope > .pb-add").forEach((gap, index) => {
      const select = gap.querySelector("select");
      if (select) {
        select.id = `add-type-${index}`;
        select.name = `add-type-${index}`;
      }
      gap.querySelector("label")?.setAttribute("for", `add-type-${index}`);
      const button = gap.querySelector("button[name=op]");
      if (button instanceof HTMLButtonElement) button.value = `add-${index}`;
    });
  }

  const NAMED = ["id", "name", "for", "aria-labelledby", "aria-describedby", "aria-controls", "data-target"];
  const OPERATIONS = /^(up|down|duplicate|remove)-.*$/;

  function rename(block, from, to) {
    const before = `block-${from}-`;
    const after = `block-${to}-`;
    for (const element of [block, ...block.querySelectorAll("*")]) {
      for (const attribute of NAMED) {
        const value = element.getAttribute(attribute);
        if (value?.includes(before)) element.setAttribute(attribute, value.replaceAll(before, after));
      }
      if (element instanceof HTMLButtonElement && element.name === "op") {
        element.value = element.value.replace(OPERATIONS, `$1-${to}`);
      }
    }
    block.dataset.number = to;
    if (!/^\d+$/.test(to)) return;
    const label = fill(editor.dataset.label, { number: to, type: block.dataset.typeName });
    const toggle = block.querySelector(".pb-edit-toggle");
    if (toggle) toggle.textContent = label;
    block.querySelectorAll(".pb-edit-actions .visually-hidden").forEach((hidden) => {
      hidden.textContent = `: ${label}`;
    });
    block.querySelector(".pb-handle")?.setAttribute("aria-label", fill(editor.dataset.drag, { block: label }));
  }

  function announceMove(block) {
    const list = blocks();
    announce(
      fill(editor.dataset.moved, {
        type: block.dataset.typeName,
        position: list.indexOf(block) + 1,
        count: list.length,
      }),
    );
  }

  // Puts `block` and its "Add block" gap before `target`, or after the last gap.
  function place(block, target) {
    const gap = gapAfter(block);
    const moving = gap ? [block, gap] : [block];
    if (target) {
      target.before(...moving);
    } else {
      const last = editor.querySelector(":scope > .pb-add:last-of-type") ?? blocks().at(-1);
      last?.after(...moving);
    }
  }

  // Moves `block` one place up or down; a move past an end does nothing and says nothing.
  function move(block, step) {
    const list = blocks();
    const index = list.indexOf(block);
    const to = index + step;
    if (to < 0 || to >= list.length) return false;
    place(block, step < 0 ? list[to] : list[to + 1] ?? null);
    renumber();
    changed();
    announceMove(block);
    return true;
  }

  function duplicate(block) {
    if (blocks().length >= max) {
      announce(editor.dataset.full ?? "");
      return;
    }
    const copy = block.cloneNode(true);
    const gap = gapAfter(block);
    const gapCopy = gap?.cloneNode(true);
    (gap ?? block).after(...(gapCopy ? [copy, gapCopy] : [copy]));
    renumber();
    prepare(copy);
    open(copy);
    changed();
    copy.querySelector(".pb-edit-toggle")?.focus();
    announceMove(copy);
  }

  // Takes the block away at once and offers "Undo" for ten seconds in its place.
  function remove(block) {
    const gap = gapAfter(block);
    const note = document.createElement("p");
    note.className = "pb-undo";
    note.setAttribute("role", "status");
    const text = document.createElement("span");
    text.textContent = fill(editor.dataset.removed, { type: block.dataset.typeName });
    const undo = document.createElement("button");
    undo.type = "button";
    undo.className = "note-mini";
    undo.textContent = editor.dataset.undo ?? "";
    note.append(text, " ", undo);
    block.before(note);
    block.remove();
    gap?.remove();
    renumber();
    changed();
    const timer = window.setTimeout(() => note.remove(), UNDO_TIME);
    undo.addEventListener("click", () => {
      window.clearTimeout(timer);
      note.after(...(gap ? [block, gap] : [block]));
      note.remove();
      renumber();
      open(block);
      block.querySelector(".pb-edit-toggle")?.focus();
      announceMove(block);
    });
    undo.focus();
  }

  // Dragging by the handle: a line shows where the block lands, and the page scrolls
  // near the window's edges.
  function drag(block, handle, down) {
    if (down.button !== 0) return;
    down.preventDefault();
    handle.setPointerCapture(down.pointerId);
    const line = document.createElement("div");
    line.className = "pb-drop-line";
    block.classList.add("is-dragging");
    let target;
    let lastY = down.clientY;
    let scrolling = 0;
    const others = () => blocks().filter((other) => other !== block);
    const track = (y) => {
      lastY = y;
      target = others().find((other) => {
        const box = other.getBoundingClientRect();
        return y < box.top + box.height / 2;
      }) ?? null;
      if (target) target.before(line);
      else (editor.querySelector(":scope > .pb-add:last-of-type") ?? others().at(-1))?.after(line);
    };
    const scroll = () => {
      const step = lastY < EDGE ? -12 : lastY > window.innerHeight - EDGE ? 12 : 0;
      if (step) {
        window.scrollBy(0, step);
        track(lastY);
      }
      scrolling = window.requestAnimationFrame(scroll);
    };
    scrolling = window.requestAnimationFrame(scroll);
    const moved = (event) => track(event.clientY);
    const finish = (event) => {
      handle.removeEventListener("pointermove", moved);
      handle.removeEventListener("pointerup", finish);
      handle.removeEventListener("pointercancel", finish);
      window.cancelAnimationFrame(scrolling);
      line.remove();
      block.classList.remove("is-dragging");
      if (event.type !== "pointerup" || target === undefined) return;
      const list = blocks();
      const before = list.indexOf(block);
      place(block, target);
      if (blocks().indexOf(block) === before) return;
      renumber();
      changed();
      announceMove(block);
    };
    handle.addEventListener("pointermove", moved);
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
  }

  editor.addEventListener("click", (event) => {
    const target = event.target instanceof Element ? event.target : null;
    const toggle = target?.closest(".pb-edit-toggle");
    const block = target?.closest(".pb-edit-block");
    if (toggle && block) {
      if (block.classList.contains("is-closed")) open(block);
      else setOpen(block, false);
      return;
    }
    const button = target?.closest("button[name=op]");
    if (!(button instanceof HTMLButtonElement) || !block) return;
    const [operation] = button.value.split("-");
    if (!["up", "down", "duplicate", "remove"].includes(operation)) return;
    event.preventDefault();
    button.closest("details")?.removeAttribute("open");
    if (operation === "up" || operation === "down") {
      move(block, operation === "up" ? -1 : 1);
      button.focus();
    } else if (operation === "duplicate") {
      duplicate(block);
    } else {
      remove(block);
    }
  });

  editor.addEventListener("pointerdown", (event) => {
    const handle = event.target instanceof Element ? event.target.closest(".pb-handle") : null;
    const block = handle?.closest(".pb-edit-block");
    if (handle && block) drag(block, handle, event);
  });

  editor.addEventListener("keydown", (event) => {
    const target = event.target instanceof Element ? event.target : null;
    const block = target?.closest(".pb-edit-block");
    if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      if (!block || !target?.closest(".pb-edit-head")) return;
      event.preventDefault();
      move(block, event.key === "ArrowUp" ? -1 : 1);
      if (target instanceof HTMLElement) target.focus();
      return;
    }
    if (event.key !== "Escape") return;
    // Esc closes an open menu first, then the open block (item 25); the staff pages'
    // own Esc does not run.
    const menu = editor.querySelector("details.pb-more[open]");
    if (menu) {
      menu.removeAttribute("open");
      menu.querySelector("summary")?.focus();
    } else if (block && !block.classList.contains("is-closed")) {
      setOpen(block, false);
      block.querySelector(".pb-edit-toggle")?.focus();
    } else {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  });

  // One "More" menu is open at a time.
  editor.addEventListener("toggle", (event) => {
    const menu = event.target;
    if (!(menu instanceof HTMLDetailsElement) || !menu.open) return;
    editor.querySelectorAll("details.pb-more[open]").forEach((other) => {
      if (other !== menu) other.removeAttribute("open");
    });
  }, true);

  editor.addEventListener("input", (event) => {
    const block = event.target instanceof Element ? event.target.closest(".pb-edit-block") : null;
    if (block) summarize(block);
  });

  // A form with changes not saved asks before the page is left (item 25).
  form?.addEventListener("input", changed);
  form?.addEventListener("change", changed);
  form?.addEventListener("submit", () => {
    sending = true;
  });
  window.addEventListener("beforeunload", (event) => {
    if (!dirty || sending) return;
    event.preventDefault();
    // Older browsers show the prompt only when a value is returned.
    event.returnValue = "";
  });

  for (const block of blocks()) prepare(block);
  const first = Number(editor.dataset.open ?? "1");
  open(blocks()[first - 1] ?? blocks()[0]);
  editor.classList.add("is-scripted");
}
