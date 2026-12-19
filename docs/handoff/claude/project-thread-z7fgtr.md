# Handoff: W1-18, growing wait on the staff sign-in

## Goal

Card W1-18 of the evolution roadmap (doc 03): the staff sign-in counts refused passwords by
account and by origin and answers with a growing wait, never a permanent lock; refusals go to
the audit log; the counter lives in memory, as the patron sign-in's does; no new table. Done
when the inverted audit probe passes (from the sixth wrong password on the answer carries the
wait and the right password only enters after it), the growing wait is tested with an injected
clock, the audit log shows the refusals, an unknown account answers the same way, and the
patron sign-in does not change. One pull request, exit class N2.

## Done

- Specification: `docs/specs/operations/staff-profiles.md`, items 21 to 26.

## Next

1. `crates/elzevir-web/src/staff_sign_in.rs`: the counter, with unit tests on an injected clock.
2. `StaffCommand::SignInRefused` and the `SignInJournal` port; store implementation.
3. Handler in `crates/elzevir-web/src/staff.rs`, the messages in both languages.
4. Tests: `crates/elzevir-web/tests/staff_login.rs`, `crates/elzevir/tests/`, `e2e/staff-sign-in-wait.mjs`.
5. Checks, then delete this file.

## Decisions

- The attempt is counted before the password is checked and uncounted when the password was
  right, so parallel requests cannot all be checked before the first refusal counts.
- The account-wide and origin-wide counts do not apply to a pair (account, origin) that signed
  in since the server started: nobody locks the administrator's own desk out on purpose.
- The audit row names the account only when the login exists, so a password typed into the
  login field is never stored.

## Dead ends

None so far.

## How to check

`cargo nextest run -p elzevir-web staff_sign_in staff_login`, `cargo nextest run -p elzevir
--test staff_sign_in_wait`, and `npm run staff-sign-in-wait -- ../target/debug/elzevir chromium`
in `e2e/`.
