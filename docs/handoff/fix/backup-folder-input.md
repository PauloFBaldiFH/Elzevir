# Backup folder input

- Goal. Bind new folder creation to the reviewed parent and accept one pasted destination safely for creation and export.
- Done. Checked main 298720e69, merged #902 and open work. Only #241 shares locale files, with different keys. The panel has not changed since #1272. In both languages a Linux PTY reproduced creation in the old parent, rejected quoted paths and reuse of a stale path on multiline paste. Specified the expected behavior in ba32fb3b3. Four tests in 6705b1252 fail on the old explorer. The editor now requires a reviewed parent, shows it during naming, and handles a single pasted path. All 112 panel tests and panel Clippy passed at a6cc6360a. A fifth regression sends individual key events and fails with mb-invalid on a quoted absolute path.
- Next. Normalize quotes on Go, run real terminal scenarios and workspace checks, and remove this file before review.
- Decisions. Reuse the recovery clipboard rules and preserve the existing worker and confirmation boundary.
- Dead ends. None.
- How to check. Run cargo test --locked -p elzevir-panel. Edit a path before clicking New folder. Paste a quoted absolute folder with spaces, then try multiple paths.
