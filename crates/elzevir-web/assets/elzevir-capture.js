// SPDX-License-Identifier: GPL-3.0-or-later
// A transcription stays separate from the new family's unsaved field values.
import { fitPhotos } from "/static/elzevir-photos.js";

export function closePhotos(form) {
  const station = form.querySelector(".photo-station:not([hidden])");
  if (!station) return;
  // A pending discard already has the operator's confirmation.
  const back = station.querySelector("[data-reading]:not([inert]) [data-comparison]:not([hidden]) [data-return]");
  if (back) return back.click();
  station.hidden = true;
  showReading(station, null);
  station.querySelector("input").value = "";
  for (const part of form.querySelectorAll(".form-index, .form-part, .form-actions, .draft-tools")) part.hidden = false;
  form.querySelector('[data-action="photo-open"]').focus();
}

function showReading(station, reading) {
  clearComparison(station);
  const result = station.querySelector("[data-reading]");
  const link = station.querySelector("[data-preview]");
  link.hidden = !reading?.url;
  if (link.hidden) link.removeAttribute("href");
  else link.href = reading.url;
  station.querySelector("[data-upload]").hidden = Boolean(reading);
  if (!link.hidden) reading = null;
  result.hidden = !reading;
  result.dataset.reading = reading?.id ?? "";
  const lookup = station.querySelector("[data-lookup]");
  const choices = lookup.querySelector("[data-choices]");
  const page = lookup.querySelector("[data-candidates]");
  page.hidden = true;
  page.replaceChildren();
  choices.replaceChildren();
  lookup.hidden = !reading?.lookup || !reading.isbns.length;
  if (!lookup.hidden) reading.isbns.forEach((isbn, position) => {
    const button = appendText(choices, "button", lookup.dataset.check + " " + isbn);
    button.type = "button";
    button.addEventListener("click", () => requestPage(station, button, encodeURIComponent(reading.id) + "/isbn/" + position));
  });
  for (const field of result.querySelectorAll("[data-field]")) {
    const value = reading?.[field.dataset.field];
    field.textContent = Array.isArray(value) ? value.join(" · ") : value ?? "";
    field.hidden = !field.textContent;
    field.previousElementSibling.hidden = field.hidden;
  }
}

function expireReview(station) {
  showReading(station, null);
  station.querySelector('[role="status"]').textContent = station.dataset.stale;
  station.querySelector('[data-action="photo-back"]').focus();
}

function dailyLimit(response) {
  return response.status === 429 && response.headers.get("x-elzevir-limit") === "daily";
}

