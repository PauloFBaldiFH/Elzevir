# Import step 0 · B-01, CLI catalog confirmation actor

## Goal

Fix audit finding B-01 (part B, PR #1019): the CLI catalog batch confirmation
wrote `audit_log` with no actor and skipped the writer's account checks.
Done when the CLI writes as `--operator`, the actor is recorded, and a
disabled or non-cataloguing operator stores nothing. Step 0 of the import v4
roadmap that Paulo approved on 2026-12-16 (doc 03, PR #1022).

## Done

- `import_service::confirm` always submits through `store.import_as(actor)`;
  the CLI actor is `StaffId(--operator)`.
- Spec sentence in `docs/specs/catalog/universal-import.md`.
- Tests in `crates/elzevir/tests/import_batch.rs`
  (`cli_catalog_confirmation_*`); both fail without the fix.

## Next

1. Run the checks, open the draft PR, delete this file last.
2. Then B-03 and B-04, each on its own branch.

## Decisions

The writer stays the single enforcement point (`check_actor`), as for CLI
registrations. A refused operator currently sees "record N refused" and
"confirmation interrupted", and the batch needs cleanup. A clear up-front
refusal naming the permission needs a store read that shares
`check_actor`'s rule; left as a follow-up rather than duplicating the rule.

## Dead ends

None.

## How to check

```sh
cargo test -p elzevir --test import_batch cli_catalog_confirmation
cargo xtask ci
```
