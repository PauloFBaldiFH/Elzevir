# Handoff: patrons from an import recipe (step 4n, increment 3)

## Goal

Roadmap step 4n, increment 3: a recipe maps a patron member and writes
patrons through the existing registration writer, behind the patrons
permission. Done when ADR 0020 is accepted by Paulo, the spec section
"Writing patrons" exists, and CLI and Staff write fictional patrons in
reviewed pages with tests.

## Done

- ADR 0020 drafted as `proposed` (this branch, first commit).

## Next

1. Wait for Paulo's approval of ADR 0020 (a merge alone is not approval).
2. Spec: "Writing patrons" in `docs/specs/catalog/import-recipe.md`.
3. Recipe version 4 parse, canonical form and rehearsal (no values).
4. Paged write through `elzevir-store/src/patron_import.rs`, with
   `matched`, `differs` and refused rows per page.
5. CLI, then Staff (patrons permission only), then thesaurus proposals.

## Decisions

- No migration: provenance stays in `patron_origins`; `import_source_rows`
  stays tied to Instances.
- Plans of version 1 keep their all-or-nothing writer behavior.
- Fixtures use fictional patrons only (CLAUDE.md).

## Dead ends

None yet.

## How to check

```sh
cargo xtask ci
```
