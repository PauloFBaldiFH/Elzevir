# Register two existing patron History screens
- Goal. Restore check-entries on main where #1321 and #1317 met.
- Done. Reproduced the two missing entries. Read history.md section 7, the routes, the record links and the permission check.
- Next. Register both as records, regenerate and verify.
- Decisions. Reuse the current History link and circulation access. No new navigation or exception.
- Dead ends. None.
- How to check. cargo xtask codegen, cargo xtask ci and the existing part_history tests.
