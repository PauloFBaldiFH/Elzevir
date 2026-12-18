# Instance identifier reporting

## Goal
Expose a typed versioned source for ordered bf:identifiedBy entries on Instances, with counts, SQL, blocks and full exports. Keep values and qualifiers out of the projection.

## Done
Reviewed the native identifier table, RDF mapping, catalog, Work detail pagination and keyboard checks. No overlap with open PRs.

## Next
Specify the source, exercise failing tests, implement and check the end-to-end path. Measure inventory and detail preview costs. Run the workspace gates.

## Decisions
Use version 12. Page by Instance and position. Include the parent Work ID and a first-entry flag for represented Instances. Share the native identifier class mapping with RDF.

## Dead ends
None.

## How to check
Run cargo test --locked -p elzevir-store --lib reports::population_tests, the Studio browser suite, inventory_preview and all checks in CLAUDE.md.
