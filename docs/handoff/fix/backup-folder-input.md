# Backup folder input

- Goal. Bind new folder creation to the reviewed parent and accept one pasted destination safely for creation and export.
- Done. Checked main 298720e69, merged #902 and open work. Only #241 shares locale files, with different keys. The panel has not changed since #1272. In both languages a Linux PTY reproduced creation in the old parent, rejected quoted paths and reuse of a stale path on multiline paste. Specified the expected behavior in ba32fb3b3. Four tests in 6705b1252 fail on the old explorer. The editor now requires a reviewed parent, shows it during naming, and handles a single pasted path. All 112 panel tests and panel Clippy passed at a6cc6360a. Test 7291c9421 failed with mb-invalid on a quoted path sent as individual key events. Go now also checks these paths and the test opens a real folder and creates its child. All 113 panel tests and package Clippy pass at 8ea3a3cc6. Spec 151d712f9 covers excess keystrokes. Regression 44d369433 confirmed that Enter sent the suffix after 512 characters to the reader. The editor now blocks overflow until corrected. All 114 panel tests and package Clippy pass.
- Next. Run real terminal scenarios and workspace checks, and remove this file before review.
- Decisions. Reuse the recovery clipboard rules and preserve the existing worker and confirmation boundary.
- Dead ends. None.
- How to check. Run cargo test --locked -p elzevir-panel. Edit a path before clicking New folder. Paste a quoted absolute folder with spaces, then try multiple paths.
