# WebDAV recovery temporary file identity

Goal. A cancelled, failed or completed download must leave an unrelated file at a reused temporary name untouched and must never publish it as a backup.

Done. Inspected the worker on e3c61fcba and the portable and Windows tempfile implementations. No open pull request overlaps this change. This commit records the specification.

Next. Reproduce a name swap during local publication, protect cleanup and the final move, then run the complete checks and verify both Windows jobs after integration.

Decisions. Compare the open file with the directory entry without following links. Keep the exclusive Windows transfer handle and existing history outcomes. Use existing dependencies.

Dead ends. A digest computed over the transfer bytes cannot establish which file occupies a name. Reopening the same handle on Windows does not look up the entry.

How to check. Run `cargo test --locked -p elzevir --bin elzevir object_storage::`, `python3 e2e/webdav-upload-restart.py target/debug/elzevir`, the checks in CLAUDE.md and the native Main jobs.

Done. Specification in 2b0d1d778. This commit adds real filesystem transitions in temporary folders. On Linux, `cargo test --locked -p elzevir --bin elzevir object_storage::download::` passed the prior 15 tests and failed all three new ones. Cancellation and loss of capacity removed the replacement. Swapping during the final folder check returned success for a different file of equal length.

Next. Protect the entire local copy, the final move and cleanup of a failed move. Re-run the red cases on the same filesystem.
