# CN-03d
Goal: bind an in-process review to exactly one publication, keeping activation private.
Done: #1434 merged, base 0569816b7. ADR 0024 remains proposed. No path overlaps.
Next: red tests for stale reviews, refusal and rollback, implement and verify.
Decision: use an opaque in-memory review, verify again from submitted data, never deserialize a command.
Dead ends: none.
Verify: cargo test -p elzevir-store --test catalog_settings
