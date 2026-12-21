Goal: Detect destination changes and insufficient space during Windows publication.
Done: Inspected local publication on 5c462c618 and checked for overlapping PRs.
Next: Exercise changing capacity with real temporary files, implement checks and validate.
Decisions: Use the WebDAV part interval, existing local errors and explicit retry.
Dead ends: Do not exhaust a shared disk or modify machine quotas.
How to check: cargo test -p elzevir --bin elzevir object_storage and python3 e2e/webdav-upload-restart.py target/debug/elzevir.
c6bcdf661 opened handoff. With capacity dropping to zero after 8 MiB, the staging loop did not consult it again. Next recheck at part boundaries.
14367623f covered the lost-space case. 31 storage tests passed after the fix. Next verify loopback recovery and the full workspace.
