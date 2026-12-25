# Handoff: Q-01, part 4 (request, code, public page)

- **Goal:** items 20 to 23 of `docs/specs/circulation/discharge.md`: the patron asks in the OPAC (withdraws), the staff answer (issue or decline with a reason) from a list, the choice of issuing "on the date" at once, and the public page that confirms a code. No migration: the columns came with 337.
- **Done:** see the commits of the branch.
- **Next:** domain and choice; app and store; staff page and list; OPAC page; public page; paper; tests; checks; delete this file; pull request ready.
- **Decisions:** the request is one row of `patron_discharges`, filled in by the issue that answers it; a closing answers a request of either kind; "on the date" answers only its own kind; the public page is a GET with the code in the address, counted by visitor address; when two records merge and both wait, the kept record's request stays.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-store --test discharges`, `cargo test -p elzevir --test patrons discharges_page`, `cargo xtask ci`.
