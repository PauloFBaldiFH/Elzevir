// SPDX-License-Identifier: GPL-3.0-or-later
// A transcription stays separate from the new family's unsaved field values.
export function closePhotos(form) {
  const station = form.querySelector(".photo-station:not([hidden])");
  if (!station) return;
  const back = station.querySelector("[data-comparison]:not([hidden]) [data-return]");
  if (back) return back.click();
  station.hidden = true;
  showReading(station, null);
  station.querySelector("input").value = "";
  for (const part of form.querySelectorAll(".form-part, .form-actions, .draft-tools")) part.hidden = false;
  form.querySelector('[data-action="photo-open"]').focus();
}

function showReading(station, reading) {
  clearComparison(station);
  const result = station.querySelector("[data-reading]");
  station.querySelector("[data-upload]").hidden = Boolean(reading);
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

export async function photoAction(form, action) {
  const station = form.querySelector(".photo-station");
  const file = station.querySelector("input");
  const status = station.querySelector('[role="status"]');
  const discard = station.querySelector('[data-action="photo-discard"]');
  const read = station.querySelector('[data-action="photo-read"]');
  if (action === "photo-open") {
    for (const part of form.querySelectorAll(".form-part, .form-actions, .draft-tools")) part.hidden = true;
    station.hidden = false;
    station.querySelector('[data-action="photo-back"]').focus();
  }
  if (read.disabled) return;
  let url = station.dataset.url;
  const options = {
    headers: { "x-elzevir-csrf": form.closest(".catalog").dataset.csrf },
    cache: "no-store", mode: "same-origin", redirect: "error",
  };
  if (action === "photo-read") {
    if (!file.reportValidity()) return;
    const files = [...file.files];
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
  } else if (action === "photo-discard") {
    const id = station.querySelector("[data-reading]").dataset.reading;
    url += "/" + encodeURIComponent(id) + "/descartar";
    options.method = "POST";
  }
  read.disabled = discard.disabled = file.disabled = true;
  status.textContent = station.dataset.wait;
  try {
    const response = await fetch(url, options);
    if (!response.ok) {
      const reason = { 409: "stale", 413: "invalid", 422: "invalid", 429: "busy" }[response.status];
      status.textContent = station.dataset[reason ?? "failed"];
      if ([401, 403, 409].includes(response.status)) showReading(station, null);
      return;
    }
    const reading = response.status === 204 ? null : await response.json();
    if (!station.hidden) showReading(station, reading);
    status.textContent = "";
  } catch {
    status.textContent = station.dataset.failed;
  } finally {
    read.disabled = discard.disabled = file.disabled = false;
    if (!station.hidden && station.isConnected) {
      const result = station.querySelector("[data-reading]");
      (result.hidden ? file : result).focus();
    }
  }
}

function appendText(parent, tag, text = "") {
  const node = document.createElement(tag);
  node.textContent = text;
  parent.append(node);
  return node;
}

function clearComparison(station) {
  const panel = station.querySelector("[data-comparison]");
  panel.hidden = true;
  panel.querySelector("tbody").replaceChildren();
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
    }
    appendText(row, "td", field.status);
  }
  panel.querySelector("[data-return]").onclick = () => {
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
  if (!current()) return;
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
