// SPDX-License-Identifier: GPL-3.0-or-later
// Native form controls expose the same expression tree to pointer and keyboard.
(() => {
  "use strict";
  const form = document.getElementById("report-editor");
  if (!form) return;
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
  const integerFields = fieldMap(dictionary.filter(el => el.hasAttribute("data-integer")));
  const nullableFields = fieldMap(dictionary.filter(el => el.hasAttribute("data-nullable")));
  const ops = new Map(Array.from(form.querySelectorAll("[data-op]"), el => [el.dataset.op, el]));
  const idsLabel = op => ops.get(op)?.dataset.idsLabel;
  const isPresence = op => ops.get(op).hasAttribute("data-presence");
  const fieldOptions = op => isPresence(op) ? nullableFields : integerFields;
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
    document.getElementById("studio-undo").disabled = !past.length;
    document.getElementById("studio-redo").disabled = !future.length;
  }
  function remember(before) {
    past.push(before);
    if (past.length > 40) past.shift();
    future.length = 0;
  }
  function paint(focus) {
    syncDefinition();
    const columns = document.getElementById("studio-columns");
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
      for (const [offset, key] of [[-1,"up"],[1,"down"]]) {
        const dest = at + offset;
        const control = button(label(key), () => change(() => {
          model.columns.splice(dest, 0, model.columns.splice(at, 1)[0]);
        }, "column-" + field));
        control.disabled = at < 0 || dest < 0 || dest >= model.columns.length;
        control.setAttribute("aria-label", label(key) + " · " + fields.get(field));
        row.append(control);
      }
      columns.append(row);
    }
    document.getElementById("studio-tree").replaceChildren(socket(model.filter, [], v => {model.filter = v;}, () => {model.filter = null;}));
    if (focus) document.getElementById(focus)?.focus();
  }
  function valid(tree, depth, count) {
    if (depth > 8 || ++count.n > 32 || !tree || typeof tree !== "object" || Object.keys(tree).length !== 1) return false;
    const [[op, arg]] = Object.entries(tree);
    if (idsLabel(op)) return typeof arg === "string";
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
    remember(before);
    paint(focus);
  }
  let languages;
  async function loadLanguages() {
    const response = await fetch("/equipe/relatorios/estudio/idiomas", {cache:"no-store"});
    if (!response.ok) throw new Error();
    const data = await response.json();
    const locale = document.documentElement.lang || "en";
    const names = typeof Intl.DisplayNames === "function"
      ? new Intl.DisplayNames(locale, {type:"language", fallback:"none"}) : null;
    const choices = data.languages.map(({id, code, label}) => {
      const name = names?.of(code) || label;
      const title = name + " (" + code + ")";
      return {id, code, title, search:normalize(title + " " + label)};
    });
    const order = new Intl.Collator(locale);
    choices.sort((a,b) => order.compare(a.title,b.title));
    return {choices, limit:data.limit};
  }
  async function languagePicker(region, input, position, update) {
    const search = node("input");
    search.type = "search";
    search.autocomplete = "off";
    search.maxLength = 80;
    search.id = "language-" + position;
    const caption = node("label", label("findLanguage") + " ");
    caption.append(search);
    const hint = node("p", label("languageHint"));
    hint.className = "form-hint";
    hint.id = search.id + "-hint";
    search.setAttribute("aria-describedby", hint.id);
    const selected = node("div"), results = node("div"), status = node("p");
    selected.className = results.className = "studio-palette";
    results.id = search.id + "-results";
    search.setAttribute("aria-controls", results.id);
    status.setAttribute("role", "status");
    region.append(selected, caption, hint, results, status);
    search.addEventListener("keydown", event => {
      if (event.key !== "Enter" || event.isComposing) return;
      event.preventDefault();
      results.querySelector("button")?.focus();
    });
    let data;
    try {
      languages ??= loadLanguages();
      data = await languages;
    } catch {
      languages = undefined;
      search.disabled = true;
      status.textContent = label("languageUnavailable");
      return;
    }
    if (!region.isConnected) return;
    function commit(ids, action, choice) {
      change(() => update(ids.join(", ") || ":value"), search.id);
      document.getElementById("studio-status").textContent = label(action) + " · " + choice.title;
    }
    function refresh() {
      // Keep IDs as decimal strings, including IDs beyond Number.MAX_SAFE_INTEGER.
      const ids = input.value.split(",").map(s => s.trim().replace(/^0+(?=\d+$)/, "")).filter(Boolean);
      const term = normalize(search.value);
      const matches = [];
      selected.replaceChildren();
      for (const choice of data.choices) {
        if (ids.includes(choice.id)) {
          const remove = button(choice.title + " ×", () =>
            commit(ids.filter(id => id !== choice.id), "removedLanguage", choice));
          remove.setAttribute("aria-label", label("removeLanguage") + " " + choice.title);
          selected.append(remove);
        } else if (choice.code === term) matches.unshift(choice);
        else if (choice.search.includes(term)) matches.push(choice);
      }
      results.replaceChildren();
      if (ids.length >= data.limit) {
        status.textContent = label("languageLimit");
        return;
      }
      const keep = ids.length === 1 && ids[0] === ":value" ? [] : ids;
      for (const choice of matches.slice(0, 8)) {
        results.append(button(choice.title, () => commit([...keep, choice.id], "addedLanguage", choice)));
      }
      status.textContent = matches.length > 8 ? label("moreLanguages")
        : !matches.length && (term || !data.choices.length) ? label("noLanguage") : "";
    }
    search.addEventListener("input", refresh);
    input.addEventListener("input", refresh);
    refresh();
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
        set({[operator]:sameField ? arg : ":value"});
      } else if (operator === "not") set({not:tree || leaf()});
      else if (operator === "and" || operator === "or") set({[operator]:[tree || leaf(), leaf()]});
      else {
        const options = fieldOptions(operator);
        const fallback = options.has(form.dataset.defaultField) ? form.dataset.defaultField : options.keys().next().value;
        set({[operator]:options.has(arg) ? arg : fallback});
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
      region.append(select, " " + comparisons.get(op) + (isPresence(op) ? "" : " :value"));
    } else if (idsLabel(op)) {
      const input = node("input");
      input.type = "text";
      input.maxLength = 384;
      input.value = arg;
      if (ops.get(op).dataset.idField === "language_id") {
        languagePicker(region, input, position, value => set({[op]:value}));
      }
      const caption = node("label", idsLabel(op) + " ");
      caption.append(input);
      region.append(caption);
      // Keep focus and make one undo step for this editing session.
      let edited = false;
      input.addEventListener("blur", () => {edited = false;});
      input.addEventListener("input", () => {
        if (!edited) remember(JSON.stringify(model));
        edited = true;
        set({[op]:input.value});
        syncDefinition();
      });
    } else if (op === "not") region.append(socket(arg, [...path, 0], v => {tree.not = v;}, remove));
    else if (op === "and" || op === "or") arg.forEach((p, i) => region.append(socket(p, [...path, i], v => {arg[i] = v;}, () => set(arg[1 - i]))));
    region.addEventListener("dragover", e => {e.preventDefault(); e.stopPropagation();});
    region.addEventListener("drop", e => {
      e.preventDefault(); e.stopPropagation();
      const operator = e.dataTransfer.getData("application/x-elzevir-predicate");
      if (ops.has(operator)) apply(operator);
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
  const normalize = text => text.trim().toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
  search.addEventListener("input", () => {
    const term = normalize(search.value);
    for (const [op, el] of ops) {
      el.hidden = !normalize(el.textContent).includes(term) && comparisons.get(op)?.toLowerCase() !== term;
    }
    searchStatus.textContent = form.querySelector("[data-op]:not([hidden])") ? "" : searchStatus.dataset.empty;
    updateApplyButtons();
  });
  search.addEventListener("keydown", event => {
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
    if (model.version !== Number(form.dataset.sourceVersion) || !Array.isArray(model.columns) || !model.columns.length || new Set(model.columns).size !== model.columns.length ||
        !model.columns.every(f => fields.has(f)) || (model.filter !== null && !valid(model.filter, 1, {n:0}))) throw new Error();
    choose(selected); paint();
    document.getElementById("studio-blocks").hidden = false;
  } catch {
    document.getElementById("studio-status").textContent = label("invalid");
  }
})();
