// SPDX-License-Identifier: GPL-3.0-or-later
// A transcription stays separate from the new family's unsaved field values.
export function closePhotos(form) {
  const station = form.querySelector(".photo-station:not([hidden])");
  if (!station) return;
  station.hidden = true;
  showReading(station, null);
  station.querySelector("input").value = "";
  for (const part of form.querySelectorAll(".form-part, .form-actions, .draft-tools")) part.hidden = false;
  form.querySelector('[data-action="photo-open"]').focus();
}

function showReading(station, reading) {
  const result = station.querySelector("[data-reading]");
  station.querySelector("[data-upload]").hidden = Boolean(reading);
  result.hidden = !reading;
  result.dataset.reading = reading?.id ?? "";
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
