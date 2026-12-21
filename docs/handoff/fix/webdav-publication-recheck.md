Goal: Detect destination changes and insufficient space during Windows publication.
Done: Inspected local publication on 5c462c618 and checked for overlapping PRs.
Next: Exercise changing capacity with real temporary files, implement checks and validate.
Decisions: Use the WebDAV part interval, existing local errors and explicit retry.
Dead ends: Do not exhaust a shared disk or modify machine quotas.
How to check: cargo test -p elzevir --bin elzevir object_storage and python3 e2e/webdav-upload-restart.py target/debug/elzevir.
