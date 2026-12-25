// SPDX-License-Identifier: GPL-3.0-or-later
// The readings of a live inventory (docs/specs/catalog/inventory.md, items 17 to 24). A
// reading is kept in this browser before it is sent and leaves it only when the server
// answers, so a dropped network, a closed page or an expired sign-in loses none. The
// server decides everything about the book; without this script the form is an ordinary one.

const box = document.querySelector(".shelf-live");
const form = box?.querySelector(".shelf-form");
const KEY = `elzevir.shelf.${box?.dataset.session}`;
// How long before trying a lost connection again.
const AGAIN_MS = 3000;

// The readings when the browser keeps no data: they last while the page is open.
let unsaved = null;
let sending = false;
let timer = 0;

function read() {
  if (unsaved) return unsaved;
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(kept) ? kept : [];
  } catch {
    return [];
  }
}

function write(readings) {
  if (!unsaved) {
    try {
      if (readings.length) localStorage.setItem(KEY, JSON.stringify(readings));
      else localStorage.removeItem(KEY);
      return;
    } catch {
      // Storage is blocked or full: kept in the page.
    }
  }
  unsaved = readings;
}

const sound = box?.querySelector(".shelf-sound");
const SOUND_KEY = "elzevir.shelf.sound";

/** Whether the person asked for the sound on this device (item 31), or else in their own
    preferences (account-preferences.md, item 26). */
function soundKept() {
  const preferred = "sound" in document.documentElement.dataset;
  try {
    const kept = localStorage.getItem(SOUND_KEY);
    return kept === null ? preferred : kept === "1";
  } catch {
    return preferred;
  }
}

let audio = null;

/** A low tone of a fifth of a second. */
function warn() {
  if (!sound?.querySelector("input").checked) return;
  try {
    audio ??= new AudioContext();
    audio.resume();
    const tone = audio.createOscillator();
    const volume = audio.createGain();
    tone.frequency.value = 220;
    volume.gain.value = 0.2;
    tone.connect(volume).connect(audio.destination);
    tone.start();
    tone.stop(audio.currentTime + 0.2);
  } catch {
    // No sound on this device: the line says it too.
  }
}

const field = () => form.elements.namedItem("barcode");
const lines = () => box.querySelector(".shelf-lines");

/** Says how many readings wait and, when it is known, why. */
function tell(why = "") {
  const said = box.querySelector(".shelf-waiting");
  const waiting = read().length;
  said.hidden = waiting === 0 || (!why && waiting < 2);
  const parts = [box.dataset.waiting.replace("{count}", waiting), why, unsaved && waiting ? box.dataset.unsaved : ""];
  const text = parts.filter(Boolean).join(" ");
  if (said.textContent !== text) said.textContent = text;
}

/** The line of a reading that waits, on top of the others. */
function waitingLine({ key, barcode }) {
  const line = document.createElement("li");
  line.className = "strip-line shelf-line shelf-line-waiting";
  line.dataset.key = key;
  for (const [name, text] of [["shelf-mark", "…"], ["strip-code", barcode], ["strip-notices", box.dataset.lineWaiting]]) {
    const part = document.createElement("span");
    part.className = name;
    part.textContent = text;
    line.append(part, " ");
  }
  line.firstElementChild.setAttribute("aria-hidden", "true");
  lines().prepend(line);
}

/** Puts the server's line, or its refusal in words, in the place of the waiting one. */
function answered(key, html, refusal) {
  const line = lines().querySelector(`[data-key="${CSS.escape(key)}"]`);
  if (!line) return;
  if (refusal === undefined) {
    // Rendered by the server with Askama, which escapes every value.
    const at = [...lines().children].indexOf(line);
    line.outerHTML = html;
    if (lines().children[at]?.matches(".strip-refused")) warn();
    return;
  }
  delete line.dataset.key;
  line.classList.remove("shelf-line-waiting");
  line.classList.add("strip-refused");
  line.querySelector(".shelf-mark").textContent = "!";
  line.querySelector(".strip-notices").textContent = refusal;
  warn();
}

function count(response) {
  const values = { read: response.headers.get("x-elzevir-read"), attention: response.headers.get("x-elzevir-attention") };
  box.querySelector(".shelf-counts").textContent = box.dataset.counts.replace(/\{(\w+)\}/g, (whole, name) => values[name] ?? whole);
}

/** Sends the readings one after the other, in the order they were made. */
async function send() {
  if (sending) return;
  sending = true;
  clearTimeout(timer);
  let why = "";
  for (let next = read()[0]; next; next = read()[0]) {
    let response;
    let text;
    try {
      const body = new URLSearchParams({ csrf: form.elements.namedItem("csrf").value, key: next.key, barcode: next.barcode, parte: "1" });
      response = await fetch(form.action, { method: "POST", credentials: "same-origin", body });
      text = await response.text();
    } catch {
      response = null;
    }
    if (!response || response.status >= 500 || response.status === 429) {
      why = box.dataset.offline;
      timer = setTimeout(send, AGAIN_MS);
      break;
    }
    if (response.status === 401 || response.status === 403) {
      why = box.dataset.signIn;
      break;
    }
    if (response.status === 409 || response.status === 404) {
      why = box.dataset.ended;
      break;
    }
    const { key } = next;
    write(read().filter((reading) => reading.key !== key));
    if (response.ok) {
      answered(key, text);
      count(response);
    } else {
      answered(key, "", text);
    }
    tell();
  }
  sending = false;
  tell(why);
}

if (form) {
  if (sound) {
    sound.hidden = false;
    const mark = sound.querySelector("input");
    mark.checked = soundKept();
    mark.addEventListener("change", () => {
      try {
        localStorage.setItem(SOUND_KEY, mark.checked ? "1" : "0");
      } catch {
        // Kept while the page is open.
      }
      warn();
      field().focus();
    });
  }
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const barcode = field().value.trim();
    field().value = "";
    field().focus();
    if (!barcode) return;
    // `randomUUID` needs a secure page, which a library's own network may not have.
    const reading = { key: `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`, barcode };
    write([...read(), reading]);
    waitingLine(reading);
    tell();
    send();
  });
  window.addEventListener("online", send);
  // Only readings the browser could not keep would be lost with the page.
  window.addEventListener("beforeunload", (event) => {
    if (unsaved?.length) event.preventDefault();
  });
  for (const reading of read()) waitingLine(reading);
  field().focus();
  send();
} else if (box && read().length) {
  // The session ended while readings of it waited here (item 24).
  for (const reading of read()) waitingLine(reading);
  tell(box.dataset.ended);
}
