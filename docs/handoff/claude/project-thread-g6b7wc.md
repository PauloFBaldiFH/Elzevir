# Handoff: W2-26 PR 3a2 (the patron's ended holds on the OPAC)

**Goal:** `GET /conta/reservas/historico`: the patron's ended holds that still carry their name, under the reading history consent, paged by 20, latest placed first, with the outcome. Spec `docs/specs/opac/patron-account.md` items 75 to 77. Koha: `opac-holdshistory.pl` (`OPACHoldsHistory`).

**Next:** app types + port `PatronAccounts::ended_holds`; store `patron_ended_holds.rs`; web `opac_ended_holds.rs`, template, Fluent, links from `/conta` and the history page; tests; checks; delete this file; PR ready. Then 3b (erasure request, migration 234, only after coordination says 233 is on main).

**Decisions:** same consent gate as the reading history (ended_holds keeps the patron only under consent); current holds stay on `/conta`.
