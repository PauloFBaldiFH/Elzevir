# W3-18, part 2: register and lend in the patron's record

**Goal:** a code that nothing in the collection has offers the minimal record in the patron's record, and the book leaves lent. Specification: `docs/specs/circulation/desk-record.md`, section 5. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the whole part, with `crates/elzevir/tests/desk_record_loan.rs` and `e2e/desk-record.mjs`. It ends W3-18 and the lane.

**Next:** open after W3-18 part 1 is on main; merge main, run the checks, delete this file.

**Decisions**

- Built over #1622 (W2-07 part 2), which rewrites the answer of the record's operations: it has to be on main first.
- Two commands, not one: the record stays when its loan is refused.
- The offer starts closed and the focus stays in the barcode box, because a code not found is usually misread.

**How to check:** `cargo nextest run -p elzevir --test desk_record_loan --test desk_record_page --test loan_refusal_lines`, `cd e2e && node desk-record.mjs ../target/debug/elzevir chromium`.
