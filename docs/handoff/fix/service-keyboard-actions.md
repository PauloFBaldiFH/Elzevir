# Service controls

- Goal. Match keyboard shortcuts, tab focus and pointer availability for personal server actions. Preserve managed service ownership and explicit confirmation.
- Done. Reviewed main through 4b2283bab and #241. The latter covers the launcher and administrator management. Its service snapshots also include older navigation changes. Reproduced disabled shortcuts opening confirmation, missing focus in color and a blank service body at 80×18 in a disposable library. Specified availability and confirmation rules in bf7ae7ce1. Confirmed four regression tests fail before implementation in aab951641. Implemented availability checks and latched confirmation expiry in a52096e06. Switched Service to shared buttons and made the focus underline available in color. Reviewed both Service snapshots. All 98 panel tests and package Clippy pass.
- Next. Verify terminal interaction, loopback cycle and workspace gates, then remove this file before marking ready.
- Decisions. Keep all changes inside the panel and its tests. Never confirm a computer reboot in an interactive check.
- Dead ends. None yet.
- How to check. Run `cargo test -p elzevir-panel --locked`. Use a personal library on loopback. Open section 6 and try Tab, Shift+Tab, Enter and Space while stopped and running.
