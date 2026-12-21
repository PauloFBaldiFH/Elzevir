Goal: Stop multipart recovery before requesting another part after a detected destination change or space shortage.
Done: Reviewed the worker and TUI error contract at 2933e14b0. No overlapping PR.
Next: Reproduce on loopback, cover changing capacity, implement and validate.
Decisions: Reuse existing local errors. No automatic retry, file reuse or directory sweeps.
Dead ends: Final publication checks alone cannot stop redundant network requests.
How to check: python3 e2e/webdav-upload-restart.py target/debug/elzevir and cargo test -p elzevir --bin elzevir object_storage.
97c9732d1 started handoff. The loopback fixture observed the third GET after directory replacement. Next implement destination and remaining-space checks.
e6e6a2b71 added the failing scenarios. All 30 object storage tests, loopback HTTPS and the bilingual PTY passed after implementing the checks. Next full CI.
