# Desktop application with Tauri v2: study and proposal

**Status:** proposal approved by Paulo on 2026-12-05 (architecture, terminal
mirror, window fallback rule and update ownership). This document changes no
code. The decision record is [ADR 0010](../adr/0010-desktop-shell.md). Where
this work sits in the roadmap is still to be written in
[doc 03](03-reconstruction-strategy.md).

The study read the tree at `bd91cb1`. Versions and platform facts come from the
sources at the end, consulted on 2026-12-06.

## 1. Goal

Package Elzevir as a desktop application built with Tauri v2:

1. **No institution yet:** the main area of the window shows the first-use flow
   that creates the institution, the same flow the terminal panel shows today.
2. **Institution active:** the main area shows the Elzevir web interface served
   by the local Axum server on loopback.
3. **Gear:** a gear in the top-left corner switches to the existing Ratatui
   panel, mirrored inside the window with keyboard and mouse, and back to the
   web interface.

The panel is not rewritten in HTML, and no business rule is duplicated. The
static musl `elzevir` binary and direct terminal use of the panel stay exactly
as they are.

## 2. The code today

### 2.1 Processes and crates

The system already runs as cooperating processes, and that shapes the proposal.

| Piece | Where | Relevant facts |
|---|---|---|
| Server | `elzevir background --attached`, started detached by `crates/elzevir/src/background.rs` | Holds `elzevir.lock` for the data directory. Writes `elzevir-runtime.json` with the loopback address and pid (`runtime_info.rs`). Only its writer thread writes to SQLite. |
| Status | `elzevir status --json` (`status.rs`) | Reports `state` (`running`, `degraded`, `stopped`, `unavailable`), `listen` and the staff topology without opening the database. |
| Stop | `background::stop` → `admin::stop` | Uses the local administration channel ([ADR 0004](../adr/0004-local-administration-channel.md)) and waits until the lock is released. Shutdown reports the checkpoint ([ADR 0005](../adr/0005-services-and-shutdown.md)). |
| Panel | `elzevir-panel` (library, no Elzevir crate dependencies in `tools/layers.json`) driven by `panel_cli.rs` | A separate process that observes the server through `Collector` and sends typed intentions. |
| First use | `panel_startup::open` | Inspection, then "Create", port choice (`listen_port::ensure`), setup review, `init::initialize`, `setup_complete`, server start and the connected panel. All of it is Ratatui. |
| Tray | `tray/` and `elzevir-tray.exe` | Already starts and stops the server and opens the catalog and staff addresses (`Institution::urls` → `addresses::local_urls`). |
| Desktop launcher | `desktop.rs` | Linux `.desktop` entry with `Terminal=true` that runs `elzevir start`. |

The `elzevir` crate is a binary only (no `lib.rs`, about 34,500 lines). Calling
`serve`, `Collector` or `panel_startup` from another crate would first require
extracting a large library.

### 2.2 How the panel uses the terminal

- `runtime.rs` and `setup.rs` take `ratatui::DefaultTerminal`, the crossterm
  backend on standard output.
- Events come from the global `crossterm::event::read` in four places
  (`runtime.rs`, twice in `setup.rs`, and `port.rs`).
- `runtime::prepare` refuses to run without a terminal on standard input and
  output.
- `with_terminal` enables bracketed paste and `EnableMouseCapture`, which turns
  on xterm mouse modes 1000, 1002, 1003, 1015 and 1006 (SGR).
- `access_actions.rs` copies with OSC 52 and opens addresses with `xdg-open` or
  `explorer.exe`.
- One `elzevir start` opens and closes the terminal several times in sequence:
  inspection, port choice, setup review, setup completion, and the connected
  panel.

### 2.3 Web security headers

`elzevir-web/src/security.rs` sends `frame-ancestors 'none'` and
`X-Frame-Options: DENY`. Staff cookies use `SameSite=Lax`. Embedding the web
interface in an iframe of a local shell page is therefore impossible without
weakening these headers, and it would also turn the session cookie into a
third-party cookie. This study keeps the headers as they are.

## 3. Decision: the shell drives the existing binary

The Tauri shell does not embed Axum, the store or the panel. It runs the
`elzevir` binary as a Tauri sidecar and talks to it only through its command
line:

| Need | Command |
|---|---|
| Observe | `elzevir status --json`, about once a second |
| Start | `elzevir background` |
| Stop (optional on exit) | `elzevir stop` |
| First use and panel | `elzevir start` (or `elzevir panel` when the server already runs) inside a pseudo-terminal |

Reasons:

1. Only one process may hold the institution lock and the SQLite writer. A shell
   that embedded the server would compete with the tray, the service and the
   command line for that lock.
2. Closing the panel never takes the catalog offline today. Closing the window
   must behave the same way.
3. No library has to be extracted from the `elzevir` binary crate.
4. The musl release, the CLI and the panel in a real terminal are unchanged.

### 3.1 Window states

