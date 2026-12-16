# Handoff: claude/import-detector-contract

## Goal

Roadmap step 4i, first PR: the ADR and specification for the identifier
detector contract (several hypotheses per value and per column, named
features with log2 weights, a prior and a separate acceptance policy, a
versioned detector definition). Docs only. Done when ADR 0013 and the spec
section are in a draft PR and Paulo has the decision to approve.

## Decisions

- Built on `claude/project-thread-73hj0i` (PR #1015, phase 4h), because the
  ADR cites `import/evidence/identifiers.rs`, which only exists there. The
  PR is based on `main`; its diff includes #1015 until #1015 merges.
- Code waits for Paulo's approval of the ADR (new public contract: the
  evidence JSON changes and the version goes from 3 to 4).
- B-02 is fixed here only on the inference side (a 979-0 feature refutes
  ISBN). The domain fix stays a separate decision for Paulo.

## Done

- ADR 0013 (proposed) and the version 4 section of
  `structural-inventory.md`, in the commit after `f22c7ddf`.

## Next

1. Done: Paulo accepted ADR 0013 on 2026-12-16 ("Aprovo"); status and spec
   heading updated.
2. Mark this PR ready for Paulo (he marks it), delete this file first.
3. Next PRs, each on its own branch from this one:  approval: contract with ISBN; ISSN and DOI; measurement (see
   `docs/evidence/import-v4/audit/part-d-roadmap.md`, step 4i).

## Dead ends

- None yet.

## How to check

```sh
cargo xtask ci
```
