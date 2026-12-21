# Handoff: OPAC backgrounds and the browser icon

- **Goal:** on the appearance page, the library picks an OPAC background from a list of SVG drawings, sends its own, and sends a browser icon apart from the logo (Paulo, 2026-12-21). Done when the specification, model, migration, page, tests and browser script pass and the pull request is open, ready.
- **Done:** everything but the pull request. The branch holds #1496 (migration 233) and the W3-02 branch `claude/project-thread-dn2hpt` (234); this one is 235. On that merge, 5,331 workspace tests, clippy, `cargo deny`, `cargo xtask ci` and the browser script in Chromium passed.
- **Next:** when W3-02 opens its pull request, merge its branch and `main`, run the checks the merge touches, delete this file and open the pull request ready, with the text in the project folder `fundos-portal/pr-corpo.md`.
- **Decisions:**
  - The drawings are masks: two SVG files each, painted by CSS with the accent and a second hue, so one file serves nine colors and both themes.
  - Text never lies on a drawing or a photo: the content sits on an opaque sheet of the theme's page color. No opacity keeps 4.5:1 over an arbitrary photo.
  - The library's image is an `<img>` behind the page, because the page policy refuses inline style.
  - The migration adds columns only when missing, so the tests that rewind the schema need no change.
- **Dead ends:** none yet.
- **How to check:** `cargo nextest run -p elzevir-app -p elzevir-store -p elzevir-web -p elzevir -E 'test(appearance) + test(backdrop)'` and `node e2e/opac-backdrop.mjs target/debug/elzevir chromium`.
