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

## Done

- (nothing committed yet)

## Next

1. Detector definition module with features, m, u, weights, prior,
   threshold, distinct cap and version.
2. Hypothesis output on `Column`; ISBN uses it for `assess`.
3. Tests: B-12 one-row case, 979-0 refutation, repeated value, existing
   4h tests (list changed expectations).
4. Spec values, evidence VERSION 4, checks, draft PR.

## Dead ends

- None yet.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_fields
cargo test --locked -p elzevir --test staff_import field_review
cargo xtask ci
```
