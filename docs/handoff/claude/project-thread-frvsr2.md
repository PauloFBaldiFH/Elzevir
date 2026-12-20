# Handoff: W1-21 block keyboard and item grid (lane 9)

## Goal

Evolution roadmap item `W1-21` (doc 03, evolution wave 1), in two pull requests from this
branch, one at a time:

1. PR 1: arrows reach the Items, `→` on the family row enters the blocks, and `E`, `?`,
   `G` and `M` do what interface §13 says. The catalog's `?` reuses the staff keyboard
   help (`<dialog id="staff-keys">`, W1-5a PR 3) with the screen's own keys from the
   registry. Proof: a browser script in `e2e/`.
2. PR 2: the item grid takes batch values (home branch and policy once) and says in text
   why each refused cell was refused; a library with one branch and one policy is not
   asked. Proof: the Pass 3 key count for six Items falls below 35.

Done when both are merged, exit class "N2, awaiting N4". No migration.

## Done

- Nothing committed yet.

## Next

1. Registry: `screen_keys` list in `data/elzevir/staff-screens.json`, codegen
   `SCREEN_KEYS`, help lists the keys of the screen the page is on.
2. `elzevir-catalog.js`: arrows to Items, `→` from the family row, `E`, `G`, `M`.
3. Spec §13 and §7.1 updates; Fluent messages (en, pt-BR).
4. `e2e/catalog-block-keys.mjs` and its CI step.
5. Checks, delete this file, open PR 1 ready.

## Decisions

- Screen keys are a new list beside the header `keys`, so the header's rules stay as
  W1-5a wrote them.

## Dead ends

- None yet.

## How to check

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo xtask ci
cargo build -p elzevir && (cd e2e && node catalog-block-keys.mjs ../target/debug/elzevir chromium)
```
