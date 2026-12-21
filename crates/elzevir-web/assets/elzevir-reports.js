// SPDX-License-Identifier: GPL-3.0-or-later
// Native form controls expose the same expression tree to pointer and keyboard.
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
  const continuation = document.getElementById("studio-continuation");
  const controls = form.elements;
  // Only execution inputs affect the result. Keep the inactive draft independent.
  const parameters = ["value", "from", "to", "budget", "prefix", "amount"]
    .map(name => controls.namedItem(name)).filter(Boolean);
  const original = parameters.map(input => input.value);
  const originalMode = controls.mode.value;
  const originalDraft = activeDraft();
  function activeDraft() {
    return controls.mode.value === "sql" ? controls.sql.value : controls.definition.value;
  }
  // Protect both editors, including the hidden one. Execution parameters and
  // search controls are independent of the report definition.
  const drafts = ["name", "mode", "definition", "sql"]
    .map(key => controls.namedItem(key)).filter(Boolean);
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
    submission = event.target === form || event.target === continuation ? event : null;
  });
  // Some browsers keep downloads on the page without firing beforeunload.
  for (const type of ["pageshow", "pointerdown", "keydown", "input"]) {
    window.addEventListener(type, () => { submission = null; }, true);
  }
  function refreshOutput() {
    if (!warning) return false;
    const changed = controls.mode.value !== originalMode || activeDraft() !== originalDraft ||
      parameters.some((input, i) => input.value !== original[i] || input.validity.badInput);
    const message = changed ? warning.dataset.warning : "";
    if (warning.textContent !== message) warning.textContent = message;
    if (continuation) {
      const next = continuation.querySelector("button");
      next.disabled = changed;
      if (changed) next.setAttribute("aria-describedby", "studio-restart");
      else next.removeAttribute("aria-describedby");
      document.getElementById("studio-restart").hidden = !changed;
    }
    return changed;
  }
  if (warning) {
    form.addEventListener("input", refreshOutput);
    form.addEventListener("change", refreshOutput);
    window.addEventListener("pageshow", refreshOutput);
  }
  continuation?.addEventListener("submit", event => {
    if (refreshOutput()) {
      event.preventDefault();
      return;
    }
    // Preserve edits without replacing the original cursor or revision.
    for (const key of ["name", "sql", "csv_semicolon", "csv_bom"]) {
      const input = controls.namedItem(key);
      if (!input) continue;
      const value = input.type === "checkbox" ? String(input.checked) : input.value;
      continuation.elements.namedItem(key).value = value;
    }
  });
  const locationLink = document.querySelector("[data-sql-offset]");
  if (locationLink) {
    const editor = form.elements.sql;
    const original = editor.value;
    editor.addEventListener("input", () => { locationLink.hidden = editor.value !== original; });
    locationLink.addEventListener("click", event => {
      event.preventDefault();
      form.elements.mode.value = "sql";
      mode();
      editor.focus();
      const offset = Number(locationLink.dataset.sqlOffset);
      editor.setSelectionRange(offset, offset);
    });
  }
  const copySql = document.getElementById("studio-copy-sql");
  if (copySql) {
    const query = document.getElementById("studio-generated-sql");
    const status = document.getElementById("studio-copy-status");
    copySql.hidden = false;
    copySql.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(query.value);
        status.textContent = status.dataset.copied;
      } catch {
        query.focus();
        query.select();
        status.textContent = status.dataset.selected;
      }
    });
  }
  const dictionary = Array.from(form.querySelectorAll("[data-field]"));
  const fieldMap = entries => new Map(entries.map(el => [el.dataset.field, el.textContent]));
  const fields = fieldMap(dictionary);
  const comparableFields = fieldMap(dictionary.filter(el => el.hasAttribute("data-comparable")));
  const flagFields = fieldMap(dictionary.filter(el => el.hasAttribute("data-flag")));
  const nullableFields = fieldMap(dictionary.filter(el => el.hasAttribute("data-nullable")));
  const ops = new Map(Array.from(form.querySelectorAll("[data-op]"), el => [el.dataset.op, el]));
  const idsLabel = op => ops.get(op)?.dataset.idsLabel;
  const idFields = op => ops.get(op).dataset.idField.split(",");
  const isPresence = op => ops.get(op).hasAttribute("data-presence");
  const isFlag = op => ops.get(op).hasAttribute("data-flag");
  const fieldOptions = op => isFlag(op) ? flagFields : isPresence(op) ? nullableFields : comparableFields;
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
    refreshOutput();
    document.getElementById("studio-undo").disabled = !past.length;
    document.getElementById("studio-redo").disabled = !future.length;
  }
  function remember(before) {
    past.push(before);
    if (past.length > 40) past.shift();
    future.length = 0;
  }
  const output = document.getElementById("studio-output");
  function groupKeys() {
    if (model.group_by == null) return [];
    return Array.isArray(model.group_by) ? model.group_by : [model.group_by];
  }
  function setGroups(keys) {
    if (keys.length) model.group_by = keys.length === 1 ? keys[0] : keys;
    else delete model.group_by;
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
  function paintSelectors(container, grouping) {
    container.replaceChildren();
    const keys = grouping ? groupKeys() : pairs();
    const choices = grouping ? fields : pairOptions;
    const update = grouping ? setGroups : setPairs;
    const limit = Number(output.dataset.limit) - (grouping ? model.columns.length : groupKeys().length);
    const id = i => grouping ? (i ? "studio-group-by-" + i : "studio-group-by") : "studio-measure-" + i;
    // One extra selector offers only the fields still available.
    for (let i = 0; i <= keys.length && i < choices.size && i < limit; ++i) {
      const current = keys[i];
      const row = node("div");
      row.className = "studio-column";
      const caption = node("label", grouping
        ? (i ? label("thenBy") + " " + (i + 1) : label("groupBy"))
        : (current ? label("measure") + " " + (i + 1) : label("addMeasure")));
      const select = node("select");
      select.id = id(i);
      select.setAttribute("aria-describedby", grouping ? "studio-group-hint" : "studio-output-hint");
      if ((grouping && !i) || !current) select.add(new Option(label(grouping ? (i ? "addGroup" : "noGroup") : "addMeasure"), ""));
      // filterColumns supplies the choices for the empty Add measure selector.
      if (grouping || current) for (const [field, name] of choices) {
        if (current === field || !keys.includes(field)) select.add(new Option(name, field));
      }
      select.value = current ?? "";
      select.addEventListener("change", () => change(() => {
        const next = keys.slice();
        next[i] = select.value;
        update(select.value ? next : []);
      }, select.id));
      caption.append(select);
      row.append(caption);
      if (current) {
        const name = label(grouping ? "groupBy" : "measure") + " · " + choices.get(current);
        moveControls(row, keys, i, name, id, update);
        const remove = button(label("remove"), () => change(() => {
          update(keys.filter(key => key !== current));
        }, id(i)));
        remove.disabled = !grouping && keys.length === 1;
        remove.setAttribute("aria-label", label("remove") + " · " + name);
        row.append(remove);
      }
      container.append(row);
    }
  }
  const quantities = fieldMap(dictionary.filter(el => el.hasAttribute("data-quantity")));
  const measures = new Set();
  if (output) {
    document.getElementById("studio-measure-hint").hidden = !quantities.size;
    for (const option of output.querySelectorAll("[data-measure]")) {
      if (quantities.size) measures.add(option.value);
      else option.remove();
    }
  }
  const pairOptions = new Map();
  for (const option of output?.options ?? []) {
    if (!option.value || option.value === "by_column") continue;
    for (const [field, name] of measures.has(option.value) ? quantities : fields) {
      pairOptions.set(option.value + "." + field, option.textContent + " · " + name);
    }
  }
  function pairs() {
    return model.columns.map((field, i) => model.count[i] + "." + field);
  }
  function setPairs(items) {
    model.count = items.map(item => item.split(".")[0]);
    model.columns = items.map(item => item.split(".")[1]);
  }
  output?.addEventListener("change", () => change(() => {
    if (output.value === "by_column") {
      model.count = model.columns.map(() => model.count || "present");
      return;
    }
    model.columns = [...new Set(model.columns)];
    if (output.value) {
      model.count = output.value;
      if (measures.has(model.count)) {
        model.columns = model.columns.filter(field => quantities.has(field));
        if (!model.columns.length) model.columns.push(quantities.keys().next().value);
      }
    }
    else {
      delete model.count;
      delete model.group_by;
    }
  }, output.id));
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
    if (Array.isArray(model.count)) {
      const keys = pairs();
      const add = document.getElementById("studio-measure-" + keys.length);
      if (add) {
        add.options.length = 1;
        for (const [key, name] of pairOptions) {
          if (keys.includes(key) || !matches(key, name)) continue;
          add.add(new Option(name, key));
          count++;
        }
        add.disabled = !count;
        if (count) first = add;
      }
    } else {
      for (const input of columns.querySelectorAll("input:not(:checked)")) {
        const field = input.id.slice("column-".length);
        const row = input.closest(".studio-column");
        row.hidden = !matches(field, fields.get(field));
        if (!row.hidden && !input.disabled) {
          first ??= input;
          count++;
        }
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
    if (output) {
      output.value = Array.isArray(model.count) ? "by_column" : model.count ?? "";
      if (model.count) paintSelectors(document.getElementById("studio-group-keys"), true);
      document.getElementById("studio-group-controls").hidden = !model.count;
      document.getElementById("studio-summary").hidden = !model.count;
      document.getElementById("studio-detail-actions").hidden = Boolean(model.count);
    }
    syncDefinition();
    if (Array.isArray(model.count)) paintSelectors(columns, false);
    else paintColumns(columns);
    filterColumns();
    paintTree(focus);
  }
  function paintColumns(columns) {
    columns.replaceChildren();
    const available = measures.has(model.count) ? quantities : fields;
    for (const field of [...model.columns, ...Array.from(available.keys()).filter(f => !model.columns.includes(f))]) {
      const row = node("div");
      row.className = "studio-column";
      const fieldLabel = node("label");
      const input = node("input");
      input.type = "checkbox";
      const at = model.columns.indexOf(field);
      input.checked = at >= 0;
      input.disabled = at >= 0 ? model.columns.length === 1 : Boolean(output && model.columns.length + groupKeys().length >= Number(output.dataset.limit));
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
      else if (target?.matches("#studio-columns select:disabled") || target?.closest(".studio-column[hidden]")) columnSearch.focus();
      else target?.focus();
    }
  }
  function valid(tree, depth, count) {
    if (depth > 8 || ++count.n > 32 || !tree || typeof tree !== "object" || Object.keys(tree).length !== 1) return false;
    const [[op, arg]] = Object.entries(tree);
    if (idsLabel(op)) {
      const size = idFields(op).length;
      return size === 1 ? typeof arg === "string"
        : Array.isArray(arg) && arg.length === size && arg.every(id => typeof id === "string");
    }
    if (comparisons.has(op)) return fieldOptions(op).has(arg);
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
  const termSources = {
    language: {path:"idiomas", key:"languages"},
    role: {path:"funcoes", key:"roles"}
  };
  async function loadTerms(kind) {
    const {path, key} = termSources[kind];
    const response = await fetch("/equipe/relatorios/estudio/" + path, {cache:"no-store"});
    if (!response.ok) throw new Error();
    const data = await response.json();
    const locale = document.documentElement.lang || "en";
    const names = kind === "language" && typeof Intl.DisplayNames === "function"
      ? new Intl.DisplayNames(locale, {type:"language", fallback:"none"}) : null;
    const choices = data[key].map(({id, code, label}) => {
      const name = names?.of(code) || label;
      const title = name + " (" + code + ")";
      return {id, code, title, search:normalize(title + " " + label)};
    });
    const order = new Intl.Collator(locale);
    choices.sort((a,b) => order.compare(a.title,b.title));
    return {choices, limit:data.limit};
  }
  // Match padded codes without rewriting the operand or rounding large IDs.
  const normalizedId = value => value.trim().replace(/^0+(?=\d+$)/, "");
  function namedOperand(region, input, choices, update, single) {
    // Keep the active control in place across keyboard changes.
    function commit(value) {
      remember(JSON.stringify(model));
      input.value = value;
      update(value);
      syncDefinition();
    }
    if (single) {
      const caption = choices.cloneNode(true);
      const select = caption.querySelector("select");
      const sync = () => {
        select.value = normalizedId(input.value);
        if (select.selectedIndex < 0) select.selectedIndex = 0;
      };
      sync();
      input.addEventListener("input", sync);
      select.addEventListener("change", () => commit(select.value));
      region.append(caption);
      return;
    }
    const group = node("fieldset"), names = node("div"), status = node("p");
    names.className = "studio-palette";
    status.setAttribute("role", "status");
    group.append(node("legend", choices.dataset.listLabel), names, status);
    const values = () => input.value.split(",").map(value => value.trim()).filter(Boolean);
    const boxes = [];
    function sync() {
      const ids = values().map(normalizedId);
      const full = ids.length >= Number(choices.dataset.limit);
      for (const box of boxes) {
        box.checked = ids.includes(box.value);
        box.disabled = full && !box.checked;
      }
      status.textContent = full ? choices.dataset.limitText : "";
    }
    for (const option of choices.querySelectorAll("option:enabled")) {
      const box = node("input");
      box.type = "checkbox";
      box.value = option.value;
      boxes.push(box);
      const caption = node("label");
      caption.append(box, " " + option.textContent);
      names.append(caption);
      box.addEventListener("change", () => {
        const ids = values();
        const next = box.checked ? [...withoutPlaceholder(ids), box.value]
          : ids.filter(id => normalizedId(id) !== box.value);
        commit(next.join(", "));
        sync();
      });
    }
    sync();
    input.addEventListener("input", sync);
    region.append(group);
  }
  function withoutPlaceholder(ids) {
    return ids.length === 1 && ids[0] === ":value" ? [] : ids;
  }
  function operandPicker(region, input, position, update, kind, single) {
    const search = node("input");
    search.type = "search";
    search.autocomplete = "off";
    search.maxLength = Object.hasOwn(termSources, kind) ? 80 : 128;
    search.id = kind + "-" + position;
    const name = kind[0].toUpperCase() + kind.slice(1);
    const caption = node("label", label("find" + name) + " ");
    caption.append(search);
    const hint = node("p", label(kind + "Hint"));
    hint.className = "form-hint";
    hint.id = search.id + "-hint";
    search.setAttribute("aria-describedby", hint.id);
    const selected = node("div"), results = node("div"), status = node("p");
    selected.className = results.className = "studio-palette";
    results.id = search.id + "-results";
    search.setAttribute("aria-controls", results.id);
    status.setAttribute("role", "status");
    region.append(selected, caption, hint, results, status);
    // Keep SQLite IDs as decimal strings even beyond Number.MAX_SAFE_INTEGER.
    const ids = () => input.value.split(",").map(normalizedId).filter(Boolean);
    function commit(values, action, choice) {
      change(() => update(values.join(", ") || (single ? "" : ":value")), search.id);
      document.getElementById("studio-status").textContent = label(action + name) + " · " + choice.title;
    }
    function showSelected(choices) {
      const values = ids();
      selected.replaceChildren();
      for (const choice of choices) {
        if (!values.includes(choice.id)) continue;
        const remove = button(choice.title + " ×", () =>
          commit(ids().filter(id => id !== choice.id), "removed", choice));
        remove.setAttribute("aria-label", label("remove" + name) + " " + choice.title);
        selected.append(remove);
      }
    }
    function showMatches(matches, limit) {
      const values = ids();
      results.replaceChildren();
      if (!single && values.length >= limit) {
        status.textContent = label(kind + "Limit");
        return false;
      }
      const keep = single ? [] : withoutPlaceholder(values);
      for (const choice of matches) {
        results.append(button(choice.title, () => commit([...keep, choice.id], "added", choice)));
      }
      return true;
    }
    const picker = {search, results, status, ids, showSelected, showMatches};
    if (Object.hasOwn(termSources, kind)) termPicker(region, input, picker, kind, name);
    else headingPicker(region, input, picker, kind, name);
  }
  async function termPicker(region, input, {search, results, status, ids, showSelected, showMatches}, kind, name) {
    search.addEventListener("keydown", event => {
      if (event.key !== "Enter" || event.isComposing) return;
      event.preventDefault();
      results.querySelector("button")?.focus();
    });
    let data;
    try {
      termSources[kind].data ??= loadTerms(kind);
      data = await termSources[kind].data;
    } catch {
      termSources[kind].data = undefined;
      search.disabled = true;
      status.textContent = label(kind + "Unavailable");
      return;
    }
    if (!region.isConnected) return;
    function refresh() {
      const values = ids();
      const term = normalize(search.value);
      const matches = [];
      showSelected(data.choices);
      for (const choice of data.choices) {
        if (values.includes(choice.id)) continue;
        if (choice.code === term) matches.unshift(choice);
        else if (choice.search.includes(term)) matches.push(choice);
      }
      if (!showMatches(matches.slice(0, 8), data.limit)) return;
      status.textContent = matches.length > 8 ? label("more" + name + "s")
        : !matches.length && (term || !data.choices.length) ? label("no" + name) : "";
    }
    search.addEventListener("input", refresh);
    input.addEventListener("input", refresh);
    refresh();
  }
  const headingSources = {
    subject: {path:"assuntos", key:"subjects"},
    agent: {path:"agentes", key:"agents"}
  };
  async function loadHeadings(kind, query) {
    const {path, key} = headingSources[kind];
    const response = await fetch("/equipe/relatorios/estudio/" + path, {
      method:"POST", cache:"no-store",
      body:new URLSearchParams({csrf:form.elements.csrf.value, ...query})
    });
    if (!response.ok) throw new Error();
    const { [key]: headings, more, limit } = await response.json();
    const choices = headings.map(({id, heading}) => ({id, title:heading + " (#" + id + ")"}));
    return {choices, more, limit};
  }
  // A redraw builds every condition synchronously. Batch saved IDs by class:
  // primary and other credits share Agents, but a subject can have the same ID.
  const headingBatches = new Map();
  function selectedHeadings(kind, ids) {
    if (!headingBatches.has(kind)) {
      const values = new Set();
      const result = Promise.resolve().then(() => {
        headingBatches.delete(kind);
        return loadHeadings(kind, {ids:[...values].join(",")});
      });
      headingBatches.set(kind, {values, result});
    }
    const batch = headingBatches.get(kind);
    for (const id of ids) batch.values.add(id);
    return batch.result;
  }
  function headingPicker(region, input, {search, results, status, ids, showSelected, showMatches}, kind, name) {
    let request = 0;
    function clear() {
      request++;
      results.replaceChildren();
      status.textContent = "";
    }
    async function resolveSelected() {
      const value = input.value;
      const literals = ids().filter(id => /^[1-9]\d{0,18}$/.test(id));
      if (!literals.length) return;
      try {
        const data = await selectedHeadings(kind, literals);
        if (region.isConnected && input.value === value) showSelected(data.choices);
      } catch {
        if (input.value === value && !status.textContent) status.textContent = label(kind + "Unavailable");
      }
    }
    async function lookup(after) {
      const prefix = search.value.trim();
      if ([...prefix].length < 2) {
        status.textContent = label(kind + "Hint");
        search.focus();
        return;
      }
      const current = ++request;
      const origin = document.activeElement;
      status.textContent = label("loading" + name + "s");
      try {
        const data = await loadHeadings(kind, after ? {prefix, after} : {prefix});
        if (current !== request || !region.isConnected) return;
        const focus = document.activeElement === origin;
        const values = ids();
        const matches = data.choices.filter(choice => !values.includes(choice.id));
        if (showMatches(matches, data.limit)) {
          if (data.more) {
            const last = data.choices.at(-1).id;
            results.append(button(label("next" + name + "s"), () => lookup(last)));
          }
          status.textContent = results.childElementCount ? "" : label("no" + name);
        }
        if (focus) (results.querySelector("button") || search).focus();
      } catch {
        if (current === request) status.textContent = label(kind + "Unavailable");
      }
    }
    results.before(button(label("search" + name + "s"), () => lookup()));
    search.addEventListener("keydown", event => {
      if (event.key !== "Enter" || event.isComposing) return;
      event.preventDefault();
      lookup();
    });
    search.addEventListener("input", clear);
    input.addEventListener("input", () => { clear(); showSelected([]); });
    input.addEventListener("change", resolveSelected);
    resolveSelected();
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
      if (idsLabel(operator)) {
        const sameField = ops.get(op)?.dataset.idField === ops.get(operator).dataset.idField;
        const targets = idFields(operator);
        const initial = targets.length === 1 ? ":value" : targets.map(() => "");
        set({[operator]:sameField ? arg : initial});
      } else if (operator === "not") set({not:tree || leaf()});
      else if (operator === "and" || operator === "or") set({[operator]:[tree || leaf(), leaf()]});
      else {
        const options = fieldOptions(operator);
        const fallback = options.has(form.dataset.defaultField) ? form.dataset.defaultField : options.keys().next().value;
        set({[operator]:compareField.value || (options.has(arg) ? arg : fallback)});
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
      for (const [f, title] of fieldOptions(op)) select.add(new Option(title, f, false, f === arg));
      select.addEventListener("change", () => change(() => set({[op]:select.value}), select.id));
      region.append(select, " " + comparisons.get(op) + (isPresence(op) || isFlag(op) ? "" : " :value"));
    } else if (idsLabel(op)) {
      const targets = idFields(op);
      const single = targets.length > 1;
      if (single) region.append(node("p", idsLabel(op)));
      targets.forEach((field, index) => {
        const kind = field.replace(/_id$/, "");
        const input = node("input");
        input.type = "text";
        input.maxLength = single ? 19 : 384;
        input.value = single ? arg[index] : arg;
        const update = value => {
          if (single) arg[index] = value;
          else set({[op]:value});
        };
        if (Object.hasOwn(termSources, kind) || Object.hasOwn(headingSources, kind)) {
          operandPicker(region, input, position, update, kind, single);
        }
        const caption = node("label", (single ? label(field) : idsLabel(op)) + " ");
        caption.append(input);
        region.append(caption);
        const choices = labels.querySelector('[data-choices-for="' + field + '"]');
        if (choices) namedOperand(region, input, choices, update, single);
        // A first keystroke can evict the oldest undo step and clear pending redo.
        // Keep both stacks until the field loses focus or the edit is reverted.
        let session;
        input.addEventListener("blur", () => {session = null;});
        input.addEventListener("input", () => {
          if (!session) {
            session = {before:JSON.stringify(model), past:past.slice(), future:future.slice()};
            remember(session.before);
          }
          update(input.value);
          if (JSON.stringify(model) === session.before) {
            past.splice(0, past.length, ...session.past);
            future.splice(0, future.length, ...session.future);
            session = null;
          }
          syncDefinition();
        });
      });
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
  for (const [field, title] of fields) {
    if (comparableFields.has(field) || nullableFields.has(field) || flagFields.has(field)) {
      compareField.add(new Option(title, field));
    }
  }
  function filterOperators() {
    const term = normalize(search.value);
    const field = compareField.value;
    for (const [op, el] of ops) {
      const eligible = !field || (comparisons.has(op) && fieldOptions(op).has(field));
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
  function mode() {
    form.querySelector("[data-blocks]").hidden = form.elements.mode.value !== "blocks";
    const sql = form.querySelector("[data-sql]");
    if (sql) sql.hidden = form.elements.mode.value !== "sql";
  }
  form.elements.mode.addEventListener("change", mode);
  mode();
  try {
    model = JSON.parse(form.elements.definition.value);
    if (model.version !== Number(form.dataset.sourceVersion) || !Array.isArray(model.columns) || !model.columns.length ||
        !model.columns.every(f => fields.has(f)) || (model.filter !== null && !valid(model.filter, 1, {n:0}))) throw new Error();
    if (output && model.columns.length + groupKeys().length > Number(output.dataset.limit)) throw new Error();
    if (Array.isArray(model.count)) {
      if (model.count.length !== model.columns.length || !model.count.every(op => typeof op === "string") ||
          new Set(pairs()).size !== model.columns.length || !pairs().every(pair => pairOptions.has(pair))) throw new Error();
    } else {
      if (new Set(model.columns).size !== model.columns.length) throw new Error();
      if (model.count != null && !Array.from(output?.options ?? []).some(o => o.value && o.value !== "by_column" && o.value === model.count)) throw new Error();
    }
    const keys = groupKeys();
    if (keys.length && (!model.count || new Set(keys).size !== keys.length || !keys.every(f => fields.has(f)))) throw new Error();
    if (measures.has(model.count) && !model.columns.every(f => quantities.has(f))) throw new Error();
    filterOperators(); choose(selected); paint();
    document.getElementById("studio-blocks").hidden = false;
  } catch {
    document.getElementById("studio-status").textContent = label("invalid");
  }
  // The initial paint serializes the block model, normalizing JSON whitespace.
  baseline = drafts.map(control => control.value);
})();
