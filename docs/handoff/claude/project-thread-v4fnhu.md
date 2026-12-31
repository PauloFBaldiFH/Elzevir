# Handoff: cataloguing stage 1 (branch `claude/project-thread-v4fnhu`)

- **Goal:** the six pull requests of stage 1 of the cataloguing study, one at a time, approved by Paulo on 2026-12-31. The study, in Portuguese at Paulo's request, is `AUDIT_BIBFRAME_FRAMEWORKS.md` at commit `686e8051`; it does not go to `main`. This branch now holds PR 2 (LEIT-1): a patron's value in an additional field of another category is kept when the patron is saved, and only "Erase" deletes it.
- **Done:** PR 1 (AUTOR-2) is PR #2216. For PR 2: the specification, the store, the form, the record, the History, the tests, and the oracle recording of 2026-12-31 with its test (`values_of_another_category_follow_koha`).
- **Next:** the checks, ready. Then PR 3 (coverage of MARC fields and the import warning), PR 4 (type of provision and identifier rows), PR 5 (roles in the OPAC), PR 6 (MARC export warning, BF-10, BF-12 and three deviations, which Paulo sees before they are recorded).
- **Decisions:** `PatronUpdate` says what to erase (`erase`), so a caller that forgets a value cannot delete it. The form sends the whole record, kept values included, so the History compares like with like. An empty box is not an erasure. A spreadsheet without `--preserve-extended-attributes` keeps the values of another category, a deviation from Koha written in `patron-sheet.md`, item 7.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-store --test patron_fields --test patron_sheet --test patron_merge --test patron_batches`, `cargo test -p elzevir --test patrons`.
