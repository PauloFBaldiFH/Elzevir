// SPDX-License-Identifier: GPL-3.0-or-later
// The bar of the desktop window. The gear switches between the web interface
// and the terminal panel, which runs unchanged in a pseudo-terminal of the
// shell (ADR 0010). xterm.js answers the mouse modes the panel turns on.
import { invoke, Channel } from "./vendor/tauri/core.js";
import { Terminal } from "./vendor/xterm/xterm.mjs";
import { FitAddon } from "./vendor/xterm/addon-fit.mjs";
import * as desk from "./desk.js";

const gear = document.getElementById("gear");
const area = document.getElementById("panel");
const deskArea = document.getElementById("desk");
const deskButton = document.getElementById("desk-open");
const terminal = new Terminal({
  fontFamily: "'Cascadia Mono', Consolas, 'DejaVu Sans Mono', ui-monospace, monospace",
  fontSize: 14,
  theme: { background: "#1b1917" },
  // The panel uses the mouse; Option-drag on macOS (Shift-drag elsewhere)
  // still selects text to copy.
  macOptionClickForcesSelection: true,
});
const fit = new FitAddon();
terminal.loadAddon(fit);
terminal.open(area);

let open = false;
let starting = false;
let labels = { show_panel: "", show_catalog: "" };
let running = false;
// A notice the operator must answer or dismiss; it hides the server notice.
let pending = false;
// The notice of an update waiting to install, until the operator answers it.
let update = null;

const notice = document.getElementById("notice");
const actions = document.getElementById("actions");

function report(error) {
  console.error(error);
}

// The gear is named after what it does next, in the window's language.
function markView(view) {
  area.hidden = view !== "panel";
  deskArea.hidden = view !== "desk";
  document.body.dataset.view = view;
  const label = view === "panel" ? labels.show_catalog : labels.show_panel;
  gear.setAttribute("aria-label", label);
  gear.title = label;
}

function send(data) {
  if (open) invoke("panel_write", { data }).catch(report);
}

terminal.onData(send);
terminal.onBinary(send);

// The panel's "Copy" buttons write the clipboard with OSC 52; reads are
// refused by the window.
terminal.parser.registerOscHandler(52, (payload) => {
  invoke("panel_copy", { payload }).catch(report);
  return true;
});

// Keys the window keeps for itself; every other key goes to the panel.
// F12 returns to the catalog; Ctrl+Shift+C and Ctrl+Shift+V copy and paste.
function windowKey(event) {
  const key = event.key.toLowerCase();
  if (event.key === "F12") return () => showWeb();
  if (!event.ctrlKey || !event.shiftKey) return null;
  if (key === "c") {
    return async () => {
      const text = terminal.getSelection();
      if (text) await invoke("clipboard_write", { text });
    };
  }
  if (key === "v") return async () => terminal.paste(await invoke("clipboard_read"));
  return null;
}

terminal.attachCustomKeyEventHandler((event) => {
  const action = windowKey(event);
  if (action === null) return true;
  // The webview's own action for these keys (WebKitGTK pastes on
  // Ctrl+Shift+V) would repeat or undo the window's.
  event.preventDefault();
  if (event.type === "keydown") action().catch(report);
  return false;
});
// The pseudo-terminal must always have xterm.js's size. If they differ, ConPTY
// wraps lines at another column and leaves stray letters on screen.
function syncSize() {
  if (open) {
    invoke("panel_resize", { columns: terminal.cols, rows: terminal.rows }).catch(report);
  }
}

terminal.onResize(syncSize);

// The webview grows after the shell moves it; fit only once it has.
function resized() {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, 300);
    window.addEventListener("resize", () => {
      clearTimeout(timer);
      resolve();
    }, { once: true });
  });
}

async function startPanel() {
  if (open || starting) return;
  starting = true;
  const output = new Channel();
  output.onmessage = (bytes) => terminal.write(new Uint8Array(bytes));
  const closed = new Channel();
  closed.onmessage = () => {
    open = false;
    terminal.reset();
    showWeb().catch(report);
  };
  try {
    await invoke("panel_start", { output, closed, columns: terminal.cols, rows: terminal.rows });
    open = true;
    // A resize while the panel was starting found it closed; send the size now.
    syncSize();
  } catch (error) {
    report(error);
    terminal.write(`\r\n${error}\r\n`);
  } finally {
    starting = false;
  }
}

