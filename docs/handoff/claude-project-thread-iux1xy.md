# Handoff: Windows runs of `Main`

- **Goal:** the Windows jobs of the `Main` workflow pass again.
- **Done:** `tools/import-test-fixtures.sh` keeps the pinned bytes on Windows and checks them; `AuthorityIndex::page` answers counts and rows from one searcher; test `a_page_agrees_with_its_count_while_the_index_changes`.
- **Next:** every check in "Before opening a PR", open the pull request ready, then read the Windows jobs of `Main` on the merge commit.
- **Decisions:** the tests in `entries::authorities` stay as they are, because they found a real defect. Requiring Windows on pull requests is Paulo's choice, not part of this change.
- **Dead ends:** `git config core.autocrlf false` in the temporary repository loses to a setting given by environment; `-c` wins.
- **How to check:** `cargo nextest run -p elzevir-search authorities`; run the fixture script with `GIT_CONFIG_SYSTEM` naming a file that sets `core.autocrlf=true`.
