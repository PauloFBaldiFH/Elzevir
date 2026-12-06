# Elzevir desktop window

A Tauri v2 window that drives the `elzevir` program as a sidecar
([ADR 0010](../docs/adr/0010-desktop-shell.md)). This first version is the risk
test from step 2 of the
[study](../docs/architecture/tauri-v2-study.md): it opens the terminal panel in
a pseudo-terminal with xterm.js, and the web interface of a running server in a
second webview without IPC access.

The directory is a Cargo workspace of its own. The root workspace excludes it,
so `cargo build` at the root and the musl release never need WebKitGTK.

## Running it

1. Build `elzevir` as usual, or use an installed one.
2. Build the window: `cargo build` in this directory. Linux needs the packages
   listed in `.github/workflows/desktop.yml`; Windows needs WebView2, which
   Windows 10 1803 and later already have.
3. Start `target/debug/elzevir-desktop`. It finds `elzevir` through the
   absolute path in `ELZEVIR_BIN`, then next to its own executable, then on the
   `PATH`.

When `elzevir status --json` reports a running server, the window opens on its
catalog. Otherwise it opens on the panel. The gear in the top-left corner
switches between the two. The panel is always `elzevir panel --demo` in this
version, so the window never changes institution data.

## What the risk test checks

- Mouse clicks and scrolling reach the panel: on Windows 10 and 11 with the
  ConPTY of the system, then with a matched `conpty.dll` and `OpenConsole.exe`
  copied next to `elzevir-desktop.exe`; on Linux (WebKitGTK); on macOS.
- The two child webviews resize, hide and take focus correctly on each system.
  If they do not, the window moves to the fallback in ADR 0010 (one webview and
  the panel in a second window).

## Vendored files

`ui/vendor` holds unmodified release files, so the build needs no Node:

| Files | Package | License |
|---|---|---|
| `xterm/xterm.mjs`, `xterm/xterm.css` | `@xterm/xterm` 6.0.0 | MIT |
| `xterm/addon-fit.mjs` | `@xterm/addon-fit` 0.11.0 | MIT |
| `tauri/core.js` | `@tauri-apps/api` 2.13.0 | MIT or Apache-2.0 |
| `tauri/external/tslib/tslib.es6.js` | `tslib`, bundled by `@tauri-apps/api` | 0BSD |
