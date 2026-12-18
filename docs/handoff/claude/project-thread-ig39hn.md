# Handoff: task 11.7, the whole acquisitions switch

**Goal:** doc 03 task 11.7. `switch-from-koha` brings every acquisitions table and Koha's letters for the suggestion decisions, the basket's order and the claim of late lines; `verify-koha` compares them; on a fictional set written to the oracle and undone afterwards, every row arrives or is explained and each fund's ordered, spent and available amounts equal Koha's to the cent.

**Done:** the spec (this pull request): `docs/specs/migration/koha-cutover.md` steps 9c and 9d, `docs/specs/migration/koha-verification.md` items 30 to 33.

**Next**, one pull request each after Paulo approves the spec:
1. a: letters switch (dump `Table::Letters`, app reader and translation, notice text command `MigrateKoha`, store, CLI step 9d, report).
2. b: verify-koha items 30 (fund amounts), 31 (notice texts) and 32 (acquisitions permissions).
3. c: `tools/koha-parity/acquisitions_whole_switch.pl`, the recording and the binary test (item 33). Warn the other phase 11 threads before writing to the oracle.

**Decisions:** a letter is brought only when it translates exactly; Koha's English sample and rows with placeholders Elzevir lacks are left out and named in the report (Elzevir's default applies).

**How to check:** `cargo xtask check-english`.
