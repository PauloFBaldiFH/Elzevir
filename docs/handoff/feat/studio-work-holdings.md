# Holdings by Work

## Goal
One row per Work with counts of Instances, Items and withdrawn Items, including Works with zero descendants.

## Done
Checked native indexes, existing population and membership filters, Report Studio roadmap and concurrent PRs. No overlap.
d453840fc opened #1245. Built the baseline and specified the new projection. Population tests fail before implementation because the source is missing. Added keyboard and export checks.
c43b25bf0 recorded the contract. Integrated #1244 without overlap. Implemented the typed fields, fixed read, model, labels, scope, benchmark and keyboard comparison check. SQLite EXPLAIN uses instances_by_work and items_by_instance without a temporary sort for initial and seek pages.

## Next
Verify counts, keyboard controls, SQL and exports. Run the workspace checks and compare timings.

## Decisions
Keep works_v1 stable. Use a separate version 13 projection for exact counts. Count Instances independently of the number of Items. A filter on a Work selects the whole Work and never restricts the child totals. Retain the existing withdrawal flag interpretation.

## Dead ends
None.

## How to check
Run population tests, the Studio Chromium flows, inventory preview timings and workspace gates.
