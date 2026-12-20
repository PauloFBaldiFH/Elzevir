# Handoff: W1-14 PR 1 (explained checkout and renewal refusals, first form)

**Goal:** every checkout and renewal refusal at the desk states the fact, the value, the source (the rule that decided, by its scope's names, or Koha's default) and the next step, in both languages. PR 2 waits for W1-8a (stored source).

**Done:** spec (checkout.md items 24-29, renewal.md items 8-9); domain refusals carry the value (`Owed`, `PatronExpired(Date)`, `TooMany.kind`, `RenewalRefusal::{TooMany{renewals, rule}, TooMuchOwing{owed, limit}, TooSoon{soonest, rule}}`); web `loan_refusals` module; Fluent en and pt-BR; unit tests `loan_refusals/tests.rs`; integration `crates/elzevir/tests/loan_refusal_lines.rs`.

**Next:** merge main, run every check, delete this file, open the PR ready.

**Decisions:** the source comes from the rule the decision used (carried in the refusal), not a second resolution (ADR 0021 §3). OPAC and SIP2 texts unchanged.

**How to check:** `cargo test -p elzevir-web --lib loan_refusals`, `cargo test -p elzevir --test loan_refusal_lines`.
