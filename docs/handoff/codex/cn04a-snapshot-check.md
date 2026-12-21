# CN-04a
Goal: verify section history and content before accepting a SQLite snapshot.
Done: #1436 merged. Base df155a13d, ADR 0024 proposed. No overlaps.
Next: prove tampered snapshots pass current preflight, implement and retest.
Decision: use the common read-only check shared by creation and recovery.
Dead ends: none.
Verify: cargo test -p elzevir-store --test catalog_settings --test backup

de0caf2e4: preflight accepted damaged inactive content before the change.
Implemented streaming event checks, production decode and comparison against
the audit payload for all published versions and baselines. Tests include
a replacement with another valid content/digest pair and a removed rollback.
Next: verify both recovery paths, lint and check against current main.
