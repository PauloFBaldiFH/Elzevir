# Terminal contrast

- Goal. Keep selection and keyboard focus legible in constrained terminals without changing actions, hit areas or data.
- Done. Read the terminal contract, reviewed #241 and checked the main branch through 4a4e2e55b. The live tabs use filled buttons with no text cue for the active tab.
- Next. Add failing tests for tab selection and palette contrast, implement, check the workspace and exercise the terminal again.
- Decisions. Keep the existing RGB theme in capable terminals. No terminal queries over SSH or new dependencies.
- Dead ends. In the unmodified Linux PTY, NO_COLOR made the active tab identical to its neighbors. Both linux and xterm-256color without COLORTERM received RGB.
- How to check. Run `cargo test --locked -p elzevir-panel` and compare the same tab in a disposable personal library with and without `NO_COLOR=1`.
