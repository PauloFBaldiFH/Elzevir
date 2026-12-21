# CN-04a
Goal: verify section history and content before accepting a SQLite snapshot.
Done: #1436 merged. Base df155a13d, ADR 0024 proposed. No overlaps.
Next: prove tampered snapshots pass current preflight, implement and retest.
Decision: use the common read-only check shared by creation and recovery.
Dead ends: none.
Verify: cargo test -p elzevir-store --test catalog_settings --test backup
