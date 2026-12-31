# Handoff: notes, thesis and "More details" (batch 1 of stage 2 of the cataloging study)

- **Goal:** pull requests 7, 8 and 9 of the study in one, one commit for each. No migration. Paulo was asked on 2026-12-31 to approve the batch (card in the thread): it opens only after the answer.
- **Done:** see the commits; specifications `marc21-mapping.md` 1.2 and 1.3, `thesis.md`, `search-and-record.md` 7b.
- **Next:** (1) record on the oracle with `tools/marc-notes-recorder/record.pl`, keep the answer in `crates/elzevir-app/tests/data/koha-marc-notes.tsv` with a test in `marc_notes.rs`; (2) the browser script and `cargo xtask ci`; (3) delete this file and mark the pull request ready.
- **Decisions:** `583` waits for a place of its own, since it can be private. A note in words is not taken apart. The order of "More details" is that of the staff record until a librarian revises it.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-app --test marc_notes --test marc_coverage`, `cargo test -p elzevir-web --test opac`, `node e2e/more-details.mjs <elzevir binary> chromium`.
