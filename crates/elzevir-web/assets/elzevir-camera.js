// SPDX-License-Identifier: GPL-3.0-or-later
// The camera of the phone on the staff pages (docs/specs/interface/camera.md). A button with
// `data-camera` reads barcodes into the field it names, as a barcode reader would type them;
// one with `data-camera-photo` takes the photograph of a cover into a file field. Both are
// absent without this script, and the ordinary barcode reader never passes through here.

const READ = "/equipe/camera/codigo";
/** The rest between pictures, and after the server did not answer, in milliseconds. */
const REST = 80;
const AGAIN = 1500;
/** How long a code has to be out of sight to be read again. */
const AWAY = 1500;
/** The longest side of the picture searched. More only makes it slower. */
const LONGEST = 1280;
const FORMATS = ["ean_13", "ean_8", "upc_a", "code_39", "code_128", "codabar"];

const root = document.documentElement;
const wait = (time) => new Promise((done) => { setTimeout(done, time); });
let camera = null;

/** Shows the buttons only where they can do something, or can say why not. */
async function reveal() {
  const touch = matchMedia("(any-pointer: coarse)").matches;
  root.toggleAttribute("data-touch", touch);
  let found = touch;
  if (window.isSecureContext && navigator.mediaDevices) {
    try {
      const devices = await navigator.mediaDevices.enumerateDevices();
      found = devices.some((device) => device.kind === "videoinput");
    } catch {
      // The browser does not list its cameras: opening one says what is wrong.
    }
  }
  root.toggleAttribute("data-has-camera", found);
}

/** Decides when a code seen counts as a reading: two pictures in a row have to agree, since
    Code 39 and Codabar have no check digit, and a code left in front of the camera counts once. */
function sightings() {
  let previous = null;
  let taken = null;
  let seen = 0;
  return (code, now) => {
    const agreed = code !== null && code === previous;
    previous = code;
    if (code === null) return null;
    if (code === taken && now - seen < AWAY) {
      seen = now;
      return null;
    }
    if (!agreed) return null;
    taken = code;
    seen = now;
    return code;
  };
}

/** The browser's own reader, when it knows every kind of label. */
async function ownReader() {
  try {
    const known = await window.BarcodeDetector?.getSupportedFormats();
    return known && FORMATS.every((format) => known.includes(format)) ? new BarcodeDetector({ formats: FORMATS }) : null;
  } catch {
    return null;
  }
}

/** The code in what the camera shows now; `null` without one. */
async function look(open) {
  const { video, canvas } = open;
  if (open.reader) {
    try {
      return (await open.reader.detect(video))[0]?.rawValue.trim() || null;
    } catch {
      // It says it reads and does not: the server does it from here on.
      open.reader = null;
    }
  }
  const longest = Math.max(video.videoWidth, video.videoHeight);
  if (longest === 0) return null;
  const scale = Math.min(1, LONGEST / longest);
  canvas.width = Math.round(video.videoWidth * scale);
  canvas.height = Math.round(video.videoHeight * scale);
  canvas.getContext("2d").drawImage(video, 0, 0, canvas.width, canvas.height);
  const picture = await new Promise((done) => { canvas.toBlob(done, "image/jpeg", 0.8); });
  if (!picture) return null;
  const answer = await fetch(READ, { method: "POST", credentials: "same-origin", headers: { "Content-Type": "image/jpeg" }, body: picture });
  if (answer.status === 401) throw new Error("signed-out");
  if (!answer.ok) throw new Error("no-answer");
  return (await answer.json()).code;
}

function say(open, key, code = "") {
  const text = (open.panel.dataset[key] ?? "").replace("{code}", code);
  const status = open.panel.querySelector("[role=status]");
  if (status.textContent !== text) status.textContent = text;
}

/** The field the readings go to. A desk may put another in its place at each reading, and
    each has to keep the keyboard of the phone closed while the camera is open. */
function field(open) {
  const input = document.querySelector(open.target);
  if (input && !input.dataset.cameraMode) {
    input.dataset.cameraMode = input.inputMode || "text";
    input.inputMode = "none";
  }
  return input;
}

/** Gives a reading to the field, as a barcode reader does: the code and Enter. */
function give(open, code) {
  const input = field(open);
  if (!input) return false;
  navigator.vibrate?.(60);
  if (input instanceof HTMLTextAreaElement) {
    input.value = `${input.value.replace(/\s+$/, "")}\n${code}\n`.trimStart();
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.scrollTop = input.scrollHeight;
  } else {
    input.value = code;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.form.requestSubmit();
  }
  return true;
}

