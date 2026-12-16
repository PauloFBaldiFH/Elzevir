# Review inferred description columns (v4 phase 4g)

## Goal

Let a user decide each column of a verified source and rehearse all descriptions through native BIBFRAME checks. A ready PR includes the CLI and Staff, a specification and reproducible evidence. A successful rehearsal grants no write permission.

## Done

- 20c8de4b adds the shared reader, strict positional plan, private Staff form, CLI, specification and tests. Linux x86_64 passed 843 executable tests and 3,124 other workspace tests, with seven optional tests excluded by the default profile. The three engine cross checks, Python tests, reference verification, 19 junction regressions and pt-BR and English browser checks passed. Reproduction scripts are in the PR body.
- ef24c450 merges #1004. The only upstream change is the new handoff instructions in CLAUDE.md. This file starts at that point.

## Next

1. Repeat the project checks after the merge. Record results on the draft PR.
2. Check the branch diff and upstream state. Delete this file in the last commit and mark the PR ready. The native ARM and Windows runs follow integration.

## Decisions

Keep raw values private. Suggestions never select themselves. Preserve means leaving the column in the private original until normal disposal. Bind exact decisions to this batch and all members. The existing junction template remains portable. Only the outer adapter accesses files. The native draft validates Work and Instance fields. No authority links or writes occur.

## Dead ends

The native ISBN normalizer alone could discard a trailing note. Check the whole spelling before constructing the draft. A 4 KiB request limit blocked valid JSON, so the encoded form now has space for escaping while each reader retains a smaller limit.

## How to check

Follow the PR reproduction commands at the repository root. For the source verifier, set ELZEVIR_TEST_KOHA_DUMP to the pinned sanitized snapshot and use pg_restore 17. See the specification in docs/specs/catalog/structural-inventory.md for the versioned decisions and CLI example.
```sh
cargo test --locked -p elzevir-app --test import_fields --test import_roles --test import_keys --test import_evidence --test source_inspection
cargo test --locked -p elzevir --test staff_import field_review
cargo test --locked -p elzevir --test staff_import key_evidence
cargo test --locked -p elzevir --test staff_import inspected_source
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo deny check
python3 -B -m unittest discover -s tools/tests -p 'test_*.py'
python3 -B docs/evidence/import-v4/verify.py --pg-restore /path/to/pg_restore
cargo nextest run --locked --all-targets --no-fail-fast --test-threads 4 \
  --config 'profile.test.package.elzevir-app.opt-level=2' \
  --config 'profile.test.package.elzevir.opt-level=1' \
  --config 'profile.test.package."sha2:0.10.9".opt-level=2' -p elzevir
cargo nextest run --locked --all-targets --no-fail-fast --test-threads 4 --workspace --exclude elzevir
cargo check --locked --all-targets -p elzevir-app \
  --target x86_64-pc-windows-msvc --target aarch64-pc-windows-msvc --target aarch64-unknown-linux-gnu
```
