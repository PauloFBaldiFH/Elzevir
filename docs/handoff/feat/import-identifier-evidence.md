# Phase 4h · Bibliographic identifier evidence

## Goal

Detect ISSN and DOI values in source tables even with unfamiliar headings. Make the evidence and explicit review available through the existing private CLI and Staff reader. No catalog writes or identity decisions.

## Done

The base e0324848 includes #1006. Checked the native identifier model, the private inspection and the concurrent report work in #1008. Only unrelated Fluent keys overlap.

Handoff 6a49f65b is on draft #1009. The version 3 specification and tests are in d02b98c7. The pre-implementation run failed on the version assertion and four new cases as expected (13 passed). Merge f29b3790 adds the unrelated performance script from #1007. The first engine implementation passed 46 focused tests. Shared recognition now lives in import/identifiers.rs. The final set includes a DOI byte-limit case.

## Next

1. Finish checking the shared recognizer on all compiler targets.
2. Show counts in Staff and extend the authenticated replay test.
3. Check CLI and authenticated Staff equivalence, the full workspace, cross targets and reference data. Attach evidence and remove this file before marking ready.

## Decisions and dead ends

A checksum alone is weak for short numeric keys. Keep alternatives and withhold likely status on weak or mixed signals. The editor accepts arbitrary DOI text, so it cannot serve as a content detector. Keep DOI syntax evidence separate from registry verification. Leave sheet write profiles and authority identities unchanged.

## How to check

Run from the repository root.

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_fields --test import_roles --test import_keys
cargo test --locked -p elzevir --test staff_import field_review
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo deny check
cargo nextest run --workspace --all-targets --locked --no-fail-fast
cargo check --locked -p elzevir-app --all-targets --target x86_64-pc-windows-msvc --target aarch64-pc-windows-msvc --target aarch64-unknown-linux-gnu
```
