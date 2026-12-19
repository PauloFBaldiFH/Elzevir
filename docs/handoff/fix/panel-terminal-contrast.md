# Terminal contrast

- Goal. Keep selection and keyboard focus legible in constrained terminals without changing actions, hit areas or data.
- Done. Read the terminal contract, reviewed #241 and checked the main branch through 4a4e2e55b. Spec a128df9b6, failing tests feed50de7, merged main at 6d5c89445. Both regression tests failed on the original code, including secondary text contrast of 4.356 on the file row.
- Next. Check the workspace, compare PTY and OpenSSH runs, review results and remove this file before marking ready.
- Decisions. Keep the existing RGB theme in capable terminals. No terminal queries over SSH or new dependencies. Adapt the completed scene before the terminal diff so that popups erase hidden selection. All 93 panel tests, panel Clippy and cargo-deny passed.
- Dead ends. In the unmodified Linux PTY, NO_COLOR made the active tab identical to its neighbors. Both linux and xterm-256color without COLORTERM received RGB.
- How to check. Run `cargo test --locked -p elzevir-panel` and compare the same tab in a disposable personal library with and without `NO_COLOR=1`.
- Update. f5052b700 passed local and OpenSSH checks across four color settings in both languages. Switching screens with NO_COLOR in a PTY that ignores alternate-screen switches left old words in the port dialog. The first-use check reproduces it. Clear on entry without querying the cursor, then rerun the first-use check and workspace checks.
- Entry fix. The failing PTY scenario in 92b3d4ac2 passed after clearing the visible screen on entry, as did the standard setup exercise. Full monochrome account creation uncovered another case. When a two-column icon disappeared, the PTY retained its trailing column in three consecutive runs.
- Follow-up. Entry fix 3c920504e and main merge 2b0b55db0. The wide symbol test reproduces a one-cell diff where both cells need refreshing. Mark covered columns in the monochrome buffer and retest without changing text, colors or layout.
- Wide cells. 0fd051edf failed for a wide symbol followed by a blank. All 94 panel tests and panel Clippy pass after tagging trailing cells. Next, verify the final binary and repeat workspace checks after #1261.
