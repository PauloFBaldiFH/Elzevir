# Handoff: W1-22, registration at the desk

## Goal

Card `W1-22` (lane D): saving a new patron opens the record with the focus in checkout; with no category the form creates one in place without losing what was typed; a possible-duplicate warning before saving, by the self-registration rule. Spec: `docs/specs/circulation/patrons.md`, items 18a to 18d. Proof: an `e2e/` script plus a Rust server test. Exit class N2. One PR, opened ready (Paulo, 2026-12-20) only when complete, with this file deleted.

## Done

- Spec items 18a to 18d (`518f71c`).

## Next

1. App: `self_registration::may_be` takes typed values (`Typed`); `PatronDesk::possible_duplicates`.
2. Store impl; web `add_patron` with `op` (save, category, save-anyway); template; Fluent.
3. Record `?novo=1` notice. Tests: Rust server test, e2e script.

## Decisions

- A patrons-only account keeps going to the edit form: the record needs circulation (item 12, access boundary).

## Dead ends

None yet.

## How to check

`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo nextest run --workspace`, then the checks in CLAUDE.md.
