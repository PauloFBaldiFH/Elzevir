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
   ([local status](local-status.md)) in the background. It reads only `state`
   and `catalog_url`. A catalog address counts only while the state is
   `running` or `degraded`, and only when it is plain HTTP on loopback or
   `localhost`.
3. **Panel.** The panel runs `elzevir --no-self-update start` in a
   pseudo-terminal, so first use creates the institution and starts the
   server exactly as in a terminal ([institution initialization](startup.md)).
   Updates inside the window belong to the package, never to the sidecar. The
   panel opens on demand and is kept while hidden. When it exits, the window
   returns to the web view.
4. **Views.** Without a running server the window opens on the panel. With one,
   it opens on the catalog. The gear in the top-left corner switches between
   the two. The web view is hidden, never navigated away, when the panel is
   shown, so pending edits survive the switch.
5. **Server changes.** When a catalog address appears or changes, the web view
   loads it. The first time a server comes up after the window opened without
   one (first use, or a start from the panel), the window switches to the web
   view by itself; later starts leave the view alone. When two checks in a
   row find no address (one failed check never discards what the operator was
   editing), the web view shows the local idle page.
6. **Navigation.** The web view only navigates within the origin of the current
   catalog address and to the window's own pages. It has no IPC permission;
   only the local bar webview may call the window's commands.
7. **Language.** The window's own text (the gear's name and its error messages)
   comes from Fluent files in `desktop/locales`, English and pt-BR. The
   language follows `LC_ALL`, then the system locale: Portuguese selects pt-BR,
   anything else English, as the panel chooses it. `cargo xtask check-fluent`
   compares both files.
8. **Closing.** Closing the window ends the panel. The server keeps running.

## Limits

- Status reports over 64 KiB are ignored.
- Input to the panel is limited to 64 KiB per write; the terminal size to 1 to
  1,000 cells on each side.

## Out of scope for now

Staff login checks in each webview, downloads, PDFs and external links, a
keyboard shortcut for the gear, the clipboard, the choice to stop the server on
exit, installers and the update channel (steps 5 to 8 of the study).

## Verification

Unit tests cover the layout, the address rule, the transitions between server
states, the limits, the language choice and the presence of every message in
both languages. The window itself is checked by hand on each system.
