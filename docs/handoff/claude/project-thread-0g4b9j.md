# Handoff: W7-02, cash register (part 1 of 4)

- **Goal:** card `W7-02` (doc 03), ADR 0043, spec `docs/specs/circulation/cash-register.md`. Part 1: registers, sessions, movements, counts, and the link of each account line that moves money with its session, in domain, app, and store, with no screen yet.
- **Done:** the oracle was recorded (`tools/koha-parity/cash_register.pl`, `koha-cash-register-oracle.tsv`; dump of its database before and after, identical); the spec is written.
- **Next:** domain `cash.rs`, app `cash.rs`, store `cash/`, migration, tests `cash_register.rs`, checks, pull request. Then part 2 (module, permissions, choices, screens), part 3 (count and closing screens, printed summary, History), part 4 (report, switch from Koha).
- **Decisions:** the link is a table beside the line (`cash_session_lines`), not a column. A counted session stops taking money, so a new one may open while the difference waits for its reason.
- **How to check:** `cargo test -p elzevir-store --test cash_register`, `cargo test -p elzevir-domain cash`.
