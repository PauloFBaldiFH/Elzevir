# Instance identifier reporting

## Goal
Expose a typed versioned source for ordered bf:identifiedBy entries on Instances, with counts, SQL, blocks and full exports. Keep values and qualifiers out of the projection.

## Done
9a45c39db specified version 12. Implemented projection, typed catalog, RDF mapping, templates and localized labels. Benchmark mode added. Verification in progress.
dcb7efe99 opened #1217. Added source contract, store and keyboard regressions. Both new population tests fail against the old catalog. Baseline benchmark executable built on this host.
Reviewed the native identifier table, RDF mapping, catalog, Work detail pagination and keyboard checks. No overlap with open PRs.

## Next
Check the end-to-end path. Measure inventory and detail preview costs. Run the workspace gates.

## Decisions
Use version 12. Page by Instance and position. Include the parent Work ID and a first-entry flag for represented Instances. Share the native identifier class mapping with RDF.

## Dead ends
None.

## How to check
Run cargo test --locked -p elzevir-store --lib reports::population_tests, the Studio browser suite, inventory_preview and all checks in CLAUDE.md.
