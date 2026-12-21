Goal: Distinguish local WebDAV recovery failures in terminal history and warn about partials.
Done: Inspected the typed per-job recovery states on 353662f7a.
Next: Test both languages at 80x24, implement and validate.
Decisions: Use only existing receipt-bound observations. No changes to files or storage.
Dead ends: The latest archive result cannot explain older attempts.
How to check: cargo test -p elzevir-panel --test live download, cargo xtask ci, cargo nextest run --workspace, cargo deny check and clippy.
4a678d93b opened handoff. The 80x24 test showed Failed for all five jobs. Next map four local outcomes and clarify interrupted guidance.
b81ef7ac4 covered each failure. Four download tests now pass. Next run the full workspace and GitHub checks.
