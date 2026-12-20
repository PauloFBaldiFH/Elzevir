# Handoff: lane B of evolution wave 1 (`T-ADR-01`, `W1-15`, `W1-9`, `W1-8a`)

## Goal

Lane B of evolution wave 1, in this order, one pull request at a time on
branch `claude/project-thread-btty21` (restarted from `main` after each
merge): `T-ADR-01` (ADR only), then `W1-15` (four PRs), `W1-9` (one PR) and
`W1-8a` (five PRs, only after the ADR is merged). Cards and "done when": doc
03, "Evolution wave 1". PRs stay draft; Paulo marks them ready and merges.

## Done

- `T-ADR-01`: `docs/adr/0021-single-policy-resolution.md` written.

## Next

1. Run `cargo xtask ci`, push, open the draft PR, remove this file in the
   last commit before presenting.
2. `W1-15` PR 1: pure function of the entities a command touches, with the
   exhaustive test.

## Decisions

- The exception by level is in the design only: no registry entry allows it
  and no table is created in wave 1 (`R-03` creates it).
- File values are handed to the store once at open; channels stop carrying
  policy values.
- No `elzevir doctor` exists on `main`, so the ADR does not promise one.

## Dead ends

None yet.

## How to check

```sh
cargo xtask ci
```
