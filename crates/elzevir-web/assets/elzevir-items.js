// SPDX-License-Identifier: GPL-3.0-or-later
// What is picked in the list of Items (docs/specs/catalog/items-as-a-list.md, item 10): it
// lasts while the search is the same, across its pages and orders, in this tab.

const KEY = "elzevir-items-picked";
const MAX = 1000;
const form = document.querySelector(".items-found-picked");
const boxes = () => [...form.querySelectorAll('td input[name="item"]')];
const count = form?.querySelector(".items-found-count");
const whole = form?.querySelector(".items-found-page");
const clear = form?.querySelector(".items-found-clear");

function stored() {
  try {
    const kept = JSON.parse(sessionStorage.getItem(KEY) ?? "{}");
    return kept.search === form.dataset.search && Array.isArray(kept.items) ? kept.items.filter((id) => /^\d+$/.test(id)) : [];
  } catch {
    return [];
  }
}

const picked = new Set(form ? stored().slice(0, MAX) : []);

function keep() {
  try {
    sessionStorage.setItem(KEY, JSON.stringify({ search: form.dataset.search, items: [...picked] }));
  } catch {
    // Without storage what is picked lasts until the page changes.
  }
}

/** Shows what is picked; `full` says that one more did not fit. */
function show(full = false) {
  const here = boxes();
  for (const box of here) box.checked = picked.has(box.value);
  const marked = here.filter((box) => box.checked).length;
  whole.checked = marked === here.length;
  whole.indeterminate = marked > 0 && marked < here.length;
  count.hidden = clear.hidden = picked.size === 0;
  const said = form.dataset.count.replace("{count}", picked.size);
  count.textContent = full ? `${said}. ${form.dataset.full}` : said;
  for (const button of form.querySelectorAll('button[type="submit"]')) button.disabled = picked.size === 0;
}

function pick(chosen, on) {
  let full = false;
  for (const box of chosen) {
    if (!on) picked.delete(box.value);
    else if (picked.has(box.value) || picked.size < MAX) picked.add(box.value);
    else full = true;
  }
  keep();
  show(full);
}

if (form) {
  whole.hidden = false;
  form.addEventListener("change", (event) => {
    if (event.target === whole) pick(boxes(), whole.checked);
    else if (event.target.name === "item") pick([event.target], event.target.checked);
  });
  clear.addEventListener("click", () => {
    picked.clear();
    keep();
    show();
    whole.focus();
  });
  // The ones picked on other pages go with the ones of this page.
  form.addEventListener("formdata", (event) => {
    event.formData.delete("item");
    for (const id of picked) event.formData.append("item", id);
  });
  // A page that comes back as it was left reads again what was picked after it.
  addEventListener("pageshow", (event) => {
    if (event.persisted) location.reload();
  });
  show();
}