export async function photoAction(form, action) {
  const station = form.querySelector(".photo-station");
  const file = station.querySelector("input");
  const status = station.querySelector('[role="status"]');
  const discard = station.querySelector('[data-action="photo-discard"]');
  const read = station.querySelector('[data-action="photo-read"]');
  const back = station.querySelector('[data-action="photo-back"]');
  if (action === "photo-open") {
    for (const part of form.querySelectorAll(".form-index, .form-part, .form-actions, .draft-tools")) part.hidden = true;
    station.hidden = false;
    back.focus();
  }
  if (read.disabled) return;
  const discarding = action === "photo-discard";
  if (discarding && !leaveChoices(station)) return;
  const result = station.querySelector("[data-reading]");
  station.removeAttribute("data-daily-exhausted");
  let url = station.dataset.url;
  const options = {
    headers: { "x-elzevir-csrf": form.closest(".catalog").dataset.csrf },
    cache: "no-store", mode: "same-origin", redirect: "error",
  };
  if (action === "photo-read") {
    if (!file.reportValidity()) return;
    // Keep Escape inside the form when the initiating control becomes disabled.
    if ([read, file].includes(document.activeElement)) back.focus();
    read.disabled = file.disabled = true;
    status.textContent = station.dataset.wait;
    const files = file.files.length > 3 ? [...file.files] : await fitPhotos([...file.files]);
    read.disabled = file.disabled = false;
    status.textContent = "";
    // Back was pressed while the photographs were prepared: nothing goes.
    if (station.hidden || !station.isConnected) return;
    const bytes = files.reduce((total, photo) => total + photo.size, 0);
    const limit = 2 * 1024 * 1024;
    if (files.length > 3 || files.some(photo => photo.size > limit) || bytes > 2 * limit) {
      status.textContent = station.dataset.invalid;
      file.focus();
      return;
    }
    options.method = "POST";
    options.body = new FormData();
    for (const photo of files) options.body.append("photo", photo, "page.jpg");
    file.value = "";
  } else if (discarding) {
    url += "/" + encodeURIComponent(result.dataset.reading) + "/descartar";
    options.method = "POST";
  }
  // Keep Escape inside the form when the initiating control becomes disabled.
  if ([read, discard, file].includes(document.activeElement)) back.focus();
  // Freeze only the review. Back and the live status stay available.
  result.inert = discarding;
  read.disabled = discard.disabled = file.disabled = true;
  status.textContent = station.dataset.wait;
  try {
    const response = await fetch(url, options);
    if (!response.ok) {
      const reason = { 409: "stale", 413: "invalid", 422: "invalid", 429: "busy" }[response.status];
      const exhausted = dailyLimit(response);
      station.toggleAttribute("data-daily-exhausted", exhausted);
      // The server names the limit reached, its value and where it is set.
      // So does the provider of AI that refused the key, has no credit or did not answer.
      const told = exhausted || response.headers.get("x-elzevir-reason") === "provider";
      status.textContent = told ? await response.text() : station.dataset[reason ?? "failed"];
      if ([401, 403, 409].includes(response.status)) showReading(station, null);
      return;
    }
    const reading = response.status === 204 ? null : await response.json();
    if (!station.hidden) showReading(station, reading);
    status.textContent = "";
  } catch {
    status.textContent = station.dataset.failed;
  } finally {
    result.inert = false;
    read.disabled = discard.disabled = file.disabled = false;
    if (!station.hidden && station.isConnected && document.activeElement === back) {
      const link = station.querySelector("[data-preview]:not([hidden])");
      (link ?? (result.hidden ? file : result)).focus();
    }
  }
}

function appendText(parent, tag, text = "") {
  const node = document.createElement(tag);
  node.textContent = text;
  parent.append(node);
  return node;
}

function leaveChoices(station) {
  const picks = station.querySelector("[data-picks]");
  // Changing the choice hides replacement rows without deleting their text.
  const edits = picks.querySelectorAll("fieldset > select, fieldset input, [data-property=languages] select");
  // A property that neither side has starts as left out: that is no choice of anybody's.
  return ![...edits].some(control => control.value !== (control.dataset.start ?? "")) || window.confirm(picks.dataset.discard);
}

const pendingSuggestions = new WeakMap();

function clearComparison(station) {
  station.removeAttribute("data-daily-exhausted");
  const panel = station.querySelector("[data-comparison]");
  panel.hidden = true;
  panel.querySelector("tbody").replaceChildren();
  const picks = panel.querySelector("[data-picks]");
  pendingSuggestions.get(picks)?.abort();
  pendingSuggestions.delete(picks);
  picks.hidden = true;
  picks.oninput = null;
  picks.replaceChildren();
  panel.querySelector("[data-origin]").textContent = "";
  panel.querySelector("[data-return]").onclick = null;
}

function showComparison(station, page, opener, data) {
  const panel = station.querySelector("[data-comparison]");
  const body = panel.querySelector("tbody");
  panel.querySelector("[data-origin]").textContent = data.origin;
  for (const field of data.fields) {
    const row = appendText(body, "tr");
    appendText(row, "th", field.name).scope = "row";
    for (const values of [field.photo, field.edition]) {
      const cell = appendText(row, "td", values.length ? "" : "—");
      for (const value of values) appendText(cell, "div", value);
      if (field.suggested && values.length && values === field.photo) appendText(cell, "small", panel.querySelector("[data-picks]").dataset.suggestion);
    }
    appendText(row, "td", field.status);
  }
  if (data.comparison) fieldChoices(station, panel.querySelector("[data-picks]"), data);
  panel.querySelector("[data-return]").onclick = () => {
    if (!leaveChoices(station)) return;
    clearComparison(station);
    page.hidden = false;
    opener.focus();
  };
  page.hidden = true;
  panel.hidden = false;
  panel.focus();
}

