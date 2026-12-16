# Handoff: claude/import-keys-one-pass-adr

## Goal

Roadmap step 4j: propose ADR 0014 (key discovery in one pass with bounded
spill) and its spec section, and get Paulo's approval before any code.
Done when Paulo approves or asks for changes and the status lines say so.

## Decisions

- Docs only; based on `origin/main`, independent of #1031 (the ADR names
  the baseline file as text, not a link, until #1031 merges).
- Spill goes through a scratch port that the binary implements in the
  batch staging directory; `elzevir-app` keeps no file I/O.
- Incomplete results replace budget refusals; no `candidate` in them.

## Done

- ADR and spec section on this branch (see `git log`).

## Next

1. Draft PR; ask Paulo in the task thread (spill budget and quota, 64
   members).
2. On approval: mark accepted in the ADR and spec, delete this file.
3. Code PRs: scratch port and memory implementation with the grouping pass
   for unary keys (property test against version 1 and 2), binary scratch
   in staging, incomplete results, then composite keys and frequency
   weighting; rerun `key_scale` after each.

## Dead ends

- None.

## How to check

```sh
cargo xtask ci
```
