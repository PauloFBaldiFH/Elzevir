# Handoff: task 11.6 late orders and claims

## Goal

Task 11.6 of doc 03 (Phase 11): spec `docs/specs/acquisitions/late-orders.md` (this PR, docs only, for Paulo's approval), then 11.6a1 (late rule, claims storage, claim command, permission `receive`), 11.6a2 (page, expected date, CSV), 11.6b (claim e-mail), 11.6c (switch of `aqorders_claims`, proof on the oracle, after 11.4e and 11.5b).

## Done

- Spec v0 written; doc 03 rows 11.2 and 11.6 and the order paragraph say that 11.6 brings `receive`.

## Next

1. Paulo approves the spec; delete this file, mark the PR ready.
2. 11.6a1 on a fresh branch from `origin/main`.

## Decisions

- `receive` comes in 11.6a1 with the claim-recording command, since `tests/permissions.rs` needs one writer command per permission (plan doc of 2026-12-17: 11.5b reuses it).
- Lane rule: 11.6 never edits `order_lines.rs` (app or store); the expected-date change and the claims go in their own modules.
- Claims sender reuses `[acquisitions] orders_from` and `orders_reply_to` (Koha uses `AcquisitionsDefault*` for both).

## Dead ends

None yet.

## How to check

`cargo xtask check-english`
