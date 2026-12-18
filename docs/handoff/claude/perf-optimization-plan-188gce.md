# Handoff: a facet value written twice in one record counts once

Branch `claude/perf-optimization-plan-188gce`. Report: `docs/performance/2026-12-otimizacao.md`.

## Goal

Paulo chose on 2026-12-18 to fix, in its own pull request between steps 4 and 5 of the
optimization plan, the Author facet showing 2 for one book when the same person has two
roles in the Work. Done when the specification says a repeated value counts once, the
counting does it, the tests cover both collecting paths, and the report has the bench.

## Done

- Specification: `docs/specs/catalog/facets.md`, item 2.
- `crates/elzevir-search/src/facets.rs`: `collect` and `collect_block` skip an ordinal the
  same single-Instance document already gave.
- Tests: `a_heading_written_twice_in_one_document_counts_once` and a repeated language in
  `facets_count_the_same_document_by_document_and_by_blocks`; both fail on the old code.
- Report section with four alternated runs of the stage bench at a million records.

## Next

1. Open the draft pull request; delete this file in the last commit.
2. Step 5 of the plan (htmx answer without facets, cached `codes()`, `library_pages`).

## Decisions

- Fixed when counting, not when indexing: only a schema change rebuilds the index, so
  records indexed earlier would keep counting twice.
- Shared families were already a set and did not change.

## Dead ends

None.

## How to check

`cargo test -p elzevir-search`, then the checks in CLAUDE.md, "Before opening a PR".
`ELZEVIR_BENCH_DIR=<catalog> cargo bench -p elzevir --bench search_stages` for the cost.