| `status --json` | Main area |
|---|---|
| No `server.toml` in the default data directory | Panel in the pseudo-terminal running `elzevir start`, which shows inspection and creation |
| `stopped` | The same; `start` starts the server for a personal installation |
| `unavailable` | The panel, which already explains the inspection result |
| `running` or `degraded` | Web interface at the reported address; the gear opens the panel |

When the installation is managed by the service manager
(`panel_cli::managed()`), the shell only connects. It never starts or stops the
server.

The port is never assumed. The shell reads it from the status report. One small
change to the binary is proposed: `status --json` gains `catalog_url` and
`staff_url`, computed by the existing `addresses::local_urls`, so the address
rules stay in one place.

### 3.2 Clean shutdown

Closing the window ends only the pseudo-terminal and the panel process running
in it. No terminal state outlives them. The server keeps running, as it does
after the terminal panel exits. A setting "stop the server when the window
closes" calls `elzevir stop`, which waits for the lock to be released.

## 4. Mirroring the Ratatui panel

### 4.1 Options

**A. Real pseudo-terminal and xterm.js.** The shell opens a pseudo-terminal with
`portable-pty` (Unix PTY, ConPTY on Windows), runs the sidecar in it, and
connects it to `@xterm/xterm` in the webview over Tauri IPC.

**B. Custom Ratatui backend in the shell process.** A `ratatui::backend::Backend`
sends the cell grid to the webview, and the webview's keys and clicks become
`crossterm::event::Event` values.

**C. Frame backend over standard input and output.** The same as B, but inside
the sidecar: a hidden `elzevir panel --frames` mode writes cell changes as JSON
lines and reads events as JSON lines. No pseudo-terminal is needed.

Two other ideas were rejected. Ratatui compiled to WebAssembly (Ratzilla)
cannot work because the panel reads files, starts processes and uses the
administration channel. Opening the panel in the system terminal, as the tray
does today, needs no code but leaves the panel outside the window.

### 4.2 Comparison

| | A | B | C |
|---|---|---|---|
| Change to `elzevir-panel` | None | Generic over `Backend` and an event source in `runtime`, `setup` and `port`; replace the terminal check, OSC 52 and the address opener | Same as B |
| Change to `elzevir` | None | Extract the `Collector`, startup and first-use library (large) | One hidden flag |
| Keyboard and mouse | xterm.js implements the modes the panel enables, including SGR | Own mapping of keys, modifiers, input methods and resizing | Same as B |
| Rendering | Ready (DOM or WebGL renderer) | Own grid renderer: Unicode width, styles, cursor | Same as B |
| Main risk | Mouse through the Windows inbox ConPTY | Two terminal implementations to maintain | Own protocol and renderer |
| Relative effort (estimate, not measured) | 1x | 3 to 4x | 2 to 3x |

### 4.3 Choice: A

Option A keeps the panel untouched. Each future panel change works in the
terminal and in the window at once.

- Use `portable-pty` 0.9 directly, in a small module of the shell. Do not use
  `tauri-plugin-pty`: it lets the frontend start any program, while the shell
  must only start its own sidecar with fixed arguments.
- Use `@xterm/xterm` 6 (the canvas renderer was removed in 6.0; use DOM or
  WebGL) and the clipboard addon so OSC 52 copies keep working.
- Vendor the JavaScript files in the shell so the build does not need Node.

