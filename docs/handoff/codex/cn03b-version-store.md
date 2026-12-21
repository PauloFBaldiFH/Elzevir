# CN-03b
Goal: immutable SQLite section history with verified rollback, no activation UI.
Done: inspected e4a906a31 and proposed ADR 0024. #1409 may take migration 223.
Next: test storage, implement writer, recheck migration ordering and rewind scripts.
Decision: latest append-only event is the pointer. Revision zero captures a reviewed file baseline.
Dead ends: none.
Verify: cargo test -p elzevir-store --test catalog_settings
