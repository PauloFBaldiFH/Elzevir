# Desktop window

The desktop window is a Tauri v2 program in `desktop/` that drives the
`elzevir` program as a sidecar ([ADR 0010](../../adr/0010-desktop-shell.md),
[study](../../architecture/tauri-v2-study.md)). It never opens the database,
the index or the configuration itself.

## Behavior

1. **Program.** The window uses the `elzevir` named by the absolute path in
   `ELZEVIR_BIN`, then the one next to its own executable (where a package puts
   the sidecar), then the first one on the `PATH`. Without one, the panel area
   says so and nothing else starts.
2. **Observation.** At start and then every two seconds, the window runs
   `elzevir status --json` for the default data directory
   ([local status](local-status.md)) in the background. It reads only `state`,
   `catalog_url` and `staff_url`. The addresses count only while the state is
   `running` or `degraded`, and only as plain HTTP without user information.
   `elzevir` builds them from its own listen addresses and host names
   ([access addresses](access-addresses.md)), so they always name this
   computer: loopback, a local network address, or the host names of the
   `Hostname` staff mode, which must then resolve on this computer.
3. **Panel.** The panel runs `elzevir --no-self-update start` in a
   pseudo-terminal, so first use creates the institution and starts the
   server exactly as in a terminal ([institution initialization](startup.md)).
   Updates inside the window belong to the package, never to the sidecar. The
   panel opens on demand and is kept while hidden. When it exits, the window
   returns to the web view.
   - `F12`, which the panel does not use, returns from the panel to the web
     view, like the gear; the gear's name mentions it. The web view has no IPC
     permission, so from there only the gear opens the panel.
   - The panel's own "Copy" buttons write to the clipboard with OSC 52; the
     window takes those writes and puts the text on the system clipboard.
     Reading the clipboard through OSC 52 is refused.
   - `Ctrl+Shift+C` copies the selected text and `Ctrl+Shift+V` pastes the
     clipboard into the panel, bracketed when the panel asks for it. Text is
     selected with the mouse while holding `Shift` (`Option` on macOS),
     because the panel uses the mouse itself.
4. **Views.** Without a running server the window opens on the panel. With one,
   it opens on the catalog. The gear in the top-left corner switches between
   the two; the [desk without a server](../circulation/offline.md) is the third, with a
   button of its own (items 47 to 54 there). The web view is hidden, never navigated away, when the panel is
   shown, so pending edits survive the switch.
5. **Server changes.** When a catalog address appears or changes, the web view
   loads it. The first time a server comes up after the window opened without
   one (first use, or a start from the panel), the window switches to the web
   view by itself; later starts leave the view alone. When two checks in a
   row find no address (one failed check never discards what the operator was
   editing), the web view shows the local idle page and the bar says that the
   server is stopped and that the gear opens the panel.
6. **Navigation.** The web view navigates only within the origins of the
   current catalog and staff addresses and to the window's own pages. It has
   no IPC permission; only the local bar webview may call the window's
   commands. The window's own program reads the staff session of the web view for one thing:
   to send the operations made without the server (item 10).
   - A link to any other `http`, `https` or `mailto` address opens in the
     system's browser or mail program, and the web view stays where it was.
     Other schemes are refused.
   - A link that opens a new window (`target="_blank"`, such as checkout slips
     and receipts) opens, within the same origins, in a separate window of the
     shell that shares the staff session and the same navigation rules. That
     window has a menu with Print (`Ctrl+P`, `Cmd+P` on macOS) and Close
     (`Ctrl+W`, `Cmd+W`), because a webview without browser menus offers no
     other way to print.
     Outside those origins the link opens in the system's browser.
   - Downloads from those origins (MARC exports, reports, patron cards and
     other PDFs) are saved in the user's download folder under the name the
     server suggests, with a number added instead of overwriting a file. The
     bar then names the file and offers to open it or its folder. A PDF that
     the webview cannot show arrives the same way. A separate window that
     only existed for a download closes when it finishes. WebKitGTK may
     choose the folder and the number itself without asking the window
     first; the file and the notice are the same.
7. **Language.** The window's own text (the gear's name, the bar's notices, the
   menu of separate windows and the error messages)
   comes from Fluent files in `desktop/locales`, English and pt-BR. The
   language follows `LC_ALL`, then the system locale: Portuguese selects pt-BR,
   anything else English, as the panel chooses it. `cargo xtask check-fluent`
   compares both files.
8. **Closing.** Closing the window ends the panel. With no server answering,
   the window closes at once. With one, the bar asks first: keep the server
   running (the default, because the catalog and other staff computers may
   depend on it, and the tray starts it at login), stop it with
   `elzevir stop` (the clean shutdown of the
   [administration channel](administration-channel.md)), or cancel. While the
   server stops the bar says so; if `elzevir stop` fails, the window stays
   open and shows why.
9. **Updates.** Thirty seconds after the window opens, and then once a day,
   it runs `elzevir update --check` ([distribution](distribution.md)), so it
   offers the release `elzevir update` would pick: pre-releases only to a
   pre-release. When that release is newer, `tauri-plugin-updater` reads the
   release's `desktop-update.json` (see [Packages](#packages)) and the bar says
   which version is available, with "Update" and "Later". A failed check says
   nothing; the next one tries again.
   - "Update" first downloads the package for this system and verifies its
     signature against the public key in `tauri.conf.json`, and that the
     signature names the announced version (`requireSignedVersion`, so an old
     signed package cannot be served as a new one). A failure stops here, with
     the server untouched.
   - Then the window ends the panel and runs `elzevir update
     --prepare-package`, which stops the server and makes an authenticated
     backup, and installs the package: the NSIS installer in passive mode on
     Windows (it closes the window itself), the AppImage file in place, the deb
     with `pkexec` (the system asks for an administrator password), or the
     macOS application in place. The window then starts again in the new
     version, on the panel, where the server starts with the new `elzevir`.
   - If the package does not install after the server stopped, the bar says so
     and asks to start the server again from the panel.

