# Handoff: lane 22 (H), W3-02 PR 1

- **Goal:** W3-02 slice 1: the spec ([record bin](../../specs/catalog/record-bin.md)), the
  migration, the entity image, and `catalog.restore`, with the test that writes every
  property, deletes, restores and compares. ADR 0026 governs it.
- **Done:** see the commits of the branch.
- **Next:** slices 2 (delete from the screen, with the preview), 3 (the "Deleted" screen, the
  retention, records without an image) and 4 (public addresses and protocols).
- **Decisions:** the image is typed in the app layer, never a dump of rows; all of W3-02's
  schema goes in one migration, because migration turns are shared by every lane; the
  migration gives "delete records" to who holds both "delete Items" and "cataloguing",
  which is who can delete a record today. The migration number is provisional until the
  coordination gives the turn.
- **State:** slice 1 is whole and tested; it waits for its migration number (the
  coordination gives it after 233 and 234 of lane 16). Then: merge `main`, renumber
  `CATALOG_BIN_VERSION`, the rewind headers and `BEFORE` in
  `tests/record_bin/migration.rs`, repeat the checks, delete this file, open the PR.
- **Dead ends:** `rustfmt` skips `WriteCommand::permission` while it has a comment inside a
  pattern, so its lines are formatted by hand.
- **How to check:** `cargo nextest run -p elzevir-store --test record_bin`, then the checks of
  `CLAUDE.md`.
