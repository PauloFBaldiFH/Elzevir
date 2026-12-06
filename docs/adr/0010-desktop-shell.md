# ADR 0010: Desktop shell that drives the existing binary

- **Status:** proposed; the direction was approved by Paulo on 2026-12-05. No
  code exists yet.
- **Study:** [desktop application with Tauri v2](../architecture/tauri-v2-study.md).

## Context

Elzevir ships one static binary with the server, the terminal panel and the
command line. The server already runs apart from the panel, holds the
institution lock, and publishes its loopback address. The panel observes it and
sends typed intentions ([ADR 0004](0004-local-administration-channel.md)). The
web interface forbids framing (`frame-ancestors 'none'`, `X-Frame-Options:
DENY`).

Paulo asked for a desktop window that shows the first-use flow before an
institution exists, then the web interface, with a gear that switches to the
existing Ratatui panel with keyboard and mouse, without rewriting the panel.

## Decision

1. The desktop application is a Tauri v2 shell in its own Cargo workspace,
   `desktop/`, excluded from the root workspace. The `elzevir` crate gets no
   `desktop` feature. The release binary stays static musl on Linux, and the
   panel keeps working in a real terminal.
2. The shell does not embed Axum, the store or the panel. It runs the `elzevir`
   binary as a sidecar and uses only its commands: `status --json`, `background`,
   `stop`, `start` and `panel`.
3. The panel is mirrored through a pseudo-terminal (`portable-pty`) and
   `@xterm/xterm` in the webview. The shell starts only its sidecar, with fixed
   arguments; the frontend cannot choose the program.
4. The preferred window uses two child webviews: a local bar with the gear and a
   loopback web view with no IPC permission. If child webviews are unstable on
   any of Windows, Linux or macOS, the shell uses the fallback at once: one web
   view with an injected gear and a `remote` capability limited to one command,
   and the panel in a second window.
5. Inside the desktop package the sidecar runs with `--no-self-update`. The
   package, the store or `tauri-plugin-updater` owns updates.

## Consequences

- Only the server process opens the database, so the single-writer rule and
  shutdown with checkpoint ([ADR 0005](0005-services-and-shutdown.md)) are
  unchanged. Closing the window does not stop the server unless the operator
  asks for it.
- Every panel change appears in the terminal and in the window without extra
  work.
- On Windows, mouse input depends on ConPTY. If the inbox ConPTY fails, the
  package must ship a matched `conpty.dll` and `OpenConsole.exe`, or the panel
  gains a frame protocol over standard input and output (option C of the
  study).
- The desktop build needs WebKitGTK 4.1 on Linux, WebView2 on Windows and
  WKWebView on macOS. It has its own CI job and `cargo deny` run.
- `status --json` becomes a contract that the shell relies on. It gains the
  catalog and staff addresses, so the shell does not repeat the address rules.
