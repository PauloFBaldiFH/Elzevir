# Holdings by Instance

## Goal
Report the number of Items and withdrawn Items for each Instance. Include empty Instances. Keep counts separate across editions of a Work.

## Done
Checked the roadmap, the Work holdings projection and concurrent PRs at 92472a475. No overlap.
b09d252ce opened #1246. Built the baseline. Added tests for isolated counts, repeated identifier and subject filters, empty pages and agreement with Work exports. Confirmed the new source is missing.
22ff28832 specified the behavior. Added source 14, shared Item calculations, bilingual template, scope, benchmark and editor support. EXPLAIN confirms indexed lookups for both initial and seek pages.

## Next
Verify both browser flows, run workspace checks and compare inventory timings with the baseline.

## Decisions
Reuse the catalog measures and Work holdings chart. Preserve instances_v1 and existing grants. Keep Work membership at the Work and match identifier kinds only on the selected Instance.

## Dead ends
None.

## How to check
Run cargo test --locked -p elzevir-store --lib reports::population_tests, the Studio browser test, inventory_preview and workspace checks.
