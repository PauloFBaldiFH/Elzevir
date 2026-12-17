# Local schedule status

## Goal

Show when the local daily backup is next eligible and what happened to the last local request. Verify late startup, failure and restart with disposable data.

## Done

Inspected the worker, policy, history, CLI and live panel. The history has a durable calendar claim but no reliable distinction between manual and daily local requests. The specification is in cab78907. Draft PR #1157 now includes the forecast, latest local result, calendar and terminal tests and a live late-start scenario.

The calendar, IPC and terminal tests passed. Live Linux tests verified late startup, a blocked backup folder, restart, manual recovery, pause and retention of the newest owned archive and an unrelated file. A stale plan edit was refused. The legacy disk alias reported a failed transfer with an intact verified local archive. The README change on main invalidated the installation link in docs/operations.md. Pointing to the new heading fixes the documentation check.

## Next

Finish workspace checks including the skipped-date and invalid policy tests. Remove this file and mark the PR ready.

## Decisions

Keep historical files and IPC compatible. Use the worker's persisted claim and time zone. Select the latest local backup by queue order, independent of WebDAV jobs.

## Dead ends

Timestamps alone cannot identify a scheduled job and wall clocks can move backwards.

## How to check

Run cargo test --locked -p elzevir --bin elzevir schedule, cargo test --locked -p elzevir-panel schedule, and python3 tools/panel/capture_schedules.py --output /tmp/schedules. Run workspace formatting, Clippy, nextest, cargo deny and cargo xtask ci.
