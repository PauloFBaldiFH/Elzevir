# Handoff: what a MARC import leaves in the source record (PR 3 of the cataloguing study)

- **Goal:** the coverage register `data/elzevir/marc-coverage.json` and the report "What stayed only in the original record" in the import review and result, in the CLI and in the switch from Koha; the warning of prices not read; the list of workarounds. Approved by Paulo on 2026-12-31 (PRs 1 to 6 only, one at a time). Specification: `docs/specs/catalog/marc-coverage.md`.
- **Done:** register, generator, counting, screens, messages, CLI, specification, and tests of each (in the commits of the branch).
- **Next:** the checks of GitHub, then delete this file and mark the pull request ready. PR 4 of the study comes after it.
- **Decisions:** `record barcodes and values are never in the report`; UNIMARC is counted as not covered; `952 $2`, `$w` and Koha's counters are quiet, because Koha writes them in every item.
- **Dead ends:** a first survey used a record that `marc_to_bibframe` refused, so everything looked unread.
- **How to check:** `cargo test -p elzevir-app --test marc_coverage`; `cargo test -p xtask marc_coverage`; `cargo test -p elzevir-web --lib import_left`.
