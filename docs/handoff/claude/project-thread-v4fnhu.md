# Moving a Work into or out of a Hub

- **Goal:** `catalog.move_work` ([moving.md](../../specs/catalog/moving.md), section 5b), with its dialog, its undoing and its History. Approved by Paulo on 2026-12-31. No migration.
- **Done:** see `git log`.
- **Next:** checks, the browser script `e2e/catalog-undo.mjs`, the pull request; then the record template screen (ADR 0050) in a pull request of its own.
- **Decisions:** the move is a save of the Work block, so `catalog.undo_save` undoes it; an emptied Hub goes to the bin only when the person says so, and undoing brings it back from there.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-store --test record_bin work_moves`, `cargo test -p elzevir-web --test staff_catalog moving`, `node e2e/catalog-undo.mjs <elzevir binary> chromium`.
