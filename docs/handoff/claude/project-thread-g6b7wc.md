# Handoff: W2-09 PR 3, report projections declared by their owner

## Goal

Evolution roadmap item W2-09, PR 3 (S-DOM-06): each Report Studio source declares its
projection in one place: owner domain, the permissions it asks for, the column that
restricts it to a unit, and its personal fields with their origin in the personal data
declaration. The web and store permission checks read the declaration. A store test
proves that no projection reads a personal column it does not declare. No migration.

## Done

- (nothing committed yet)

## Next

1. Spec: `docs/specs/circulation/lgpd.md`, items 31 to 33.
2. `crates/elzevir-app/src/reports/projections.rs` (`Owner`, `Unit`, `Projection`,
   `BlockSource::projection`), unit tests.
3. Store `reports/circulation.rs` and `reports/fund_orders.rs` bind the permissions from
   the declaration; web `report_studio/circulation.rs` and `fund_orders.rs` use
   `Projection::permits`.
4. Store test `reports/projection_tests.rs`: authorizer on a migrated database records
   every column each projection reads; personal columns must be declared.
5. Checks, merge origin/main, delete this file, open the PR ready.

## Decisions

- Declaration lives in Rust next to `BlockSource` (the sources are Rust enums), not in a
  JSON registry.
- `report_studio/mod.rs` and `elzevir-app/src/reports/mod.rs` are touched minimally: open
  PR #1450 changes them.

## Dead ends

- (none yet)

## How to check

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo test -p elzevir-app reports::projections
cargo test -p elzevir-store projection_tests
cargo xtask ci
```
