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

## Next

1. Recipe version 4 parse, canonical form and rehearsal (no values).
2. Paged write through `elzevir-store/src/patron_import.rs`, with
   `matched`, `differs` and refused rows per page.
3. CLI, then Staff (patrons permission only), then thesaurus proposals.

## Decisions

- No migration: provenance stays in `patron_origins`; `import_source_rows`
  stays tied to Instances.
- Plans of version 1 keep their all-or-nothing writer behavior.
- Fixtures use fictional patrons only (CLAUDE.md).
- The patron page cursor reuses `import_catalog_cursors` under the key
  `<batch>#patrons` (spec point 8), so no migration is needed.
- Refused patron rows are skipped and the rest of the page is written
  (ADR 0020 point 8), unlike the catalog write, which blocks the page.

## Dead ends

None yet.

## How to check

```sh
cargo xtask ci
```
