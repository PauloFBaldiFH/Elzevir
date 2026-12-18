# Handoff: task 11.7, the whole acquisitions switch

**Goal:** doc 03 task 11.7. `switch-from-koha` brings every acquisitions table and Koha's letters for the suggestion decisions, the basket's order and the claim of late lines; `verify-koha` compares them; on a fictional set written to the oracle and undone afterwards, every row arrives or is explained and each fund's ordered, spent and available amounts equal Koha's to the cent.

**Done:** the spec (#1242, merged): `docs/specs/migration/koha-cutover.md` steps 9c and 9d, `docs/specs/migration/koha-verification.md` items 30 to 33. a: letters switch (this pull request).

**Next**, one pull request each, in order:
1. a: letters switch (dump `Table::Letters`, app reader and translation, `CirculationCommand::MigrateKohaNoticeTexts` (`circ.migrate_koha_notice_texts`), store `notices::migrate_koha_texts`, CLI `koha_letters_cli.rs` after the invoices, report). Written and tested in the lane A session; it opens as its own pull request once this spec is approved.
2. b1: verify-koha items 31 (notice texts) and 32 (acquisitions permissions), written and tested in the lane A session on top of a. b2: item 30 (fund amounts), Koha's figures computed from the dump's rows as `GetBudgetHierarchy` does, Elzevir's with `fund_totals` from the store.
3. c: `tools/koha-parity/acquisitions_whole_switch.pl`, the recording and the binary test (item 33). Warn the other phase 11 threads before writing to the oracle.

**Decisions:** a letter is brought only when it translates exactly; rows with placeholders Elzevir lacks (every Koha sample has one) are left out and named in the report (Elzevir's default applies).

**How to check:** `cargo xtask check-english`.