/** Lets the camera go. With `why`, the panel stays to say it. */
function close(why = "") {
  const open = camera;
  if (!open) return;
  camera = null;
  for (const track of open.stream?.getTracks() ?? []) track.stop();
  open.video.srcObject = null;
  for (const input of document.querySelectorAll("[data-camera-mode]")) {
    input.inputMode = input.dataset.cameraMode;
    delete input.dataset.cameraMode;
  }
  open.button.setAttribute("aria-expanded", "false");
  if (why) {
    open.video.hidden = true;
    say(open, why);
  } else {
    open.panel.remove();
  }
}

async function readOn(open) {
  const see = sightings();
  open.reader = await ownReader();
  while (camera === open) {
    let rest = REST;
    try {
      const code = see(await look(open), Date.now());
      if (camera !== open) return;
      if (code) {
        say(open, "read", code);
        // The page changed and has no such field any more.
        if (!give(open, code)) return close();
        // A search leaves for its results: one reading, one search.
        if (!open.many()) return close();
      } else if (open.trouble) {
        say(open, "aim");
      }
      open.trouble = false;
    } catch (error) {
      if (camera !== open) return;
      if (error.message === "signed-out") return close("signIn");
      open.trouble = true;
      say(open, "offline");
      rest = AGAIN;
    }
    await wait(rest);
  }
}

async function start(button) {
  close();
  document.querySelector(".camera-panel")?.remove();
  const panel = document.getElementById("camera-panel").content.firstElementChild.cloneNode(true);
  const open = {
    button, panel, target: button.dataset.camera, stream: null, reader: null, trouble: false,
    video: panel.querySelector("video"), canvas: document.createElement("canvas"),
    many: () => button.dataset.camera !== "#bar-query" || Boolean(document.querySelector(".staff-bar .scope-btn.operation input:checked")),
  };
  // Between the header and the page, which a desk changes one by one and leaves this alone.
  document.querySelector("body > header").after(panel);
  camera = open;
  button.setAttribute("aria-expanded", "true");
  if (!window.isSecureContext || !navigator.mediaDevices) return close(window.isSecureContext ? "failed" : "insecure");
  say(open, "opening");
  try {
    const stream = await navigator.mediaDevices.getUserMedia({
      video: { facingMode: { ideal: "environment" }, width: { ideal: 1920 }, height: { ideal: 1080 } },
    });
    // Closed while the person was still being asked.
    if (camera !== open) {
      for (const track of stream.getTracks()) track.stop();
      return;
    }
    open.stream = stream;
    stream.getVideoTracks()[0].addEventListener("ended", () => { if (camera === open) close("failed"); });
    open.video.srcObject = stream;
    await open.video.play();
  } catch (error) {
    if (camera === open) close({ NotAllowedError: "denied", NotFoundError: "none" }[error.name] ?? "failed");
    return;
  }
  if (camera !== open) return;
  say(open, "aim");
  field(open)?.focus();
  readOn(open);
}

/** Opens the camera of the phone for the photograph of a cover, and puts it, made small, in
    the file field, with a sight of it. The phone's own camera opens on plain http too. */
function photograph(button) {
  const target = document.querySelector(button.dataset.cameraPhoto);
  const taker = document.createElement("input");
  taker.type = "file";
  taker.accept = "image/*";
  taker.setAttribute("capture", "environment");
  taker.addEventListener("change", async () => {
    if (!taker.files.length || !target) return;
    const { fitPhotos } = await import("/static/elzevir-photos.js");
    const [photo] = await fitPhotos([...taker.files]);
    const files = new DataTransfer();
    files.items.add(photo);
    target.files = files.files;
    target.dispatchEvent(new Event("change", { bubbles: true }));
    const sight = target.form.querySelector("canvas.camera-sight");
    try {
      const picture = await createImageBitmap(photo, { imageOrientation: "from-image" });
      const scale = 200 / Math.max(picture.width, picture.height);
      sight.width = Math.round(picture.width * scale);
      sight.height = Math.round(picture.height * scale);
      sight.getContext("2d").drawImage(picture, 0, 0, sight.width, sight.height);
      picture.close();
      sight.hidden = false;
    } catch {
      // Not a picture this browser opens: the server says what is wrong with it.
    }
    target.form.querySelector("button[type=submit]")?.focus();
  });
  taker.click();
}

document.addEventListener("click", (event) => {
  const button = event.target.closest?.("[data-camera], [data-camera-photo], .camera-panel button");
  if (!button) return;
  if (button.dataset.cameraPhoto) {
    photograph(button);
  } else if (!button.dataset.camera) {
    const { target } = camera ?? {};
    close();
    document.querySelector(".camera-panel")?.remove();
    if (target) document.querySelector(target)?.focus();
  } else if (camera?.target === button.dataset.camera) {
    close();
  } else {
    start(button);
  }
});
// A page out of sight does not film.
document.addEventListener("visibilitychange", () => { if (document.hidden) close(); });
window.addEventListener("pagehide", () => close());
navigator.mediaDevices?.addEventListener?.("devicechange", reveal);
reveal();
