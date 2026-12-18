# Terminal contrast

- Goal. Keep selection and keyboard focus legible in constrained terminals without changing actions, hit areas or data.
- Done. Read the terminal contract, reviewed #241 and checked the main branch through 4a4e2e55b. Spec a128df9b6. Both regression tests failed on the original code, including secondary text contrast of 4.356 on the file row.
- Next. Implement, check the workspace and exercise the terminal again.
- Decisions. Keep the existing RGB theme in capable terminals. No terminal queries over SSH or new dependencies.
- Dead ends. In the unmodified Linux PTY, NO_COLOR made the active tab identical to its neighbors. Both linux and xterm-256color without COLORTERM received RGB.
- How to check. Run `cargo test --locked -p elzevir-panel` and compare the same tab in a disposable personal library with and without `NO_COLOR=1`.
