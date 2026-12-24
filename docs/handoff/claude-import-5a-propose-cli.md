# Handoff: import step 5a, catalog proposal in the CLI

## Goal
ADR 0036, 5a, second slice: `elzevir import propose` runs key discovery on
every delimited member of a reviewable source set, proposes the catalog
recipe (with alternatives), applies `--choose` choices and prints the
proposal as JSON. Nothing is stored. Stacked on PR 1865.

## Done
- Branch from `claude/import-5a-alternatives`.

## Next
1. Spec: "Proposing and editing", CLI paragraph.
2. `BatchCommand::Propose`, `BatchReply::Proposal`, service, `relations.rs`
   `propose_recipe`, CLI `Propose`, print.
3. Tests: batch-level test in `relations.rs`, CLI parse of `--choose`.
4. Checks, draft PR; delete this file last.

## Decisions
- Members: the delimited members that are not copies, in manifest order,
  each with the delimiter its first bytes show (as the patron proposal).
- No store and no rehearsal: the operator edits decisions and runs
  `import recipe` next.

## Dead ends
- None.

## How to check
`cargo test -p elzevir --bins propose`