async function showPanel() {
  const grown = resized();
  await invoke("show_panel");
  markView("panel");
  await grown;
  fit.fit();
  terminal.focus();
  await startPanel();
}

async function showWeb() {
  markView("web");
  await invoke("show_web");
}

async function showDesk() {
  await invoke("show_desk");
  markView("desk");
  await desk.start();
}

// Offered while no server answers, and for as long as this computer has something to send.
let deskTexts = {};
let kept = false;

function offerDesk() {
  deskButton.hidden = running && !kept;
  deskButton.textContent = deskTexts[running || kept ? "desk-open-kept" : "desk-open"];
}

deskButton.addEventListener("click", () => {
  (deskArea.hidden ? showDesk() : showWeb()).catch(report);
});
desk.leaveButton.addEventListener("click", () => showWeb().catch(report));
document.addEventListener("keydown", (event) => {
  if (event.key !== "F12" || deskArea.hidden) return;
  event.preventDefault();
  showWeb().catch(report);
});

gear.addEventListener("click", () => {
  (area.hidden ? showPanel() : showWeb()).catch(report);
});

window.addEventListener("resize", () => {
  if (!area.hidden) fit.fit();
});

// The notice of the bar: its text and, when it needs an answer, its buttons.
function say(text, buttons = []) {
  pending = buttons.length > 0;
  notice.textContent = text;
  actions.replaceChildren(...buttons.map(([label, run]) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "action";
    button.textContent = label;
    button.addEventListener("click", () => {
      Promise.resolve(run()).catch((error) => say(`${error}`, [[labels.dismiss, idle]]));
    });
    return button;
  }));
  actions.hidden = !pending;
}

// Back to a waiting update, or to the server notice, which shows only while
// no server answers.
function idle() {
  if (update) offerUpdate(update);
  else say(running ? "" : labels.server_stopped);
}

function savedFile(id, text) {
  // The window keeps the path; the bar only passes the number back.
  say(text, [
    [labels.open, () => invoke("download_open", { id })],
    [labels.folder, () => invoke("download_folder", { id })],
    [labels.dismiss, idle],
  ]);
}

function offerUpdate(text) {
  say(text, [
    [labels.update_install, () => {
      update = null;
      return invoke("update_install");
    }],
    [labels.update_later, () => {
      update = null;
      idle();
    }],
  ]);
}

function askOnClose() {
  say(labels.close_question, [
    [labels.close_keep, () => invoke("close_keep")],
    [labels.close_stop, () => invoke("close_stop")],
    [labels.close_cancel, idle],
  ]);
}

// What the window does by itself: it switches to the catalog once a first
// server comes up (the panel keeps running behind it), follows the server,
// finishes downloads and offers updates.
const changes = new Channel();
changes.onmessage = (event) => {
  switch (event.kind) {
    case "view":
      markView(event.view);
      break;
    case "server":
      running = event.running;
      desk.follow(running);
      offerDesk();
      if (!pending) idle();
      break;
    case "saved":
      savedFile(event.id, event.text);
      break;
    case "received":
      desk.left(event.view);
      say(event.text, [[labels.dismiss, idle]]);
      break;
    case "failed":
      say(event.text, [[labels.dismiss, idle]]);
      break;
    case "closing":
      askOnClose();
      break;
    case "stopping":
      say(labels.stopping);
      pending = true;
      break;
    case "stop_failed":
    case "update_failed":
      say(event.text, [[labels.dismiss, idle]]);
      break;
    case "update":
      // A notice the operator is answering stays; the update waits for idle().
      update = event.text;
      if (!pending) idle();
      break;
    case "updating":
      say(event.text);
      pending = true;
      break;
  }
};
const state = await invoke("bar_open", { changes });
labels = state.labels;
running = state.running;
update = state.update;
deskTexts = state.desk;
kept = state.kept;
desk.prepare(state, labels, (holds) => {
  kept = holds;
  offerDesk();
}, (step) => {
  // What the person does next is in the page of the server that the window now shows.
  if (step === "confirm") say(deskTexts["desk-confirm"], [[labels.dismiss, idle]]);
  if (step === "sign_in") {
    say(deskTexts["desk-sign-in"], [
      [deskTexts["desk-send-again"], async () => {
        idle();
        await showDesk();
        await desk.send();
      }],
      [labels.dismiss, idle],
    ]);
  }
});
offerDesk();
idle();
markView("web");
if (state.view === "panel") await showPanel();
