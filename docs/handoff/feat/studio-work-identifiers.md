# Works by identifier type

## Goal
Filter Works once by the identifier kinds on any of their Instances. Reuse the typed catalog and the named checkbox list.

## Done
Reviewed #1221, the native Instance and identifier indexes, typed parent keys, query isolation and the expansion plan. No overlapping open PRs.

## Next
Specify the Work path, exercise the new tests, implement and verify the two editors and exports.

## Decisions
Use a separate Work-only predicate to preserve the existing edition-specific meaning on Instances and Items. Never copy identifier text. Include Instances without Items.

## Dead ends
None.

## How to check
Run report membership tests, keyboard and SQL browser checks, inventory_preview benchmarks and the workspace gates.
