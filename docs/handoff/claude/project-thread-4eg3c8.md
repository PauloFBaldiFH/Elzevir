# Handoff: lane 4 of evolution wave 1 (W1-4 now; then W1-3, W1-16)

Branch `claude/project-thread-4eg3c8`, restarted from `main` after #1298 (W1-20) merged.
This file also replaced the W1-20 one that #1298 left on `main`; delete it before presenting.

## Goal

W1-4: the rules screen shows 45 kinds (38 that decide or annotate, 7 marked "Stored, no effect
yet"), hides 12, refuses an edit of a hidden kind posted by hand, keeps every migrated value.
A new kind without a declared effect must fail (exhaustive `match`). Exit class N2.

## Done

- Counts checked on main: 57 kinds; Pass 2 probe `p2_rule_kinds_without_effect` still passes
  (run as a temporary copy of `crates/elzevir-store/tests/checkout.rs` plus the probe).
- Spec `docs/specs/circulation/rules.md` items 16 to 19 and the table.
- `rule_effect` (domain), `refuse_hidden` + `CirculationRefusal::HiddenRule` (app, checked in the
  store's `SetRules` dispatch), screen filter and mark, Fluent `rules-error-hidden`,
  `rules-stored-mark`, `rules-stored-hint`; tests in domain, store `circulation_rules.rs`, web
  `crates/elzevir/tests/circulation_rules.rs`.

## Next

1. Full checks, PR description (ten questions), delete this file, then open the PR.

## Decisions

- The effect lives in the domain as an exhaustive `match` (Pass 3, S-CAU-02), not in a data
  file; W1-8a may generate it later.

## Dead ends

- None.

## How to check

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo nextest run -p elzevir-domain circulation_rules
cargo nextest run -p elzevir --test circulation_rules
cargo nextest run -p elzevir-store --test circulation_rules
```
