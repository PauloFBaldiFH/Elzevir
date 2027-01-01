// SPDX-License-Identifier: GPL-3.0-or-later
// Finding a field in a long record form (docs/specs/catalog/editing.md, items 64 to 68):
// the index of the form's groups, the keys that go from one group to the next, and the
// box that goes to a field by its name. What a record template hides
// (record-templates.md, item 4) is shown when somebody goes to it.

const CONTROLS = "input:not([type=hidden]), select, textarea, button";
let lists = 0;

const plain = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const words = (text) => plain(text).split(/[^\p{L}\p{N}]+/u).filter(Boolean);
const formOf = (target) => (target instanceof Element ? target.closest(".record-form") : null);
/** The form a key is for: the one around the focus, or the open one of the block with it. */
const formFor = (target) => formOf(target) ?? (target instanceof Element && target.matches(".card") ? target.querySelector(".record-form") : null);
const indexOf = (form) => form?.querySelector(".form-index") ?? null;
const groups = (form) => [...form.querySelectorAll(".form-section")];
const entries = (form) => [...form.querySelectorAll(".form-index-group")];

/** Whether a field holds a value: a row, a filled text or a marked box. */
export function filled(field) {
  const rows = [...field.querySelectorAll(".form-rows > .form-row")];
  // A Work without a classification shows one row to fill, with its scheme chosen.
  if (field.dataset.change === "Classifications") return rows.some((row) => [...row.querySelectorAll("[data-name]:not([data-name=scheme])")].some((cell) => cell.value?.trim()));
  if (rows.length) return true;
  return [...field.querySelectorAll("input, textarea, select")].some((input) => {
    if (input.closest(".form-rows")) return false;
    return input.type === "checkbox" ? input.checked : input.value.trim() !== "";
  });
}

/** Marks in the index the groups with a value and the group with the focus. */
export function mark(form) {
  const buttons = entries(form);
  const focused = document.activeElement?.closest?.(".form-section");
  groups(form).forEach((group, at) => {
    const button = buttons[at];
    if (!button) return;
    const note = button.querySelector(".form-index-filled");
    if (note) note.hidden = ![...group.querySelectorAll(".form-field")].some(filled);
    if (group === focused) {
      if (!button.hasAttribute("aria-current")) keepInView(button);
      button.setAttribute("aria-current", "true");
    } else if (focused && form.contains(focused)) button.removeAttribute("aria-current");
  });
}

/** Scrolls the index, and nothing else, until `button` shows. */
function keepInView(button) {
  const list = button.closest(".form-index-list");
  const [inner, outer] = [button.getBoundingClientRect(), list.getBoundingClientRect()];
  if (inner.bottom > outer.bottom) list.scrollTop += inner.bottom - outer.bottom;
  else if (inner.top < outer.top) list.scrollTop -= outer.top - inner.top;
  if (inner.right > outer.right) list.scrollLeft += inner.right - outer.right;
  else if (inner.left < outer.left) list.scrollLeft -= outer.left - inner.left;
}

/** Shows the fields the record template leaves out, or puts them away. */
export function showAll(form, on) {
  const button = form.querySelector(".form-show-all");
  form.classList.toggle("shows-all", on && Boolean(button));
  button?.setAttribute("aria-pressed", String(on));
  const buttons = entries(form);
  groups(form).forEach((group, at) => {
    if (!group.matches(".form-section-out")) return;
    group.hidden = !on;
    const entry = buttons[at]?.closest("li");
    if (entry) entry.hidden = !on;
  });
  form.dispatchEvent(new CustomEvent("elzevir-shown", { bubbles: true }));
}

/** Makes `place`, a field or a group, show: out of the template or folded. */
export function unhide(place) {
  const form = formOf(place);
  if (form && place.closest(".form-section-out[hidden]")) showAll(form, true);
  if (place.matches(".form-section")) place.querySelector(":scope > .form-fold")?.setAttribute("open", "");
  for (let fold = place.closest("details"); fold && form?.contains(fold); fold = fold.parentElement.closest("details")) fold.open = true;
}

