# Studio execution history
## Goal
Show recent successful Studio actions from the operator's audit entries, without recording inputs or output data.
## Done
Reviewed Guided.pm execute_query and Guided.t last_run, ADR 0009, the single writer and Studio response paths. #1428 edits category selection in another section.
## Next
Reproduce the missing history, implement the audit and check all delivery paths.
## Decisions
Prepared responses only. Verify a private revision against its stored definition. No new results store.
## Dead ends
None.
## How to check
Run cargo test --locked -p elzevir --test patrons studio_runs and cargo xtask ci.
