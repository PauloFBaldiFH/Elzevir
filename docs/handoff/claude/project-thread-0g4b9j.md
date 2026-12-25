# Handoff: offline circulation by file, part 3 (`W6-02`)

- **Goal:** items 27 to 38 of `docs/specs/circulation/offline.md`: the module `offline`, its permission, two choices, the screens, the spreadsheet, the mark on the patron record, the report field, the Koha switch line, browser script. One pull request, ready, when all checks pass.
- **Done:** see `git log origin/main..`.
- **Next:** server (registry fields, permission, choices, evidence, files), then web, then tests and e2e, then renumber the migration to the first free number of the queue file and open the pull request.
- **Decisions:** the preview keeps the file in memory only (no personal data written before a person confirms); the permission goes to who has `desk_exception`; payments switched off make a payment line wait, never disappear; a hidden permission stays granted when a profile is saved with the module off.
- **How to check:** `cargo test -p elzevir-store --test offline`, `cargo test -p elzevir --test modules --test offline_pages`, `node e2e/offline.mjs <binary> chromium`, `cargo xtask ci`.
