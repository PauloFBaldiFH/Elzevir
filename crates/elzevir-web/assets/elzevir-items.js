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

// The box that picks every Item of the comparison shown (docs/specs/catalog/call-number.md,
// section 44).
const picks = document.querySelector(".call-audit-picks");

if (picks) {
  const every = picks.querySelector(".call-audit-page");
  every.hidden = false;
  picks.addEventListener("change", (event) => {
    const items = [...picks.querySelectorAll('input[name="item"]')];
    if (event.target === every) for (const box of items) box.checked = every.checked;
    const marked = items.filter((box) => box.checked).length;
    every.checked = marked === items.length;
    every.indeterminate = marked > 0 && marked < items.length;
  });
}

// A whole search beside the profiles (docs/specs/catalog/call-number.md, section 42): the
// parts are read one after another, and their counts and rows are added to this page.
const audit = document.querySelector(".call-audit-whole");

if (audit?.querySelector(".call-audit-next")) {
  const part = (from, name) => from.querySelector(`.call-audit-${name}`);
  const go = part(audit, "go");
  const bar = audit.querySelector("progress");
  const said = part(audit, "said");
  const body = (from) => from.querySelector(".call-audit-table tbody");
  const whole = new Intl.NumberFormat(document.documentElement.lang);
  const first = !part(audit, "part");
  let read = Number(audit.dataset.read);
  let left = Number(audit.dataset.left);
  let next = part(audit, "next").href;
  let stop = null;

  const draw = () => {
    part(audit, "status").textContent = audit.dataset.status.replace("{read}", whole.format(read)).replace("{left}", whole.format(left));
    bar.max = read + left;
    bar.value = read;
  };

  const add = (page) => {
    for (const link of audit.querySelectorAll("[data-code]")) {
      const more = page.querySelector(`[data-code="${link.dataset.code}"]`);
      link.dataset.count = Number(link.dataset.count) + Number(more.dataset.count);
      link.querySelector("span").textContent = whole.format(link.dataset.count);
      if (Number(link.dataset.count) > 0) link.hidden = false;
    }
    const rows = [...body(page).rows];
    const room = MAX - body(audit).rows.length;
    body(audit).append(...rows.slice(0, room));
    const every = part(audit, "page");
    every.indeterminate ||= every.checked;
    every.checked = false;
    if (rows.length > room) {
      part(audit, "more").textContent = audit.dataset.more.replace("{max}", whole.format(MAX));
      part(audit, "more").hidden = false;
    }
    const none = body(audit).rows.length === 0;
    part(audit, "table").hidden = none;
    part(audit, "empty").hidden = !none;
  };

  const run = async () => {
    stop = new AbortController();
    go.textContent = audit.dataset.stop;
    said.textContent = "";
    bar.hidden = false;
    let end = audit.dataset.done;
    try {
      while (next) {
        const answer = await fetch(next, { signal: stop.signal });
        if (!answer.ok || answer.redirected) throw new Error(answer.statusText);
        const page = new DOMParser().parseFromString(await answer.text(), "text/html").querySelector(".call-audit-whole");
        if (page.dataset.pin !== audit.dataset.pin) {
          next = null;
          end = audit.dataset.changed;
          break;
        }
        add(page);
        read += Number(page.dataset.read);
        left = Number(page.dataset.left);
        next = part(page, "next")?.getAttribute("href") ?? null;
        draw();
      }
    } catch {
      end = stop.signal.aborted ? audit.dataset.stopped : audit.dataset.failed;
    }
    stop = null;
    go.textContent = audit.dataset.go;
    go.hidden = !next;
    bar.hidden = true;
    said.textContent = end;
    // Another result of a search that was read whole is read whole too.
    if (left === 0) for (const link of audit.querySelectorAll("[data-code]")) link.hash = "tudo";
  };

  // A later part alone is what the page without this script goes through.
  if (first) {
    part(audit, "next").hidden = true;
    go.hidden = false;
    go.addEventListener("click", () => (stop ? stop.abort() : run()));
    draw();
    if (location.hash === "#tudo") run();
  }
}
