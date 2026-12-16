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

- (nothing committed yet)

## Next

1. Write `docs/adr/0013-identifier-detector-contract.md` (status proposed).
2. Add the version 4 section to `docs/specs/catalog/structural-inventory.md`.
3. `cargo xtask ci`, push, open the draft PR, ask Paulo.
4. After approval: contract with ISBN; ISSN and DOI; measurement (see
   `docs/evidence/import-v4/audit/part-d-roadmap.md`, step 4i).

## Dead ends

- None yet.

## How to check

```sh
cargo xtask ci
```
