# Handoff: Biblioteca Fácil backup (5d, `X-04`)

- **Goal:** a `.bkp` of Biblioteca Fácil is listed, chosen and written as any
  dump of tables. Done when the sample agrees with the independent reading
  and the pull request is on `main`.
- **Done:** reader, its tests, screen, command line, evidence, specification.
- **Next:** run the checks of `CLAUDE.md`, open the pull request ready.
  Then a second pull request: publisher, date and other fields through a
  recipe.
- **Decisions:** the backup is a third reader of `import::dump_tables`, so
  recipes, rehearsal and undoing serve it unchanged. What the sample does not
  show is refused, not guessed.
- **Dead ends:** the number at byte 37 of a table's header is the last number
  the counter gave, not the stored rows; those are the one at byte 29 less 1.
- **How to check:** `cargo test -p elzevir-app --lib biblioteca_facil`,
  `cargo test -p elzevir-app --test import_dump_tables`,
  `cargo test -p elzevir --test import_dump_tables_cli`.