function showCandidates(station, page, labels, data) {
  function offer(line, selection) {
    const description = line.textContent;
    const button = appendText(line, "button", labels.compare);
    button.type = "button";
    button.setAttribute("aria-label", labels.compare + " · " + description);
    button.addEventListener("click", () => requestPage(station, button, encodeURIComponent(data.page) + "/comparar", selection));
  }
  page.replaceChildren();
  appendText(page, "h4", labels.local + " · " + data.isbn);
  if (!data.local.length) appendText(page, "p", labels.empty);
  const list = appendText(page, "ul");
  for (const [position, item] of data.local.entries()) {
    const line = appendText(list, "li", item.title + " (#" + item.id + ")");
    offer(line, { kind: "local", position });
  }
  if (data.more) appendText(page, "p", labels.more);
  for (const [index, source] of data.sources.entries()) {
    appendText(page, "h4", source.name + " · " + source.status);
    if (source.skipped) appendText(page, "p", labels.skipped + " " + source.skipped);
    if (source.missing) appendText(page, "p", labels.missing + " " + source.missing);
    if (!source.records?.length) continue;
    const records = appendText(page, "ol");
    for (const [position, item] of source.records.entries()) {
      const line = appendText(records, "li");
      appendText(line, "strong", item.evidence);
      appendText(line, "div", [item.title, item.author, item.edition, item.publication,
        item.isbns.join(", ")].filter(Boolean).join(" · "));
      if (item.selectable) offer(line, { kind: "source", source: index, position });
    }
  }
  page.hidden = false;
  page.focus();
}

async function requestPage(station, button, path, selection) {
  const lookup = station.querySelector("[data-lookup]");
  const page = lookup.querySelector("[data-candidates]");
  const status = station.querySelector('[role="status"]');
  const buttons = lookup.querySelectorAll("button");
  const headers = { "x-elzevir-csrf": station.closest(".catalog").dataset.csrf };
  if (selection) headers["Content-Type"] = "application/json";
  const failure = selection ? lookup.dataset.retry : lookup.dataset.failed;
  // Closing, discarding or resuming the reading replaces the initiating button.
  const current = () => button.isConnected && !station.querySelector('[data-action="photo-discard"]').disabled;
  if (!current() || !leaveChoices(station)) return;
  clearComparison(station);
  if (!selection) page.hidden = true;
  status.textContent = selection ? lookup.dataset.comparing : lookup.dataset.searching;
  status.tabIndex = -1;
  status.focus();
  let focusAfter;
  for (const choice of buttons) choice.disabled = true;
  try {
    const response = await fetch(station.dataset.url + "/" + path, {
      method: "POST", mode: "same-origin", redirect: "error", cache: "no-store",
      headers, body: JSON.stringify(selection),
    });
    const data = response.ok ? await response.json() : null;
    if (!current()) return;
    if (data) {
      status.textContent = "";
      if (selection) showComparison(station, page, button, data);
      else showCandidates(station, page, lookup.dataset, data);
    } else if (selection && [409, 422].includes(response.status)) {
      status.textContent = lookup.dataset.unavailable;
      if (response.status === 409) {
        page.hidden = true;
        page.replaceChildren();
        focusAfter = lookup.querySelector("[data-choices] button");
      }
    } else if ([401, 403, 409].includes(response.status)) {
      showReading(station, null);
      status.textContent = station.dataset.stale;
      station.querySelector("input").focus();
    } else {
      status.textContent = response.status === 429 ? station.dataset.busy : failure;
    }
  } catch {
    if (current()) status.textContent = failure;
  } finally {
    for (const choice of buttons) choice.disabled = false;
    if (focusAfter) focusAfter.focus();
    else if (current() && status.textContent) button.focus();
  }
}

