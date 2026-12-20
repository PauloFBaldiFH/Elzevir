# Handoff: W1-8a PR 2a, one point assembles circulation's options

## Goal

ADR 0021 item 1, first half: every circulation operation takes its option
structures from `elzevir_domain::policy::CirculationPolicy`; no value
changes. Done when the full suite passes with no scenario re-recorded.

## Done

- Domain `policy.rs`; settings structs `#[non_exhaustive]`, `Default` only
  under `cfg(test)`; store `policy.rs` (`circulation_policy`, impl of the app
  port `CirculationPolicies`); SIP2 `Desk.policy` replaces `Desk.debt`.

## Next

- Run the full suite, open PR 2a ready. Then PR 2b: hand the
  `[circulation]` file values to the store once, `Source`/`Resolved`, drop
  them from `WebConfig`, `DeskRules` and the desk-day arguments.

## Decisions

- PR 2 split in 2a (assembly) and 2b (file values) to keep each reviewable.
- `elzevir-scenarios` replays keep their own `DueDateContext`.

## Dead ends

None.

## How to check

`cargo nextest run --workspace`; `cargo xtask ci`.
