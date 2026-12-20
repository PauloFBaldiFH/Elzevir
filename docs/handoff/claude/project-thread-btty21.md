# Handoff: lane B of evolution wave 1 (`W1-15`, then `W1-9`, `W1-8a`)

## Goal

Lane B of evolution wave 1, one pull request at a time on branch
`claude/project-thread-btty21` (restarted from `main` after each merge).
`T-ADR-01` was PR #1297 (ADR 0021). Now `W1-15` (per-entity audit reader), in
four PRs: (1) the pure function of touched entities with the exhaustive test,
(2) migration and backfill from the JSON, measured on one million rows,
(3) the history frame on circulation and patron entities, (4) the other
entities. Then `W1-9` (one PR) and `W1-8a` (five PRs, after the ADR is
merged). PRs stay draft; Paulo marks them ready and merges.

## Done

- `W1-15` PR 1 (this branch): `crates/elzevir-app/src/audit_entities/`
  (declaration for every command kind, no catch-all arm, lint denied, tests),
  `crates/elzevir-store/src/audit_entities.rs` (links each command after
  `dispatch` in `elzevir.rs`), catalog's own call removed from `catalog.rs`,
  spec `docs/specs/catalog/history.md` section 4, store test
  `crates/elzevir-store/tests/audit_entities.rs`.

## Next

1. Finish PR 1: checks, push, draft PR, remove this file before presenting.
2. PR 2: migration that backfills `audit_entities` from `audit_log` JSON for
   the commands whose JSON carries the ids (creations whose id is only in the
   output cannot be backfilled, as with migration 37). Measure on one million
   rows first. Run `tools/pr-integration.py overlaps` on `schema.rs`,
   `digest.rs`, `tests/data/` before the migration.
3. PR 3: history frame for patron, Item, hold, account line; reading a
   patron's trail is an audited access; anonymized patron never by name.
4. PR 4: the other entities.

## Decisions

- Loans are not an entity: ids change at check-in (`returned_loans` is a new
  row) and retention anonymizes them; checkout, renewal and check-in go to the
  Item and the patron. Holds are entities only while placed.
- Items named by barcode and accounts by login are resolved by the store in
  the same transaction (`EntityKey`).
- Patron lists are declared `PatronPrivate` (reading interest).
- Bulk imports and switch steps declare `Bulk`; periodic runs `Run`.

## Dead ends

None.

## How to check

```sh
cargo nextest run -p elzevir-app audit_entities
cargo nextest run -p elzevir-store -E 'binary(audit_entities)'
```
