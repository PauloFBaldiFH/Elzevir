# Handoff: patrons from an import recipe (step 4n, increment 3)

## Goal

Roadmap step 4n, increment 3: a recipe maps a patron member and writes
patrons through the existing registration writer, behind the patrons
permission. Done when ADR 0020 is accepted by Paulo, the spec section
"Writing patrons" exists, and CLI and Staff write fictional patrons in
reviewed pages with tests.

## Done

- ADR 0020 proposed in PR #1166 (6d01f26a6); Paulo approved it on
  2026-12-18 ("Aprovo" in the main chat), so its status is accepted.
- Spec section "Writing patrons" in `docs/specs/catalog/import-recipe.md`
  (branch `claude/import-recipe-patrons-spec`, stacked on PR #1166).
- Recipe version 4 parse, validation, status and canonical form
  (`crates/elzevir-app/src/import/recipe/patrons.rs`, tests in
  `crates/elzevir-app/tests/import_recipe_patrons.rs`; branch
  `claude/import-recipe-patrons-parse`, stacked on the spec branch).
- Patron rehearsal: `recipe/patron_rows.rs` (`PatronProjector`, one row to
  a registration or a `PatronReason`) and `recipe/rehearse/patrons.rs`
  (`rehearse_patrons` for patron sets, `Rehearsal.patrons` on mixed sets);
  tests in `crates/elzevir-app/tests/import_recipe_patron_rehearsal.rs`
  (branch `claude/import-recipe-patrons-rehearse`, stacked on the parse
  branch).

## Next

1. Paged write through `elzevir-store/src/patron_import.rs`, with
   `matched`, `differs` and refused rows per page.
2. CLI, then Staff (patrons permission only), then thesaurus proposals.

## Decisions

- No migration: provenance stays in `patron_origins`; `import_source_rows`
  stays tied to Instances.
- Plans of version 1 keep their all-or-nothing writer behavior.
- Fixtures use fictional patrons only (CLAUDE.md).
- The patron page cursor reuses `import_catalog_cursors` under the key
  `<batch>#patrons` (spec point 8), so no migration is needed.
- `Document::parse` tells the two kinds apart by `mapping.subject`: a
  patron-set recipe is `PatronRecipe`, a mixed one is `Recipe` with
  `mapping.patrons`. Version 4 allows Items and links as version 3 does,
  without requiring them.
- A draft may hold `"pending"` branch or category and leave out agency and
  enrolled, so proposals can start empty (spec point 1 says so).
- A row refused for several reasons counts once, for its first reason. Two
  rows that share a card number or CPF are both refused; a repeated key
  refuses only the later row, since the key is the earlier row's.
- Refused patron rows are skipped and the rest of the page is written
  (ADR 0020 point 8), unlike the catalog write, which blocks the page.

## Dead ends

None yet.

## How to check

```sh
cargo test -p elzevir-app --test import_recipe_patrons --test import_recipe_patron_rehearsal
cargo test -p elzevir-app --test 'import_recipe*'
cargo xtask ci
```
