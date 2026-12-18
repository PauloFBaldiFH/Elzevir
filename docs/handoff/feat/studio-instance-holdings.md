# Holdings by Instance

## Goal
Report the number of Items and withdrawn Items for each Instance. Include empty Instances. Keep counts separate across editions of a Work.

## Done
Checked the roadmap, the Work holdings projection and concurrent PRs at 92472a475. No overlap.

## Next
Specify and test the counts and identifier filters. Implement the projection and template, then run the browser, benchmark and workspace checks.

## Decisions
Reuse the catalog measures and Work holdings chart. Preserve instances_v1 and existing grants. Keep Work membership at the Work and match identifier kinds only on the selected Instance.

## Dead ends
None.

## How to check
Run cargo test --locked -p elzevir-store --lib reports::population_tests, the Studio browser test, inventory_preview and workspace checks.
