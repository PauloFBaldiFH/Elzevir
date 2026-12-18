# Instance identifier membership

## Goal
Filter Instances and Items by their own bf:identifiedBy kinds, with the shared typed SQL and block editor contract. No values or qualifiers.

## Done
Reviewed the projection keys, fixed membership queries, existing control for code lists and native identifier labels. Started on 2f7d932fc after #1217.

## Next
Specify mixed Work and Instance predicates, prove failure, implement, test and measure.

## Decisions
Declare the parent field for each membership. Use the existing combined operand budget, snapshot, picker and named templates. Only instances_v1 and inventory_v2 gain the predicate.

## Dead ends
None.

## How to check
Run the report subject tests, Studio browser flow, inventory preview benchmark and workspace checks from CLAUDE.md.