/** Puts the focus on the first control of `place`, in view. */
export function enter(place) {
  unhide(place);
  const control = [...place.querySelectorAll(CONTROLS)].find((one) => one.getClientRects().length && !one.disabled);
  if (!control) return;
  control.focus({ preventScroll: true });
  place.scrollIntoView({ block: place.matches(".form-section") ? "start" : "nearest" });
  // Near the end of the form there is no room left for the index to stay under the top bar:
  // what pushed it up is scrolled back, and the group is still in view beside it.
  const index = place.closest(".form-body")?.querySelector(".form-index");
  const above = index ? parseFloat(getComputedStyle(index).top) - index.getBoundingClientRect().top : 0;
  if (above > 0) window.scrollBy(0, -above);
}

/** The group before or after the one with the focus. */
function step(form, target, by) {
  const all = groups(form);
  const from = target.closest(".form-index-group");
  const at = from ? entries(form).indexOf(from) : all.indexOf(target.closest(".form-section"));
  // From the form's heading or its search box, the first step enters the first group.
  let to = at < 0 ? (by > 0 ? 0 : -1) : at + by;
  while (all[to]?.hidden) to += by;
  if (all[to]) enter(all[to]);
}

/** The fields whose names answer what was typed, those that begin with it first. */
function found(form, typed) {
  const asked = words(typed.replace(/^\s*bf:/i, ""));
  if (!asked.length) return [];
  const begins = asked.join(" ");
  return [...form.querySelectorAll(".form-field[data-name]")]
    .map((field) => {
      const names = [field.dataset.name, field.dataset.official ?? "", field.dataset.english ?? "", field.dataset.term ?? "", (field.dataset.term ?? "").replace(/([A-Z])/g, " $1")].map((name) => words(name));
      const answers = names.some((name) => asked.every((word) => name.some((one) => one.startsWith(word))));
      return { field, answers, first: names.some((name) => name.join(" ").startsWith(begins)) };
    })
    .filter((one) => one.answers)
    .sort((a, b) => Number(b.first) - Number(a.first))
    .map((one) => one.field);
}

function choose(box, at) {
  const list = box.closest(".form-find").querySelector(".form-find-list");
  const options = [...list.children];
  options.forEach((option, place) => option.setAttribute("aria-selected", String(place === at)));
  const option = options[at];
  if (option) {
    box.setAttribute("aria-activedescendant", option.id);
    option.scrollIntoView({ block: "nearest" });
  } else box.removeAttribute("aria-activedescendant");
}

function closeList(box) {
  const find = box.closest(".form-find");
  find.querySelector(".form-find-list").hidden = true;
  find.querySelector(".form-find-count").textContent = "";
  box.setAttribute("aria-expanded", "false");
  box.removeAttribute("aria-activedescendant");
}

function search(box) {
  const form = formOf(box);
  const find = box.closest(".form-find");
  const list = find.querySelector(".form-find-list");
  const count = find.querySelector(".form-find-count");
  if (!list.id) list.id = `form-find-${++lists}`;
  box.setAttribute("aria-controls", list.id);
  if (!words(box.value).length) return closeList(box);
  const fields = found(form, box.value);
  list.replaceChildren(
    ...fields.map((field, at) => {
      const option = document.createElement("li");
      option.id = `${list.id}-${at}`;
      option.className = "form-find-option";
      option.setAttribute("role", "option");
      option.append(field.dataset.name);
      const term = document.createElement("small");
      term.className = "form-term";
      term.lang = "en";
      term.textContent = field.dataset.term ? `bf:${field.dataset.term}` : "";
      const where = document.createElement("span");
      where.className = "form-find-where";
      where.textContent = [field.closest(".form-part")?.querySelector(".form-part-heading"), field.closest(".form-section")?.querySelector(".form-section-heading")]
        .map((heading) => heading?.textContent.trim())
        .filter(Boolean)
        .join(" · ");
      option.append(" ", term, where);
      option.field = field;
      return option;
    }),
  );
  list.hidden = fields.length === 0;
  box.setAttribute("aria-expanded", String(fields.length > 0));
  count.textContent = fields.length ? `${fields.length}` : find.dataset.none;
  choose(box, 0);
}

