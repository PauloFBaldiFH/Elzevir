# Import audit part A · map and traceability

## Goal

Add part A of the universal import audit and the audit README, which keeps
the continuation plan Paulo approved on 2026-12-16. Docs only.

## Done

Branch from `main` at ef3ea605. README and part A added.

## Next

1. Run `cargo xtask ci` and fix prose or link findings.
2. Open the draft PR, then delete this file in the last commit.

## Decisions

The approved plan lives in `docs/evidence/import-v4/audit/README.md`, so it
survives the removal of handoff files. Part B is a separate branch
(`claude/import-audit-b`).

## Dead ends

None.

## How to check

```sh
cargo xtask ci
```
