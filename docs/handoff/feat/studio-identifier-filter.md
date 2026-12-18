# Instance identifier membership

## Goal
Filter Instances and Items by their own bf:identifiedBy kinds, with the shared typed SQL and block editor contract. No values or qualifiers.

## Done
0657a0587 checked the updated domain labels. The two Studio templates now exercise the full list and select OCLC alongside ISBN, DOI and the parameter.
ea8a15dab passed local gates, keyboard runs, benchmarks and the required CI jobs. The integration job failed twice. Merged #1222 from main and found the new OCLC type changes the expected code list.
65fee1514 passed the 16 membership tests, Clippy, xtask checks, Portuguese keyboard flows, mixed filters, permissions, exports and definition transfer. Await the English parameter checkbox before counting its group after navigation. Integrate #1220.
9770def63 closed the initial handoff. Clippy also flagged the template handler. Split input construction from rendering and repeat the checks.
eec3b6fa3 fixed the template lifetime. Extracted the two identifier fixtures to keep the benchmark entry point within the workspace line limit.
fd7b10533 centralized filter eligibility. All 16 membership tests pass. Pass each named list directly from the view model to avoid borrowing a temporary array in Askama.
b3036c0aa implemented the filter. Centralized the allowed source check and corrected reference handling in the shared Askama picker loop. Rerunning the affected checks.
e0cde82ff specified the filters. Added parent-aware membership lookup, named controls, templates and benchmark. Adjusted the negative example to the existing parenthesized NOT block grammar.
635d02e99 opened #1221. Two membership regressions fail with Filter on the prior catalog. Captured the baseline binary. SQLite EXPLAIN used the global kind/value index on a plain equality, so constrain the lookup by Instance.
Reviewed the projection keys, fixed membership queries, existing control for code lists and native identifier labels. Started on 2f7d932fc after #1217.

## Next
Cover OCLC in the keyboard check, labels and class expectations. Repeat checks.

## Decisions
Declare the parent field for each membership. Use the existing combined operand budget, snapshot, picker and named templates. Only instances_v1 and inventory_v2 gain the predicate.

## Dead ends
None.

## How to check
Run the report subject tests, Studio browser flow, inventory preview benchmark and workspace checks from CLAUDE.md.