**Main risk.** On Windows, crossterm reads console input records. The terminal
emulator writes SGR mouse sequences into the pseudo-console, and ConPTY must
translate them into mouse records. Mouse input through the inbox ConPTY of
Windows 10 is reported as broken, and bundling a newer `conpty.dll` with
`OpenConsole.exe` fixed it ([GramEditor/gram#705](https://codeberg.org/GramEditor/gram/issues/705)).
`portable-pty` 0.9 loads `conpty.dll` when it can and falls back to
`kernel32.dll` otherwise. The newer pair is MIT-licensed and must be shipped as
a matched pair. If bundling is not acceptable and the inbox ConPTY fails,
option C is the fallback, because it avoids ConPTY and does not require
extracting a library.

## 5. Window architecture

### 5.1 Preferred layout: two child webviews

- **Bar webview** (local content, about 32 px high): the gear in the top-left
  corner and the server state. When the gear is pressed, it grows to fill the
  window and shows xterm.js.
- **Web webview** (loopback address): below the bar, with **no IPC permission**.
  The OPAC and staff layout only becomes slightly shorter; nothing is drawn over
  it.
- Switching to the panel hides the web webview without navigating it, so
  pending edits in a staff form are never discarded. A keyboard shortcut that
  the panel does not use returns to the web interface.

`Window::add_child` requires the `unstable` feature of Tauri 2.13, so the Tauri
version must be pinned.

### 5.2 Fallback (approved rule)

If the child webviews show any instability on Windows, Linux or macOS during
testing, the shell switches at once to the simple layout and does not insist on
the unstable API:

- one webview that loads the loopback address;
- the gear injected by `initialization_script`, guarded by `window.location`;
- a `remote` capability limited to the loopback origin and to a single command
  that shows the panel;
- the panel in a second window, so the web page is never navigated away.

### 5.3 Rules for the web webview

- `on_navigation` allows only the loopback origin of the running server.
  External links open in the system browser.
- `on_download` handles MARC exports, reports and backups.
- PDFs such as spine labels open outside the window where the webview has no
  PDF viewer (WebKitGTK).
- The staff address comes from `staff_url`. The hostname topology requires that
  the staff host name resolves on the machine; that case must be tested.

### 5.4 Transitions

1. Start: read the status.
2. No institution, stopped or unavailable: the panel fills the window
   (`elzevir start`).
3. The status becomes `running`: show the bar and the web interface.
4. Gear: show the panel (`elzevir panel` in the pseudo-terminal, started on
   first use and kept alive while hidden).
5. The panel exits with `q`: return to the web interface if the server runs;
   otherwise start the panel again.
6. The server stops: the bar shows it, and the web area shows a local notice.

## 6. Build, dependencies and distribution

- **Separate Cargo workspace in `desktop/`**, listed in the root `exclude`. A
  `desktop` feature in the `elzevir` crate is rejected: it would bring WebKitGTK
  and glibc into the static musl binary and into `cargo nextest run --workspace`.
  The shell depends on no Elzevir crate, so `tools/layers.json` is unaffected.
  It gets its own CI job, lock file and `cargo deny` run.
- **Licenses:** Tauri, wry, `portable-pty` and xterm.js are MIT or Apache-2.0,
  compatible with GPLv3. Expect `cargo deny` advisories about the unmaintained
  GTK3 bindings that Tauri still uses on Linux.
- **System dependencies:**
  - Windows: WebView2, preinstalled from Windows 10 1803. The installer can
    include the bootstrapper.
  - Linux: `libwebkit2gtk-4.1` at run time; the build also needs its development
    package, `libayatana-appindicator3`, `librsvg2` and `libxdo`.
  - macOS: WKWebView from the system. Elzevir has no macOS release today, so this
    would be the first macOS artifact and needs signing and notarization.
- **Sidecar:** `externalBin` with the same `elzevir` binary as the release (the
  musl build works on Linux). On Windows, add `conpty.dll` and `OpenConsole.exe`
  if the risk test requires them.
- **Packages:** NSIS or MSI on Windows; AppImage, deb and rpm on Linux, Flathub
  later; DMG on macOS. The Microsoft Store and WinGet are feasible. The Mac App
  Store needs the sandbox with the network server entitlement and the sidecar
  inside it, so it comes last.
- **Updates (approved):** inside the desktop package the sidecar always runs
  with `--no-self-update`. The package, the store or `tauri-plugin-updater`
  updates the application. `elzevir update` keeps working for the standalone
  binary.

## 7. Plan in small pull requests

1. **This document and [ADR 0010](../adr/0010-desktop-shell.md).**
2. **Risk test:** a minimal shell that runs `elzevir panel --demo` in xterm.js.
   Check clicks on Windows 10 and 11 with the inbox ConPTY and with the bundled
   one, on WebKitGTK and on macOS, and check the child webviews.
3. **Status contract:** `catalog_url` and `staff_url` in `status --json`, with
   tests.
4. **Shell skeleton** in `desktop/`: state machine, sidecar, first use through
   the pseudo-terminal, `--no-self-update`.
5. **Web view:** bar and gear, navigation guard, external links and downloads.
6. **Panel view:** focus, shortcut, resizing, clipboard, and the choice to stop
   or keep the server when the window closes.
7. **Packaging and CI:** installers, `cargo deny` for the new workspace,
   signing.
8. **Update channel:** package, store or `tauri-plugin-updater`.

## 8. Risks to validate first

1. Mouse input through ConPTY on Windows with crossterm.
2. Child webviews (`unstable`) on all three systems; otherwise use the fallback.
3. Staff login on loopback in WebKitGTK and WKWebView, including the `Secure`
   cookie attribute and `insecure_cookies`.
4. Downloads, PDFs and printing inside the webviews.
5. Staff topologies `Hostname` and `SeparateListener`.
6. The shell, the tray and the service using the same data directory.

## Sources

- [Tauri `Window::add_child` (`unstable` feature)](https://docs.rs/tauri/latest/tauri/window/struct.Window.html)
- [Tauri `WebviewBuilder`](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewBuilder.html)
- [Tauri capability `remote` field](https://v2.tauri.app/reference/acl/capability/)
- [Tauri prerequisites](https://v2.tauri.app/start/prerequisites)
- [`portable-pty` ConPTY loading](https://docs.rs/crate/portable-pty/latest/source/src/win/psuedocon.rs)
- [Inbox ConPTY mouse input report](https://codeberg.org/GramEditor/gram/issues/705)
- [ConPTY pitfalls (`conpty-oxide`)](https://docs.rs/crate/conpty-oxide/0.1.2/source/docs/conpty-pitfalls.md)
- [`@xterm/xterm` 6.0.0 release notes](https://newreleases.io/project/npm/@xterm/xterm/release/6.0.0)
- [`tauri-plugin-pty`](https://docs.rs/crate/tauri-plugin-pty/0.2.1)