10. **Without a server** the window keeps, encrypted, what the desk does until the server
    has it ([offline circulation](../circulation/offline.md), section 7). Those are the only
    data of patrons on this computer besides the library's own.

## Limits

- Status reports over 64 KiB are ignored.
- The bar keeps the last 20 finished downloads; it opens only files the window
  itself saved, never a path that a page names.
- Input to the panel is limited to 64 KiB per write; the terminal size to 1 to
  1,000 cells on each side.
- Text copied to or pasted from the clipboard is limited to 64 KiB.
- `elzevir stop` gets 60 seconds before the window reports it as failed.
- `update --check` gets a minute and `update --prepare-package` 30 minutes
  (the backup of a large catalog); their reports are read up to 4 KiB.
- Release tags are used only when they are `v`, a digit, then letters, digits,
  dots and hyphens, up to 40 characters, so the manifest address stays under
  the release's downloads.

## Packages

The `Desktop packages` workflow builds the installers on GitHub Actions. On
`main` it keeps them as run artifacts; for a release tag the release workflow
runs it and attaches them to the release, listed in `SHA256SUMS`
([distribution](distribution.md)):

| System | Package | Window built on | Sidecar |
|---|---|---|---|
| Windows x64 | NSIS installer, for the current user only | `windows-2025` | `x86_64-pc-windows-msvc`, static C runtime |
| Linux x86_64 | deb and AppImage | Ubuntu 22.04 (glibc 2.35) | `x86_64-unknown-linux-musl` |
| macOS arm64 | DMG | macOS 15 | `aarch64-apple-darwin` |

- Each package carries the `elzevir` built from the same commit as
  `externalBin`, and the release's license text. It sits next to the window's own
  executable (`/usr/bin` in the deb and the AppImage, `Contents/MacOS` on
  macOS, the installation folder on Windows), where item 1 finds it.
- The window always passes `--no-self-update`. On Windows and Linux an
  `.elzevir-no-self-update` file next to the sidecar also makes `elzevir
  update` refuse to replace the package's copy when it runs from a terminal
  ([distribution](distribution.md)). macOS gets no such file, because
  `Contents/MacOS` may hold only signed code.
- The sidecar entries live in `desktop/bundle/<system>.json`, passed to
  `tauri build --config`, so a plain `cargo build` of the window needs no
  `elzevir` and never puts one next to a development build.
  `desktop/scripts/sidecar.sh` builds the sidecar and puts it where the
  package expects it.
- Windows installs into `%LOCALAPPDATA%\Elzevir`, the parent of the default data
  directory. Uninstalling removes only the files it installed, so `data` stays.
  The installer's "Elzevir" shortcuts in the Start menu and on the desktop have
  the same names as the ones `install.ps1` creates for the panel in a terminal,
  so the last one installed wins. On Linux both menu entries are called
  "Elzevir"; `elzevir desktop remove` removes the terminal one.
- If a prerelease fails to package, run **Release** from `main` with the
  original prerelease tag. The tag must already exist on the history of
  `main`. The workflow pins the CLI, desktop and publication jobs to that
  commit and checks the remote tag again before publishing. The workflow
  definition comes from `main`. This permits a packaging repair without
  moving a tag or substituting a later application build. Stable releases
  still require a tag push.
- Installer failures report a short category in the Actions annotations.
  Keep key material, passwords and raw build output out of annotations.
- For a release, the window's version in `tauri.conf.json` and
  `desktop/Cargo.toml` must equal the tag. With the `TAURI_SIGNING_PRIVATE_KEY`
  secret (and its password) set, the build also signs the update files of
  `tauri-plugin-updater`: the NSIS installer, the AppImage, the deb and an
  `.app.tar.gz` of the macOS application, each with a `.sig`. The release then
  carries `desktop-update.json`, the manifest the window reads (item 9),
  written by `tools/desktop-update-manifest.py`. It lists all four or the release
  fails; without the secret the release has installers but no manifest, so
  installed windows do not see it. The deb is signed as well and listed as
  `linux-x86_64-deb`, which a deb installation looks for before the plain
  `linux-x86_64` entry of the AppImage.
- WebView2 comes from the system; the installer downloads Microsoft's
  bootstrapper only when it is missing. Linux packages depend on WebKitGTK 4.1.
- The packages are not signed yet (Paulo, 2026-12-06). Windows SmartScreen
  warns on first run ("More info", "Run anyway"). The macOS application gets
  only an ad hoc signature, which Apple silicon needs to run it at all;
  Gatekeeper blocks it until it is allowed under System Settings, Privacy &
  Security, "Open Anyway". Signing and notarization need a paid Apple developer
  account.

## Out of scope for now

Signing the installers themselves. MSI on Windows, which refuses the
pre-release version numbers Elzevir uses, and rpm and Flathub on Linux.

Printing from the main web view keeps each webview's own behavior (WebView2 and
WKWebView print with `Ctrl+P` or `Cmd+P`).

## Verification

Unit tests cover the layout, the address rule, the navigation decision for
each kind of link, the download names, the decoding of OSC 52 writes, the
close decision, the transitions between server states, the limits, the
language choice and the presence of every message in both languages. The
window itself is checked by hand on each system. The packages workflow checks
that the deb and the macOS application contain the sidecar, the deb its marker,
and both the license text. Unit tests also cover the release offered by
`update --check`, the manifest address and the `--prepare-package` report. The
whole update was checked by hand on Linux with two AppImages (offer, download,
preparation, replacement and restart) and with a tampered package (refused
before the server is touched).
