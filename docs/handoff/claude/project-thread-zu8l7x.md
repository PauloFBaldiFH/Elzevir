# Handoff: W1-13, the patron's own reading history in the OPAC

- **Goal:** card W1-13 of evolution wave 1. A patron who consented to keeping
  the reading history sees it at `GET /conta/historico`, paged, never cached.
  Without consent the route answers as if it did not exist.
- **Done:** specification, port, store reading, page, and tests, in the first
  commit of this branch.
- **Next:** run every check in "Before opening a PR", delete this file, open
  the pull request as ready.
- **Decisions:** no migration; the page reads `returned_loans`; the guarantor
  never sees it; reading one's own history is not written to the audit log.
- **Dead ends:** none.
- **How to check:** `cargo nextest run -p elzevir-store --test reading_history`
  and `cargo nextest run -p elzevir --test patrons reading_history`.
