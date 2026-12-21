# Handoff: W2-26 PR 3a (reading history: search, copy, forget)

**Goal:** what W1-13 left of the patron's reading history: search on `/conta/historico` (`?busca=`), a CSV copy (`/conta/historico/exportar`), and forgetting the returned loans, the ended holds or both from the Privacy page (`POST /conta/privacidade/esquecer`, command `patrons.forget_own_history`). Spec: `docs/specs/opac/patron-account.md` items 71 to 74. The ended holds page and the erasure request come in later PRs (3a2, 3b; 3b writes migration `patron_erasure_requests` only when coordination gives the migration turn).

**Done:** spec; app `HistoryAsk.search`, `ReadingHistoryPage::of`, `HistoryPart`, `PatronCommand::ForgetOwnHistory`, ports `whole_reading_history`, `forget_history`; store `patron_reading_history::{all, page, forget}`.

**Next:** web (search form, CSV route, forget form on Privacy page), Fluent, trail message, tests (store `tests/reading_history.rs`, web `crates/elzevir/tests/patron_history/reading_history.rs`), checks, delete this file, PR ready.

**Decisions:** the history is read whole per patron and filtered in Rust with `listing::sort_key` folding (accents), then paged. Forgetting unlinks (patron_id NULL), as retention does.
