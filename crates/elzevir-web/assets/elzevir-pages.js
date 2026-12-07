// SPDX-License-Identifier: GPL-3.0-or-later
// The page editor's blocks (docs/specs/interface/page-builder.md, items 19 to 22, 24
// and 25).
// Without this script the form works alone: every button posts and the server moves the
// blocks. With it, a block is a row that opens one at a time; "Move up", "Move down",
// "Duplicate" and "Remove" act at once, `Alt+↑` and `Alt+↓` move the focused block, and
// a block is dragged by its handle with the mouse or by touch (Pointer Events). "Add block"
// opens a menu of the types and copies an empty block the server drew, numbered 0. After each
// change the fields are numbered again in page order, so what the form posts is what the
// reader sees, and the server's buttons (such as "Add block") keep working.
// The live preview is a frame with the reader's styles; 400 ms after the last change the
// form is posted to the server's preview and its answer fills the frame, so the frame
// keeps its scroll position. No inline script or style: the CSP forbids them.
const UNDO_TIME = 10_000;
const PREVIEW_DELAY = 400;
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
  const refresh = livePreview(form);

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
    refresh();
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

  // Each "Add block" gap gets the menu of types; its no-script controls are hidden by CSS.
  const menuTemplate = document.getElementById("pb-add-menu");
  function addMenu(gap) {
    if (gap.querySelector(".pb-add-menu") || !(menuTemplate instanceof HTMLTemplateElement)) return;
    gap.append(menuTemplate.content.cloneNode(true));
  }

  // Puts an empty block of `kind` after `gap`, with a gap of its own, opens it and puts
  // the focus in its first field (item 22).
  function add(gap, kind) {
    const list = blocks();
    if (list.length >= max) {
      announce(editor.dataset.full ?? "");
      return;
    }
    const source = editor.querySelector(`template.pb-new[data-kind="${CSS.escape(kind)}"]`);
    const block = source instanceof HTMLTemplateElement ? source.content.firstElementChild?.cloneNode(true) : null;
    if (!(block instanceof HTMLElement)) return;
    const newGap = gap.cloneNode(true);
    newGap.querySelector("details")?.removeAttribute("open");
    gap.after(block, newGap);
    block.querySelectorAll("[data-image-upload][hidden]").forEach((box) => {
      box.hidden = false;
    });
    // The copy's heading becomes its button first, so numbering names it by its place.
    prepare(block);
    renumber();
    open(block);
    changed();
    const placed = blocks();
    announce(
      fill(editor.dataset.added, {
        type: block.dataset.typeName,
        position: placed.indexOf(block) + 1,
        count: placed.length,
      }),
    );
    const field = block.querySelector(
      ".pb-edit-body input:not([type=hidden]):not([type=file]):not([type=checkbox]), .pb-edit-body textarea, .pb-edit-body select",
    );
    if (field instanceof HTMLElement) field.focus();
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
      changed();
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
    const choice = target?.closest("[data-pb-add]");
    const gap = choice?.closest(".pb-add");
    if (choice instanceof HTMLElement && gap instanceof HTMLElement) {
      gap.querySelector("details")?.removeAttribute("open");
      add(gap, choice.dataset.pbAdd ?? "");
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
    const menu = editor.querySelector("details.pb-more[open], details.pb-add-menu[open]");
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

  // One menu ("More" or "Add block") is open at a time.
  editor.addEventListener("toggle", (event) => {
    const menu = event.target;
    if (!(menu instanceof HTMLDetailsElement) || !menu.open) return;
    editor.querySelectorAll("details.pb-more[open], details.pb-add-menu[open]").forEach((other) => {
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

  editor.querySelectorAll(":scope > .pb-add").forEach(addMenu);
  for (const block of blocks()) prepare(block);
  const first = Number(editor.dataset.open ?? "1");
  open(blocks()[first - 1] ?? blocks()[0]);
  editor.classList.add("is-scripted");
}

// The live preview (item 24): returns the function that asks for a new drawing.
function livePreview(form) {
  const pane = document.getElementById("pb-preview");
  const frame = pane?.querySelector("iframe.pb-preview-frame");
  const page = form?.closest(".content-form");
  if (!(form instanceof HTMLFormElement) || !pane || !(frame instanceof HTMLIFrameElement) || !page) return () => {};
  const status = pane.querySelector(".pb-preview-status");
  const url = frame.dataset.previewUrl ?? "";
  const stale = pane.dataset.stale ?? "";
  const root = document.documentElement;
  // The preview starts in the staff page's theme, and changing it changes only the frame.
  let theme = root.dataset.theme ||
    (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
  let timer = 0;
  let asked = 0;
  let controller = null;

  const body = () => frame.contentDocument?.getElementById("pb-preview-body") ?? null;
  const press = (selector, pressed) => {
    pane.querySelectorAll(selector).forEach((button) => {
      button.setAttribute("aria-pressed", String(pressed(button)));
    });
  };
  const paintTheme = () => {
    const frameRoot = frame.contentDocument?.documentElement;
    if (frameRoot) frameRoot.dataset.theme = theme;
    press("[data-pb-theme]", (button) => button.dataset.pbTheme === theme);
  };

  async function draw() {
    const target = body();
    if (!target) return; // The frame draws once it has loaded.
    controller?.abort();
    controller = new AbortController();
    const number = ++asked;
    try {
      const response = await fetch(url, {
        method: "POST",
        body: new URLSearchParams(new FormData(form)),
        signal: controller.signal,
      });
      const text = await response.text();
      if (number !== asked) return;
      if (response.ok) {
        target.innerHTML = text;
        if (status) status.textContent = "";
      } else if (status) {
        // A refusal says why; the frame keeps the last page it could draw.
        status.textContent = response.status === 422 ? `${text} ${stale}` : stale;
      }
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      if (status) status.textContent = stale;
    }
  }

  const schedule = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(draw, PREVIEW_DELAY);
  };

  const loaded = () => {
    const frameDocument = frame.contentDocument;
    if (!frameDocument || !body()) return;
    paintTheme();
    // A link in the preview stays put: the reader's pages may not be framed.
    frameDocument.addEventListener("click", (event) => {
      if (event.target instanceof Element && event.target.closest("a")) event.preventDefault();
    });
    draw();
  };
  frame.addEventListener("load", loaded);
  if (frame.contentDocument?.readyState === "complete") loaded();

  pane.addEventListener("click", (event) => {
    const button = event.target instanceof Element ? event.target.closest("button") : null;
    if (!button) return;
    if (button.dataset.pbWidth) {
      pane.classList.toggle("is-phone", button.dataset.pbWidth === "phone");
      press("[data-pb-width]", (other) => other === button);
    } else if (button.dataset.pbTheme) {
      theme = button.dataset.pbTheme;
      paintTheme();
    }
  });

  // On a phone the form and the preview take turns.
  const switcher = page.querySelector(".pb-switch");
  if (switcher instanceof HTMLElement) {
    switcher.hidden = false;
    switcher.addEventListener("click", (event) => {
      const button = event.target instanceof Element ? event.target.closest("[data-pb-show]") : null;
      if (!(button instanceof HTMLElement)) return;
      const previewing = button.dataset.pbShow === "preview";
      page.classList.toggle("is-previewing", previewing);
      switcher.querySelectorAll("[data-pb-show]").forEach((other) => {
        other.setAttribute("aria-pressed", String(other === button));
      });
      if (previewing) draw();
    });
  }

  pane.hidden = false;
  page.classList.add("is-live");
  form.addEventListener("input", schedule);
  form.addEventListener("change", schedule);
  return schedule;
}
