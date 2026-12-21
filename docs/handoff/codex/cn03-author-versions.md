# CN-03a
Goal: define version storage and validate reproducible section content before persistence.
Done: CN-02b merged at 6572d2251. Checked overlaps. ADR 0023 reserved by #1394.
Next: exercise corruption, exact round trips, invalid and partial inputs. Keep activation inaccessible.
Decision: use one canonical section with the production reader. No archive ownership change.
Dead ends: none.
Verify: cargo test -p elzevir-app --lib call_number
