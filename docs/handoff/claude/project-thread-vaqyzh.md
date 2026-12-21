# Handoff: OPAC backgrounds and the browser icon

- **Goal:** on the appearance page, the library picks an OPAC background from a list of SVG drawings, sends its own, and sends a browser icon apart from the logo (Paulo, 2026-12-21). Done when the specification, model, migration, page, tests and browser script pass and the pull request is open, ready.
- **Done:** see the commits of the branch.
- **Next:** in order: specification (appearance.md, items 15 to 21), app, store and migration, web and templates, tests, `e2e/opac-backdrop.mjs`, all checks, migration number from the lane coordination thread, pull request.
- **Decisions:**
  - The drawings are masks: two SVG files each, painted by CSS with the accent and a second hue, so one file serves nine colors and both themes.
  - Text never lies on a drawing or a photo: the content sits on an opaque sheet of the theme's page color. No opacity keeps 4.5:1 over an arbitrary photo.
  - The library's image is an `<img>` behind the page, because the page policy refuses inline style.
  - The migration adds columns only when missing, so the tests that rewind the schema need no change.
- **Dead ends:** none yet.
- **How to check:** `cargo nextest run -p elzevir-app -p elzevir-store -p elzevir-web -p elzevir -E 'test(appearance) + test(backdrop) + test(image_size)'` and `node e2e/opac-backdrop.mjs target/debug/elzevir chromium`.
