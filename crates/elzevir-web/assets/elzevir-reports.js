// SPDX-License-Identifier: GPL-3.0-or-later
// The library of reports, the templates, the query in SQL, and the form of the reports whose rows
// are not in the report model yet. Reports of the catalog are built in elzevir-report-page.js.
(() => {
  "use strict";
  // Refresh just the saved list so changing a preference keeps the editor draft.
  const library = document.getElementById("studio-library");
  let skippedChange = false;
  library?.addEventListener("submit", async event => {
    const marker = event.target;
    if (!marker.matches("[data-library-change]")) return;
    event.preventDefault();
    // Keep the live status outside the busy region and preserve keyboard focus.
    const list = document.getElementById("studio-library-list");
    const status = library.querySelector('[role="status"]');
    if (list.hasAttribute("aria-busy")) {
      skippedChange = true;
      status.textContent = status.dataset.skipped;
      return;
    }
    skippedChange = false;
    list.setAttribute("aria-busy", "true");
    const actions = list.querySelectorAll("[data-library-change] button");
    for (const action of actions) action.setAttribute("aria-disabled", "true");
    status.textContent = status.dataset.saving;
    const category = marker.querySelector('input[name="category"]');
    const submitted = category?.value;
    let result;
    try {
      const response = await fetch(marker.action, {
        method: "POST", body: new URLSearchParams(new FormData(marker)),
      });
      if (!response.ok) throw new Error();
      const doc = new DOMParser().parseFromString(await response.text(), "text/html");
      const updated = doc.getElementById("studio-library-list");
      if (!updated) throw new Error();
      const focused = document.activeElement;
      const restore = library.contains(focused) && focused.id;
      // The rows and paging reflect the last submitted search. Keep the next
      // search separate, including edits made while waiting for this response.
      const filters = updated.querySelector('form[method="get"]');
      let activeFilter;
      for (const control of library.querySelectorAll('form[method="get"] :is(input, select)')) {
        const replacement = filters.elements.namedItem(control.name);
        if (!replacement) continue;
        if (control.type === "checkbox") replacement.checked = control.checked;
        else if (!replacement.options || Array.from(replacement.options).some(o => o.value === control.value)) {
          replacement.value = control.value;
        }
        if (focused === control) activeFilter = replacement;
      }
      // Keep edits to other rows and any typing during the request.
      for (const input of library.querySelectorAll('input[name="category"]')) {
        if (input.value !== (input === category ? submitted : input.defaultValue)) {
          const replacement = doc.getElementById(input.id);
          if (replacement) replacement.value = input.value;
        }
      }
      list.replaceChildren(...updated.childNodes);
      result = marker.dataset.libraryChange;
      const target = activeFilter || (restore && document.getElementById(restore));
      if (target) {
        target.focus();
        if (target instanceof HTMLInputElement && target.selectionStart !== null && target.value === focused.value) {
          target.setSelectionRange(focused.selectionStart, focused.selectionEnd, focused.selectionDirection);
        }
      } else if (restore) {
        library.querySelector(category ? 'select[name="category"]' : '[name="favorites"]').focus();
      }
    } catch {
      result = library.dataset.error;
    } finally {
      for (const action of actions) action.removeAttribute("aria-disabled");
      list.removeAttribute("aria-busy");
      status.textContent = result + (skippedChange ? " " + status.dataset.skipped : "");
    }
  });

  const normalize = text => text.trim().toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
  const templates = document.getElementById("studio-templates");
  if (templates) {
    const tools = document.getElementById("studio-template-tools");
    const search = document.getElementById("studio-template-search");
    const status = document.getElementById("studio-template-status");
    const branchForm = templates.querySelector("form");
    const noBranches = document.getElementById("studio-no-branches");
    const branchHint = document.getElementById("branch-summary-hint");
    // Index only the actions the server offered, excluding branch names and hints.
    const choices = Array.from(templates.querySelectorAll("a, button"), control => ({
      control, row: control.closest("p") || control, title: normalize(control.textContent)
    }));
    let first;
    function filterTemplates() {
      const words = normalize(search.value).split(/\s+/).filter(Boolean);
      let count = 0;
      let showHint = false;
      first = null;
      for (const {control, row, title} of choices) {
        const match = words.every(word => title.includes(word));
        row.hidden = !match;
        if (control instanceof HTMLButtonElement) control.disabled = !match;
        if (match) {
          if (control.getAttribute("aria-describedby") === branchHint.id) showHint = true;
          first ??= control;
          count++;
        }
      }
      if (branchForm) branchForm.hidden = !branchForm.querySelector("button:enabled");
      if (noBranches) noBranches.hidden = words.length > 0;
      branchHint.hidden = !showHint;
      status.textContent = count ? status.dataset.count + " " + count : status.dataset.empty;
    }
    function clearTemplates() {
      search.value = "";
      filterTemplates();
      search.focus();
    }
    tools.querySelector("button").addEventListener("click", clearTemplates);
    search.addEventListener("input", filterTemplates);
    search.addEventListener("keydown", event => {
      if (event.isComposing) return;
      if (event.key === "Escape") {
        event.preventDefault();
        clearTemplates();
      } else if (event.key === "Enter") {
        event.preventDefault();
        (first?.form?.elements.branch || first)?.focus();
      }
    });
    filterTemplates();
    tools.hidden = false;
    return;
  }
  const form = document.getElementById("report-editor");
  if (!form) return;
  const warning = document.getElementById("studio-outdated");
  const controls = form.elements;
  const parameters = ["value", "from", "to", "budget", "prefix", "amount"]
    .map(name => controls.namedItem(name)).filter(Boolean);
  const original = parameters.map(input => input.value);
  // Execution parameters and search controls are independent of the report definition.
  const draft = controls.namedItem("sql") || controls.definition;
  const originalDraft = draft.value;
  const drafts = [controls.namedItem("name"), draft];
  let baseline;
  let submission;
  function warnBeforeLeaving(event) {
    // A download can fire beforeunload and still leave the editor open.
    // Only exempt the unload belonging to the editor submission itself.
    const pending = submission;
    submission = null;
    if (pending && !pending.defaultPrevented) return;
    event.preventDefault();
    event.returnValue = true;
  }
  function guardDraft() {
    if (baseline && drafts.some((control, i) => control.value !== baseline[i])) {
      window.addEventListener("beforeunload", warnBeforeLeaving);
    } else {
      window.removeEventListener("beforeunload", warnBeforeLeaving);
    }
  }
  form.addEventListener("input", guardDraft);
  form.addEventListener("change", guardDraft);
  window.addEventListener("pageshow", guardDraft);
  window.addEventListener("submit", event => {
    // Another page of the lines brings the statement they came from, and nothing typed since.
    const lines = event.target.id === "report-lines-form" &&
      drafts.every(control => control.value === control.defaultValue);
    submission = event.target === form || lines ? event : null;
  });
  // Some browsers keep downloads on the page without firing beforeunload.
  for (const type of ["pageshow", "pointerdown", "keydown", "input"]) {
    window.addEventListener(type, () => { submission = null; }, true);
  }
  function refreshOutput() {
    const changed = draft.value !== originalDraft ||
      parameters.some((input, i) => input.value !== original[i] || input.validity.badInput);
    const message = changed ? warning.dataset.warning : "";
    if (warning.textContent !== message) warning.textContent = message;
  }
  if (warning) {
    form.addEventListener("input", refreshOutput);
    form.addEventListener("change", refreshOutput);
    window.addEventListener("pageshow", refreshOutput);
  }
  const locationLink = document.querySelector("[data-sql-offset]");
  if (locationLink) {
    const editor = form.elements.sql;
    const original = editor.value;
    editor.addEventListener("input", () => { locationLink.hidden = editor.value !== original; });
    locationLink.addEventListener("click", event => {
      event.preventDefault();
      editor.focus();
      const offset = Number(locationLink.dataset.sqlOffset);
      editor.setSelectionRange(offset, offset);
    });
  }
  if (controls.mode.value === "sql") {
    // What the library does not have would be lost, changed here or not.
    baseline = drafts.map(control => form.dataset.unsaved === "true" ? null : control.defaultValue);
    guardDraft();
    return;
  }
  const dictionary = Array.from(form.querySelectorAll("[data-field]"));
  const fieldMap = entries => new Map(entries.map(el => [el.dataset.field, el.textContent]));
  const fields = fieldMap(dictionary);
  const comparableFields = fieldMap(dictionary.filter(el => el.hasAttribute("data-comparable")));
  const ops = new Map(Array.from(form.querySelectorAll("[data-op]"), el => [el.dataset.op, el]));
  const comparisons = new Map(Array.from(form.querySelectorAll("[data-symbol]"),
    el => [el.dataset.op, el.dataset.symbol]));
  const labels = document.querySelector("#studio-labels").content;
  const label = key => labels.querySelector('[data-label="' + key + '"]').textContent;
  const past = [], future = [];
  let selected = "equal";
  let model;
  const node = (tag, text) => {
    const el = document.createElement(tag);
    if (text !== undefined) el.textContent = text;
    return el;
  };
  const button = (text, act) => {
    const el = node("button", text);
    el.type = "button";
    el.addEventListener("click", act);
    return el;
  };
  function syncDefinition() {
    form.elements.definition.value = JSON.stringify(model);
    guardDraft();
    if (warning) refreshOutput();
    document.getElementById("studio-undo").disabled = !past.length;
    document.getElementById("studio-redo").disabled = !future.length;
  }
  function remember(before) {
    past.push(before);
    if (past.length > 40) past.shift();
    future.length = 0;
  }
  function moveControls(row, items, at, name, focus, update) {
    for (const [offset, key] of [[-1,"up"],[1,"down"]]) {
      const dest = at + offset;
      const control = button(label(key), () => change(() => {
        const reordered = items.slice();
        reordered.splice(dest, 0, reordered.splice(at, 1)[0]);
        update(reordered);
      }, focus(dest)));
      control.disabled = dest < 0 || dest >= items.length;
      control.setAttribute("aria-label", label(key) + " · " + name);
      row.append(control);
    }
  }
  const columns = document.getElementById("studio-columns");
  const columnSearch = document.getElementById("studio-column-search");
  const columnStatus = document.getElementById("studio-column-status");
  function filterColumns() {
    const words = normalize(columnSearch.value).split(/\s+/).filter(Boolean);
    const matches = (id, name) => {
      const text = normalize(id + " " + name);
      return words.every(word => text.includes(word));
    };
    let first;
    let count = 0;
    for (const input of columns.querySelectorAll("input:not(:checked)")) {
      const field = input.id.slice("column-".length);
      const row = input.closest(".studio-column");
      row.hidden = !matches(field, fields.get(field));
      if (!row.hidden) {
        first ??= input;
        count++;
      }
    }
    columnStatus.textContent = !words.length ? "" : count
      ? columnStatus.dataset.count + " (" + count + ")" : columnStatus.dataset.empty;
    return first;
  }
  columnSearch.addEventListener("input", filterColumns);
  columnSearch.addEventListener("keydown", event => {
    if (event.isComposing) return;
    if (event.key === "Escape" && columnSearch.value) {
      event.preventDefault();
      columnSearch.value = "";
      filterColumns();
    } else if (event.key === "Enter") {
      event.preventDefault();
      filterColumns()?.focus();
    }
  });
  function paint(focus) {
    syncDefinition();
    paintColumns();
    filterColumns();
    paintTree(focus);
  }
  function paintColumns() {
    columns.replaceChildren();
    for (const field of [...model.columns, ...Array.from(fields.keys()).filter(f => !model.columns.includes(f))]) {
      const row = node("div");
      row.className = "studio-column";
      const fieldLabel = node("label");
      const input = node("input");
      input.type = "checkbox";
      const at = model.columns.indexOf(field);
      input.checked = at >= 0;
      input.disabled = at >= 0 && model.columns.length === 1;
      input.id = "column-" + field;
      input.addEventListener("change", () => change(() => {
        if (at < 0) model.columns.push(field);
        else model.columns.splice(at, 1);
      }, input.id));
      fieldLabel.append(input, " " + fields.get(field));
      row.append(fieldLabel);
      if (at >= 0) moveControls(row, model.columns, at, fields.get(field), () => input.id, items => { model.columns = items; });
      columns.append(row);
    }
  }
  function paintTree(focus) {
    document.getElementById("studio-tree").replaceChildren(socket(model.filter, [], v => {model.filter = v;}, () => {model.filter = null;}));
    if (focus) {
      const target = document.getElementById(focus);
      if (target?.matches("[data-apply-operator]:disabled")) search.focus();
      else if (target?.closest(".studio-column[hidden]")) columnSearch.focus();
      else target?.focus();
    }
  }
  function valid(tree, depth, count) {
    if (depth > 8 || ++count.n > 32 || !tree || typeof tree !== "object" || Object.keys(tree).length !== 1) return false;
    const [[op, arg]] = Object.entries(tree);
    if (comparisons.has(op)) return comparableFields.has(arg);
    if (op === "not") return valid(arg, depth + 1, count);
    return (op === "and" || op === "or") && Array.isArray(arg) && arg.length === 2 && arg.every(p => valid(p, depth + 1, count));
  }
  function change(edit, focus) {
    const before = JSON.stringify(model);
    edit();
    if (model.filter && !valid(model.filter, 1, {n:0})) {
      model = JSON.parse(before);
      document.getElementById("studio-status").textContent = label("invalid");
      return;
    }
    document.getElementById("studio-status").textContent = "";
    if (JSON.stringify(model) !== before) remember(before);
    paint(focus);
  }
  function socket(tree, path, set, remove) {
    const region = node("div");
    region.className = "studio-condition";
    region.setAttribute("role", "group");
    const position = [1, ...path.map(n => n + 1)].join(".");
    const name = label("socket") + " " + position;
    region.setAttribute("aria-label", name);
    const [op, arg] = tree ? Object.entries(tree)[0] : ["", null];
    region.append(node("strong", name + " · " + (ops.get(op)?.textContent || label("empty"))));
    const controls = node("div");
    controls.className = "studio-socket-tools";
    const focusId = "socket-" + position;
    const apply = operator => change(() => {
      const leaf = () => ({equal:form.dataset.defaultField});
      if (operator === "not") set({not:tree || leaf()});
      else if (operator === "and" || operator === "or") set({[operator]:[tree || leaf(), leaf()]});
      else {
        const current = comparableFields.has(arg) ? arg : form.dataset.defaultField;
        set({[operator]:compareField.value || current});
      }
    }, focusId);
    const insert = button(label("apply"), () => apply(selected));
    insert.id = focusId;
    insert.dataset.applyOperator = "";
    insert.disabled = ops.get(selected).hidden;
    insert.setAttribute("aria-label", label("apply") + " · " + name);
    controls.append(insert);
    if (tree) controls.append(button(label("remove"), () => change(remove, path.length ? "socket-" + position.substring(0, position.lastIndexOf(".")) : focusId)));
    region.append(controls);
    if (comparisons.has(op)) {
      const select = node("select");
      select.setAttribute("aria-label", label("field") + " · " + name);
      select.id = "field-" + position;
      for (const [f, title] of comparableFields) select.add(new Option(title, f, false, f === arg));
      select.addEventListener("change", () => change(() => set({[op]:select.value}), select.id));
      region.append(select, " " + comparisons.get(op) + " :value");
    } else if (op === "not") region.append(socket(arg, [...path, 0], v => {tree.not = v;}, remove));
    else if (op === "and" || op === "or") arg.forEach((p, i) => region.append(socket(p, [...path, i], v => {arg[i] = v;}, () => set(arg[1 - i]))));
    region.addEventListener("dragover", e => {e.preventDefault(); e.stopPropagation();});
    region.addEventListener("drop", e => {
      e.preventDefault(); e.stopPropagation();
      const operator = e.dataTransfer.getData("application/x-elzevir-predicate");
      if (ops.has(operator) && !ops.get(operator).hidden) apply(operator);
    });
    return region;
  }
  function choose(op) {
    selected = op;
    for (const [key, el] of ops) el.setAttribute("aria-pressed", String(key === op));
    updateApplyButtons();
  }
  function updateApplyButtons() {
    for (const control of form.querySelectorAll("[data-apply-operator]")) {
      control.disabled = ops.get(selected).hidden;
    }
  }
  const search = document.getElementById("studio-operator-search");
  const searchStatus = document.getElementById("studio-search-status");
  const compareField = document.getElementById("studio-compare-field");
  for (const [field, title] of comparableFields) compareField.add(new Option(title, field));
  function filterOperators() {
    const term = normalize(search.value);
    const field = compareField.value;
    for (const [op, el] of ops) {
      const eligible = !field || comparisons.has(op);
      const matches = normalize(el.textContent).includes(term) || comparisons.get(op)?.toLowerCase() === term;
      el.hidden = !eligible || !matches;
    }
    searchStatus.textContent = form.querySelector("[data-op]:not([hidden])") ? "" : searchStatus.dataset.empty;
    updateApplyButtons();
  }
  compareField.addEventListener("change", filterOperators);
  search.addEventListener("input", filterOperators);
  search.addEventListener("keydown", event => {
    if (event.key === "Escape" && !event.isComposing && (search.value || compareField.value)) {
      event.preventDefault();
      search.value = compareField.value = "";
      filterOperators();
    }
    if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      form.querySelector("[data-op]:not([hidden])")?.focus();
    }
  });
  for (const [op, el] of ops) {
    el.addEventListener("click", () => choose(op));
    el.addEventListener("dragstart", e => {choose(op); e.dataTransfer.setData("application/x-elzevir-predicate", op);});
  }
  function restore(from, to) {
    if (!from.length) return;
    to.push(JSON.stringify(model));
    model = JSON.parse(from.pop());
    paint("socket-1");
  }
  document.getElementById("studio-undo").onclick = () => restore(past, future);
  document.getElementById("studio-redo").onclick = () => restore(future, past);
  try {
    model = JSON.parse(form.elements.definition.value);
    if (model.version !== Number(form.dataset.sourceVersion) || !Array.isArray(model.columns) || !model.columns.length ||
        new Set(model.columns).size !== model.columns.length || !model.columns.every(f => fields.has(f)) || (model.filter !== null && !valid(model.filter, 1, {n:0}))) throw new Error();
    filterOperators(); choose(selected); paint();
    document.getElementById("studio-blocks").hidden = false;
  } catch {
    document.getElementById("studio-status").textContent = label("invalid");
  }
  // The initial paint serializes the block model, normalizing JSON whitespace.
  baseline = drafts.map(control => control.value);
})();
