# Handoff: claude/import-detector-issn-doi

## Goal

Roadmap step 4i, third PR: move ISSN and DOI to the detector contract of
ADR 0013 (definition `identifiers-2`). Done when both report hypotheses,
the all-zero ISSN refutes ISSN, a heading plus one value is not "likely"
for either, every changed expectation is listed in the PR, and all checks
pass.

## Decisions

- Branch from `claude/import-detector-isbn` (PR #1028). Base of the PR is
  `main`; merge #1027 and #1028 first.
- Any value change bumps the definition, so this is `identifiers-2`.
- One `HEADING` and one `INVALID_CHECK_DIGIT` feature serve every scheme
  (same m and u).
- The version 3 rule "without an ISSN heading every value is hyphenated"
  stays as a veto in `corroborated`: compact eight-digit codes pass one
  time in eleven.

## Done

- Code, tests and spec on this branch (see `git log`).

## Next

1. Draft PR, CI, then delete this file before it leaves draft.
2. Next step of 4i: false-positive measurement on synthetic numeric
   columns, recorded in the evidence README.

## Dead ends

- None.

## How to check

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_fields
cargo test --locked -p elzevir --test staff_import
cargo xtask ci
```
