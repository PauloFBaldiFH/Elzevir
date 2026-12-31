# Handoff: camera on the staff pages (W7-19)

- **Goal:** `docs/specs/interface/camera.md`, one pull request.
- **Done:** spec, reader in `elzevir-app`, route, script, buttons.
- **Next:** tests (`crates/elzevir/tests/camera_page.rs`, `e2e/camera.mjs`), checks, pull request.
- **Decisions:** the server reads the picture (no WebAssembly, so the page policy stays); the cover uses the phone own camera.
- **How to check:** the spec, section 5.
