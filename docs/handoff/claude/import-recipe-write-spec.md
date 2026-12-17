# Handoff: claude/import-recipe-write-spec

## Goal
Roadmap step 4l, first slice: accept ADR 0016 and add the "Writing a recipe"
section to `docs/specs/catalog/import-recipe.md`. Done when the spec and the
ADR status are in a draft PR with `cargo xtask check-english` passing.

## Done
- ADR 0016 status set to accepted (Paulo approved it on 2026-12-17).
- Spec section "Writing a recipe" follows ADR 0016 points 1 to 9.

## Next
1. Projection from the recipe with the row identity (`tabular.key`).
2. Preview outcomes and counts.
3. Writer confirmation in pages with the cursor.
4. CLI `--write` / `--approve` and the Staff "Write to catalog" step.
5. Search test by title and identifier.

## Decisions
- External id: canonical JSON `[[header, value], ...]` in key order, values
  as the rehearsal reads them (after `trim`).
- Default matching: ISBN when mapped, then ISSN, then none.
- A row that matches several stored Instances is refused.

## Dead ends
None.

## How to check
`cargo xtask check-english`
