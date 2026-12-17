# Handoff: claude/import-preserve-adr

## Goal

Roadmap step 4m starts with ADR 0017 (preserved import data, lineage and
batch retention). This branch holds the ADR and the specification section.
Implementation follows in separate pull requests.

## Done

- ADR 0017 drafted as proposed (907a3b17).
- Paulo approved ADR 0017 as it stands on 2026-12-17 (chat, 11:25 UTC).
  ADR marked accepted; spec section "Keeping preserved cells and lineage"
  added to `docs/specs/catalog/import-recipe.md` (see `git log`).

## Next

1. Migration: `import_activities` and `import_source_rows` plus rewind
   file (spec point 12). Check `python3 -I tools/pr-integration.py
   overlaps` for `schema.rs` and the rewind files first.
2. Writer: activity and source rows in the page transaction, AdminMetadata
   on created Instances, `differs` reason (points 1 to 5).
3. Personal-data detector for `preserve` columns (point 6).
4. Staff "Import origin" panel (point 7).
5. MARC 887 and RDF AdminMetadata export with round trip (point 8).
6. Lifetime on Instance delete (point 9), retention job, listing and
   per-operator quota (points 10 and 11).
7. Delete this file in the first implementation pull request.

## Decisions

- Lineage uses `bf:AdminMetadata` (generationProcess, generationDate,
  derivedFrom); preserved cells are a separate entity, because the
  ontology has no property for unmapped source cells.
- Retention defaults are 30 days, range 1 to 365, in `elzevir.toml`.
- Quota: today's limits (10 batches, 4 GiB) move to each operator; the
  library keeps a 16 GiB ceiling. This number is my choice in the spec,
  stated in the pull request.
- Personal-data detector: more than half of non-blank cells; phone needs
  written phone form and excludes valid ISBN/ISSN, so ISBN-10 columns are
  not flagged.

## Dead ends

- No existing detector flags personal data in catalog columns; point 6
  specifies a new one.

## How to check

```sh
cargo xtask ci
```
