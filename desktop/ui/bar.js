// SPDX-License-Identifier: GPL-3.0-or-later
// The bar of the desktop window. The gear switches between the web interface
// and the terminal panel, which runs unchanged in a pseudo-terminal of the
// shell (ADR 0010). xterm.js answers the mouse modes the panel turns on.
import { invoke, Channel } from "./vendor/tauri/core.js";
import { Terminal } from "./vendor/xterm/xterm.mjs";
import { FitAddon } from "./vendor/xterm/addon-fit.mjs";

const gear = document.getElementById("gear");
const area = document.getElementById("panel");
const terminal = new Terminal({
  fontFamily: "'Cascadia Mono', Consolas, 'DejaVu Sans Mono', ui-monospace, monospace",
  fontSize: 14,
  theme: { background: "#1b1917" },
});
const fit = new FitAddon();
terminal.loadAddon(fit);
terminal.open(area);

let open = false;
let starting = false;
let labels = { show_panel: "", show_catalog: "" };
let running = false;
// The download the notice's buttons act on; the window keeps the path.
let download = null;

const notice = document.getElementById("notice");
const actions = document.getElementById("actions");
const openButton = document.getElementById("open");
const folderButton = document.getElementById("folder");
const dismissButton = document.getElementById("dismiss");

function report(error) {
  console.error(error);
}

// The gear is named after what it does next, in the window's language.
function markView(view) {
  area.hidden = view !== "panel";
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

gear.addEventListener("click", () => {
  (area.hidden ? showPanel() : showWeb()).catch(report);
});

window.addEventListener("resize", () => {
  if (!area.hidden) fit.fit();
});

// A download notice wins over the server notice until it is dismissed.
function showNotice() {
  if (download !== null) return;
  notice.textContent = running ? "" : labels.server_stopped;
  actions.hidden = true;
}

function showDownload(id, text) {
  download = id;
  notice.textContent = text;
  actions.hidden = id === null;
}

function onDownload(command) {
  if (download === null) return;
  invoke(command, { id: download }).catch((error) => {
    notice.textContent = `${error}`;
  });
}

openButton.addEventListener("click", () => onDownload("download_open"));
folderButton.addEventListener("click", () => onDownload("download_folder"));
dismissButton.addEventListener("click", () => {
  download = null;
  showNotice();
});

// What the window does by itself: it switches to the catalog once a first
// server comes up (the panel keeps running behind it), follows the server
// and finishes downloads.
const changes = new Channel();
changes.onmessage = (event) => {
  switch (event.kind) {
    case "view":
      markView(event.view);
      break;
    case "server":
      running = event.running;
      showNotice();
      break;
    case "saved":
      showDownload(event.id, event.text);
      break;
    case "failed":
      download = null;
      notice.textContent = event.text;
      actions.hidden = true;
      break;
  }
};
const state = await invoke("bar_open", { changes });
labels = state.labels;
running = state.running;
openButton.textContent = labels.open;
folderButton.textContent = labels.folder;
dismissButton.textContent = labels.dismiss;
showNotice();
markView("web");
if (state.view === "panel") await showPanel();
