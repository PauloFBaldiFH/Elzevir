# CN-03b
Goal: immutable SQLite section history with verified rollback, no activation UI.
Done: inspected e4a906a31 and proposed ADR 0024. #1409 may take migration 223.
Next: test storage, implement writer, recheck migration ordering and rewind scripts.
Decision: latest append-only event is the pointer. Revision zero captures a reviewed file baseline.
Dead ends: none.
Verify: cargo test -p elzevir-store --test catalog_settings

99b267128: specification and red integration tests (missing command and store API).
Implemented section commands, migration 223, verified reads and rollback.
Restart, concurrent writes, injected failure and corruption passed. Export and
import digest passed. Extracted command kind after Clippy flagged function length.
Next: verify permission coverage, schema, app/domain and migration ordering.

8aa95dab7 implements the writer. 7720cbbdc merges a673d58f7 and moves storage
after migrations 223–226. Schema replay needs IF NOT EXISTS, as exercised by
the OCLC migration test. The test administrator needs StaffAccounts to create
the restricted desk user. Rerunning targeted tests and CI checks.
