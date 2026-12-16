# Handoff: claude/import-detector-isbn

## Goal

Roadmap step 4i, second PR: move ISBN inference to the detector contract of
ADR 0013 (accepted by Paulo on 2026-12-16). Done when the evidence is
version 4, ISBN columns report hypotheses with features, weights and a
score, a 979-0 value refutes ISBN, one row with a heading and a valid check
digit is not "likely", every changed test expectation is listed in the PR,
and all checks pass. ISSN and DOI keep their version 3 rules in this PR.

## Decisions

- Branch from `claude/import-detector-contract` (PR #1027), itself on top
  of PR #1015. Base of the PR is `main`.
- Weights are integer centibits; the definition is a Rust constant.
- m and u are integer ratios (clippy denies float arithmetic); a unit
  test checks each weight against log2(m/u).

## Done

- 4980502c: `evidence/detectors.rs` (definition `identifiers-1`), ISBN
  hypotheses on `Column`, evidence VERSION 4, spec values, tests.

## Next

1. Wait for the web test run and CI on the draft PR; fix what fails.
2. Delete this file in the last commit before the PR leaves draft.
3. Follow-up PR: ISSN and DOI on the contract, then the false-positive
   measurement on synthetic numeric columns.

## Dead ends

- None yet.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_fields
cargo test --locked -p elzevir --test staff_import field_review
cargo xtask ci
```
