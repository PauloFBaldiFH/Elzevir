# CN-03a
Goal: define version storage and validate reproducible section content before persistence.
Done: CN-02b merged at 6572d2251. Checked overlaps. ADR 0023 reserved by #1394.
Next: exercise corruption, exact round trips, invalid and partial inputs. Keep activation inaccessible.
Decision: use one canonical section with the production reader. No archive ownership change.
Dead ends: none.
Verify: cargo test -p elzevir-app --lib call_number
bdc5c4772 specified the format. The digest test failed with null before implementation and passed afterward. Added exact canonical decode, refusal reasons and tests. Next run the full focused checks before retiring this note.
262fec27c added exact round trips and diagnostics. Moved the preview parent to mod.rs per Clippy. Verify final test and browser results.