function actionButton(parent, text, run) {
  const button = appendText(parent, "button", text);
  button.type = "button";
  button.onclick = run;
  return button;
}

// One choice covers an entire ordered property. Only replacements carry values.
function propertyChoice(parent, field, data, labels, invalidate) {
  const group = appendText(parent, "fieldset");
  group.dataset.property = field.property;
  appendText(group, "legend", field.name);
  const choice = appendText(group, "select");
  choice.setAttribute("aria-label", field.name);
  choice.add(new Option(labels.choose, ""));
  if (field.photo.length) choice.add(new Option(field.suggested ? labels.suggestion : labels.photo, "photograph"));
  if (field.edition.length) choice.add(new Option(data.origin, "edition"));
  choice.add(new Option(labels.replace, "replace"));
  const list = ["contributions", "isbns", "languages"].includes(field.property);
  if (field.optional) choice.add(new Option(labels.leave, "omit"));
  else if (list) choice.add(new Option(labels.omit, "omit"));
  if (field.optional && !field.photo.length && !field.edition.length) choice.value = choice.dataset.start = "omit";
  const edit = appendText(group, "div");
  edit.hidden = true;
  const rows = appendText(edit, "div");
  function add() {
    invalidate();
    const row = appendText(rows, "div");
    row.className = "draft-query";
    if (field.property === "contributions") {
      const kind = appendText(row, "select");
      kind.setAttribute("aria-label", labels.kind);
      for (const [value, name] of data.kinds) kind.add(new Option(name, value));
    }
    const input = appendText(row, field.property === "languages" ? "select" : "input");
    if (field.property === "languages") {
      input.add(new Option(labels.choose, ""));
      for (const [value, name] of data.languages) input.add(new Option(name, value));
    } else input.type = "text";
    input.setAttribute("aria-label", field.name);
    if (list) actionButton(row, labels.remove, () => {
      invalidate();
      row.remove();
      (rows.querySelector("input, select") ?? edit.querySelector("button")).focus();
    });
    input.focus();
  }
  if (list) actionButton(edit, labels.add, add);
  choice.onchange = () => {
    edit.hidden = choice.value !== "replace";
    if (!edit.hidden && !rows.childElementCount) add();
  };
  return () => {
    if (!choice.value) { choice.focus(); return null; }
    if (choice.value !== "replace") return choice.value;
    const values = [...rows.children].map(row => {
      const controls = [...row.querySelectorAll("select, input")].map(control => control.value);
      return controls.length > 1 ? controls : controls[0];
    });
    return { replace: list ? values : values[0] };
  };
}

// Keep edits in place while waiting. A suggestion is an additional choice, never a default.
function offerSuggestions(station, picks, data, prepare, invalidate) {
  const labels = picks.dataset;
  const box = document.createElement("div");
  picks.prepend(box);
  appendText(box, "p", labels.notice + " " + data.suggest + ".");
  const ask = actionButton(box, labels.ask, async () => {
    invalidate();
    ask.disabled = prepare.disabled = true;
    status.textContent = labels.asking;
    status.focus();
    const controller = new AbortController();
    pendingSuggestions.set(picks, controller);
    try {
      const url = station.dataset.url + "/" + encodeURIComponent(data.comparison) + "/sugerir";
      const response = await fetch(url, {
        method: "POST", mode: "same-origin", cache: "no-store", redirect: "error",
        headers: { "x-elzevir-csrf": station.closest(".catalog").dataset.csrf },
        signal: controller.signal,
      });
      const result = response.ok ? await response.json() : null;
      if (!ask.isConnected || controller.signal.aborted) return;
      if (dailyLimit(response)) {
        station.setAttribute("data-daily-exhausted", "");
        status.textContent = await response.text();
      } else if (response.status === 429) {
        ask.disabled = false;
        status.textContent = station.dataset.busy;
      } else if ([401, 403].includes(response.status)) {
        expireReview(station);
      } else if (!result) {
        // A consumed suggestion (409) can still leave a valid manual comparison.
        status.textContent = response.status === 409 ? station.dataset.stale : labels.unavailable;
      } else {
        let found = false;
        for (const group of picks.querySelectorAll("fieldset")) {
          const values = result[group.dataset.property];
          if (!values?.length) continue;
          appendText(group, "strong", labels.suggestion);
          for (const value of values) appendText(group, "div", value);
          group.querySelector("select").add(new Option(labels.suggestion, "suggestion"));
          found = true;
        }
        status.textContent = found ? labels.review : labels.empty;
      }
    } catch {
      status.textContent = labels.unavailable;
    } finally {
      if (ask.disabled) ask.remove();
      prepare.disabled = false;
      if (pendingSuggestions.get(picks) === controller) pendingSuggestions.delete(picks);
    }
  });
  const status = appendText(box, "p");
  status.setAttribute("role", "status");
  status.tabIndex = -1;
}

