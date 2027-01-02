# Handoff: a new due date for a loan whose date cannot be read

- **Goal:** the section of `/equipe/admin/tarefas` that gives a new due date to a loan whose stored date cannot be read (tasks.md, item 19a). Found by batch 7 of the code audit; approved by Paulo on 2027-01-01. The pull request opens only after Paulo sees what it changes and says "aprovo".
- **Done:** the specification, and the command, the page, the texts and the tests (`fix(circ): give another due date`).
- **Next:** look at the page in a browser, the conformance walk, clippy, the full suite; then show it to Paulo.
- **Decisions:** the permission is the one that chooses the due date at the desk; a day before today or more than a year away asks to be confirmed; no day is suggested; no migration.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-store --test checkout unreadable`, `cargo test -p elzevir --test tasks_page`.