function goTo(option) {
  const box = option.closest(".form-find").querySelector(".form-find-box");
  box.value = "";
  closeList(box);
  enter(option.field);
}

/** The keys of the search box. Answers whether the key was one of them. */
function boxKey(event, box) {
  const list = box.closest(".form-find").querySelector(".form-find-list");
  const options = list.hidden ? [] : [...list.children];
  const at = options.findIndex((option) => option.getAttribute("aria-selected") === "true");
  if (event.altKey || event.ctrlKey || event.metaKey) return false;
  if (event.key === "ArrowDown") choose(box, Math.min(at + 1, options.length - 1));
  else if (event.key === "ArrowUp") choose(box, Math.max(at - 1, 0));
  else if (event.key === "Enter") {
    if (options[at]) goTo(options[at]);
  } else if (event.key === "Escape" && box.value) {
    // The first Esc clears the search; the next one is the form's own.
    box.value = "";
    closeList(box);
  } else return false;
  return true;
}

// Before the screen's own keys: "/" is the top bar's outside a form.
document.addEventListener(
  "keydown",
  (event) => {
    const target = event.target;
    const form = formFor(target);
    const index = indexOf(form);
    if (!index || event.isComposing) return;
    const box = index.querySelector(".form-find-box");
    const typing = target.matches("input:not([type=checkbox], [type=radio]), textarea, select");
    const slash = event.key === "/" && !event.altKey && !event.metaKey && (event.ctrlKey || !typing);
    const page = event.key === "PageDown" || event.key === "PageUp";
    // In a row, Alt and an arrow move the row; on a list, they open it.
    const arrow = (event.key === "ArrowDown" || event.key === "ArrowUp") && !target.closest(".form-rows") && target.localName !== "select";
    if (target === box && boxKey(event, box)) {
      // Done there.
    } else if (slash) {
      box.focus();
      box.select();
    } else if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && (page || arrow)) {
      step(form, target, event.key.endsWith("Down") ? 1 : -1);
    } else return;
    event.preventDefault();
    // The form's own keys are read in the same phase, by listeners added after this one.
    event.stopImmediatePropagation();
  },
  true,
);

// What the field with the focus is; outside a field F1 is the browser's.
document.addEventListener("keydown", (event) => {
  if (event.key !== "F1" || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const help = event.target instanceof Element && event.target.closest(".form-field")?.querySelector(".form-term a");
  if (!help) return;
  event.preventDefault();
  // The address and the way it opens are the link's own.
  help.click();
});

document.addEventListener("input", (event) => {
  if (event.target instanceof Element && event.target.matches(".form-find-box")) search(event.target);
  else if (indexOf(formOf(event.target))) mark(formOf(event.target));
});

document.addEventListener("focusin", (event) => {
  if (indexOf(formOf(event.target))) mark(formOf(event.target));
});

document.addEventListener("focusout", (event) => {
  if (event.target instanceof Element && event.target.matches(".form-find-box")) closeList(event.target);
});

// The press would take the focus from the box, and close the list, before the click.
document.addEventListener("mousedown", (event) => {
  if (event.target instanceof Element && event.target.closest(".form-find-list")) event.preventDefault();
});

document.addEventListener("click", (event) => {
  if (!(event.target instanceof Element)) return;
  const form = formOf(event.target);
  if (!indexOf(form)) return;
  const option = event.target.closest(".form-find-option");
  const group = event.target.closest(".form-index-group");
  if (option) goTo(option);
  else if (group) {
    const place = groups(form)[entries(form).indexOf(group)];
    if (place) enter(place);
  }
  // A row added or removed changes what is filled.
  queueMicrotask(() => mark(form));
});