function fieldChoices(station, picks, data) {
  const labels = picks.dataset;
  const selectors = data.fields.map(field => [field.property, propertyChoice(picks, field, data, labels, invalidate)]);
  // Takes only what nobody has to judge. A property that differs stays open, and so does a
  // value that the model judged and no edition confirms.
  if (data.fields.some(field => field.optional)) actionButton(picks, labels.agreeing, () => {
    invalidate();
    let open = null;
    for (const field of data.fields) {
      const choice = picks.querySelector(`[data-property="${field.property}"] > select`);
      if (choice.value) continue;
      const judged = field.suggested && !field.edition.length;
      if (field.differs || judged) open ??= choice;
      else if (field.photo.length) choice.value = "photograph";
      else if (field.edition.length) choice.value = "edition";
      else open ??= choice;
    }
    status.textContent = open ? labels.remaining : labels.ready;
    (open ?? prepare).focus();
  });
  const prepare = actionButton(picks, labels.prepare, () => {
    const choose = {};
    for (const [key, read] of selectors) {
      const value = read();
      if (!value) { status.textContent = labels.choose; return; }
      choose[key] = value;
    }
    submit({ choose });
  });
  const matches = appendText(picks, "div");
  const status = appendText(picks, "p");
  status.setAttribute("role", "status");
  function invalidate() { matches.replaceChildren(); status.textContent = ""; }
  if (data.suggest) offerSuggestions(station, picks, data, prepare, invalidate);
  picks.oninput = invalidate;
  picks.hidden = false;

  async function submit(body) {
    const buttons = station.querySelectorAll("[data-lookup] button, [data-picks] select, [data-picks] input");
    const current = () => prepare.isConnected && !station.querySelector('[data-action="photo-discard"]').disabled;
    for (const item of buttons) item.disabled = true;
    status.textContent = station.dataset.wait;
    status.tabIndex = -1;
    status.focus();
    try {
      const response = await fetch(station.dataset.url + "/" + encodeURIComponent(data.comparison) + "/previa", {
        method: "POST", mode: "same-origin", cache: "no-store", redirect: "error",
        headers: { "Content-Type": "application/json", "x-elzevir-csrf": station.closest(".catalog").dataset.csrf },
        body: JSON.stringify(body),
      });
      const result = response.ok ? await response.json() : null;
      if (!current()) return;
      matches.replaceChildren();
      if (result?.url) {
        showReading(station, result);
        station.querySelector("[data-preview]").focus();
      } else if (result) {
        status.textContent = "";
        appendText(matches, "h4", labels.matches);
        const list = appendText(matches, "ul");
        for (const item of result.matches) appendText(list, "li", item.title + " (#" + item.id + ")");
        actionButton(matches, labels.distinct, () => submit({ distinct: result.decision }));
        matches.tabIndex = -1;
        matches.focus();
      } else if ([401, 403, 409].includes(response.status)) {
        expireReview(station);
      } else {
        status.textContent = [413, 422].includes(response.status) ? labels.invalid :
          response.status === 429 ? station.dataset.busy : labels.failed;
      }
    } catch {
      if (current()) status.textContent = labels.failed;
    } finally {
      for (const item of buttons) item.disabled = false;
    }
  }
}
