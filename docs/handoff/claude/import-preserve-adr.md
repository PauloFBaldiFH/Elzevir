# Handoff: claude/import-preserve-adr

## Goal

Roadmap step 4m starts with ADR 0017 (preserved import data, lineage and
batch retention). This branch holds only the proposed ADR. Done when Paulo
accepts or changes it; implementation follows in separate pull requests.

## Done

- ADR 0017 drafted as proposed (see `git log`).

## Next

1. Wait for Paulo's decision on ADR 0017 (he approves ADRs in the chat).
2. On approval: mark it accepted, add the section to
   `docs/specs/catalog/import-recipe.md`, then the migration, the writer,
   the staff panel, export and the retention job, each its own pull request.
3. Delete this file in the first implementation pull request.

## Decisions

- Lineage uses `bf:AdminMetadata` (generationProcess, generationDate,
  derivedFrom); preserved cells are a separate entity, because the
  ontology has no property for unmapped source cells.
- Retention defaults of 30 days are a proposal for Paulo, set in
  `elzevir.toml`.

## Dead ends

- No existing detector flags personal data in catalog columns; point 9
  proposes a new one instead of citing one.

## How to check

```sh
cargo xtask ci
```
