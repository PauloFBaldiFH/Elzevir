# Handoff: kits with counted pieces (`W7-13`, part 1)

- **Goal:** the list of pieces of a kit, counted at the desk, as `docs/specs/circulation/kits.md` says. Done when the spec is on `main` with its tests.
- **Done:** specification.
- **Next:** domain (`pieces.rs`), command and store, page, check-in and checkout lines, export, History, tests, registry, generated files.
- **Decisions:** pieces are `bf:hasPart` statements of the Item (description), and what is missing is a table of circulation, by doc 05 section 6, rule 2. No module switch (study, section 2). Part 2 (pieces with barcodes) needs the oracle, which this environment does not reach by SSH.
- **Dead ends:** none yet.
- **How to check:** `cargo nextest run -p elzevir-domain pieces`, `-p elzevir-store kit_pieces`, `-p elzevir kit_pieces`.
