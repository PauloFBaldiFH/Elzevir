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

- Paged write: `recipe/patron_write.rs` (`PatronPage`,
  `PatronPageReview`, `PatronOutcome`), `elzevir-store/src/recipe_patrons.rs`
  (`review_recipe_patron_page`, writer for
  `WriteCommand::ImportRecipePatrons`); tests in
  `crates/elzevir-store/tests/import_recipe_patron_write.rs` (branch
  `claude/import-recipe-patrons-write`, stacked on the rehearse branch).

- CLI: `elzevir import recipe` rehearses a patron-set recipe
  (`BatchCommand::PatronRecipe`) and `--write [--patrons] [--approve]`
  reviews or writes the next patron page (`BatchCommand::PatronWrite`,
  `import_service/recipe_patrons.rs`, `Batches::patron_window`,
  `elzevir_store::recipe_patron_cursor`); tests in
  `crates/elzevir/tests/import_recipe_patron_cli.rs` (branch
  `claude/import-recipe-patrons-cli`, stacked on the write branch).

- Blank patron rows on a mixed set count as blank (branch
  `claude/import-recipe-patrons-blank`, PR #1177, stacked on the CLI
  branch).
- Staff, set captured for patrons: `/equipe/importar/leitores/{id}` has a
  recipe form; `POST .../receita` rehearses and shows the "Patrons" part
  (decisions by position, branch and category without map values, counts
  and reasons) and `POST .../receita/gravar` reviews or writes a page
  (`crates/elzevir-web/src/importing/recipe_patrons.rs`, views
  `PatronRecipeView`/`PatronWriteView`); test in
  `crates/elzevir/tests/staff_import/recipe_patrons.rs` (branch
  `claude/import-recipe-patrons-staff`, stacked on the blank branch).

- Staff patron-only screen: PR #1181 (branch
  `claude/import-recipe-patrons-staff`).
- Staff, mixed set: the recipe page shows the patron part, posts its
  decisions as `patron-target-N`, and the last catalog page offers the
  patron pages at `/equipe/acervo/importar/{id}/receita/leitores` (branch
  `claude/import-recipe-patrons-mixed`).

- Patron proposal: `recipe/propose_patrons.rs` (`propose_patrons`,
  `PatronProposal`), thesaurus version 2 with `Patron.` targets read only
  by `thesaurus::patron_lookup`; tests in
  `crates/elzevir-app/tests/import_recipe_patron_propose.rs` (branch
  `claude/import-recipe-patrons-propose`, stacked on the mixed branch).

## Next

1. Delete this file in the last pull request of the chain (this branch).

## Decisions

- The patron proposal writes its targets into the draft (spec point 13:
  "every other decision" starts pending), unlike the catalog proposal,
  which keeps suggestions beside it. The draft stays a draft because branch,
  category, agency and enrolment date are not chosen.
- The patron member is the first member, in manifest order, with a column
  filled and unique on every row that is not wholly blank; its leftmost
  such column is the primary key. Key discovery needs two members, so a
  patron CSV alone has no key inventory; the proposal reads cells itself.
- Patron thesaurus targets carry the `Patron.` prefix and `lookup` leaves
  them out, so catalog inspection and sheet suggestions do not change.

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

- The writer page carries its blank rows' count; the window span must equal
  rows plus blanks and be at most 1,024 rows.
- A patron row is `matched` when its digest equals
  `patron_origins.projection`, whatever was edited on the patron since;
  `differs` otherwise. Neither writes.

- On a mixed set a wholly blank row of the patron member skips the catalog
  rehearsal's key check and is counted as blank, as on a patron-only set
  (Paulo chose "Contar como em branco", 2026-12-18). Catalog members keep
  the old rule, and a patron row with data and no key is still refused.
- On the command line a recipe with patrons only writes patrons with or
  without `--patrons`; catalog options are refused with patron pages.
- The patron page selection digest is `("recipe-patrons-cursor-v1", batch,
  recipe_sha256)` and the outer stamp adds the actor, revision and the
  patron member's digest to the store's page stamp.

## Dead ends

- Batches are private to the operator who staged them, so a permission
  test must have the refused operator stage its own set.

## How to check

```sh
cargo test -p elzevir-store --test import_recipe_patron_write
cargo test -p elzevir-app --test import_recipe_patrons --test import_recipe_patron_rehearsal
cargo test -p elzevir-app --test 'import_recipe*'
cargo test -p elzevir --test import_recipe_patron_cli
cargo xtask ci
```
- The staff patron recipe pages show decisions by column position only,
  never headers, since a patron column's header is held back by the
  rehearsal (spec point 5); the operator's own recipe text stays in the
  editable textarea. A recipe form error shows the import error page.
