# Backup destination review

- Goal. Keep the manual backup and export destination picker usable at the minimum terminal size and describe the selected archive accurately.
- Done. Reviewed main c02a84398, merged #902 and open #241 and #1271. #241 also edits panel translations for the launcher and administration. It does not change the manual explorer. Reproduced an inactive scroll control opening the first directory at 80×18 and key instructions on new Zstandard backups. Specified explicit destination, format and space checks in eaebb512b. Confirmed the click in both languages and four failing regression tests in 9118c621d. Corrected compact hit areas, visible edit mode, folder review, export identity, format and measurements. All 107 panel tests and package Clippy pass.
- Next. Validate local and SSH sessions and workspace gates. Remove this file before review.
- Decisions. Keep the existing operator-host explorer, archive formats, worker and export path. Use local libraries only.
- Dead ends. None.
- How to check. Run cargo test --locked -p elzevir-panel. Check destination entries, folder navigation, format guidance and cancellation at 80×18 and 80×24.
