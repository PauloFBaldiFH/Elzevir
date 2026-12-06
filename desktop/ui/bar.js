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

function report(error) {
  console.error(error);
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
  area.hidden = false;
  gear.setAttribute("aria-pressed", "true");
  await grown;
  fit.fit();
  terminal.focus();
  await startPanel();
}

async function showWeb() {
  area.hidden = true;
  gear.setAttribute("aria-pressed", "false");
  await invoke("show_web");
}

gear.addEventListener("click", () => {
  (area.hidden ? showPanel() : showWeb()).catch(report);
});

window.addEventListener("resize", () => {
  if (!area.hidden) fit.fit();
});

if ((await invoke("view_state")) === "panel") await showPanel();
