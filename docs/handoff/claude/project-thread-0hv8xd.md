# Handoff: W3-01, PR 1 (what stays in Koha)

- **Goal:** card `W3-01`, PR 1: recheck `gaps.md` and read, in `switch-from-koha`, what no step brings. PR 2 (management report, page, acceptance) comes after the merge.
- **Done:** classification of the 296 tables, reader, terminal section, binary test, specs (`koha-left-behind.md`, `koha-cutover.md` 4 and 11b, `gaps.md` states).
- **Next:** merge `origin/main`, full checks, delete this file, open the PR ready.
- **Decisions:** a fourth reading of the dump instead of touching the three readers; a table with no place fails a test.
- **How to check:** `cargo nextest run -p elzevir-app koha_left_behind`, `cargo nextest run -p elzevir --test koha_switch_page`.
