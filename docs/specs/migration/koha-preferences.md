# Koha preferences to `elzevir.toml` (v0)

> Status: v0, task 5.3 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5, approved by Paulo on 2026-11-26), following the design in §3.4 of that document. Basis: [preference triage](../../architecture/06-sysprefs-triage.md) (`tools/sysprefs-triage.json`) and the dump reader from [patron migration](koha-patrons.md). Acceptance criterion: **the oracle's preferences produce a valid `elzevir.toml`, and the remaining preferences are listed for review**.

Koha stores about 900 system preferences as untyped text. Elzevir adds fields to `elzevir.toml` only when justified by doc 06. This command imports preferences that already have a field and lists the remaining preferences the library changed from the Koha defaults for review.

## 1. Behavior

### The command

1. `elzevir import-koha-prefs DUMP` reads the `systempreferences` table (columns `variable` and `value`) from a Koha 26.05 database dump, using the same reader as patron migration. It accepts the full `koha-dump` or just that table (`mysqldump`), with or without gzip compression. It also reads `categories` (`categorycode`, `description`) and `branches` (`branchcode`, `branchname`) when the dump has them, to turn the codes of item 4 into names. It skips other tables without storing them, opens no data directory, and writes no files. It writes `elzevir.toml` to standard output and the report to standard error. The library can redirect the output (`elzevir import-koha-prefs koha.sql.gz > elzevir.toml`) or copy selected settings into its existing file.
2. A dump missing the table or repeating a preference is rejected, with the position reported. A `NULL` value counts as empty.
3. Before writing, the command checks the text with the same reader the server uses at startup, including checks for unknown keys and invalid values. It writes only output that passes validation.

### Where each preference goes

4. **With a field.** Preferences the triage maps to a field (`campo` in `tools/sysprefs-triage.json`) go to that field.
   - When `DefaultLongOverdueDays` and `DefaultLongOverdueLostValue` are both set, they become `[circulation.long_overdue]` with `days` and `lost_status`, as `longoverdue.pl` reads them when run without `--lost`. Set `charge = true` when `DefaultLongOverdueChargeValue` matches the lost status, because Koha charges only in that case ([account](../circulation/account.md), items 20 to 22). With only one of the pair set, Koha skips the job and the command omits the section.
   - Enabling `ExpireReservesMaxPickUpDelay` (a value other than empty or `0`, as Perl reads it) becomes `expire_waiting = true` in `[circulation.holds]` ([holds](../circulation/holds.md), item 18).
   - Disabling `SuspendHoldsOpac` (`0`) becomes `patrons_suspend = false` in `[circulation.holds]` ([patron account](../opac/patron-account.md), item 25a). Enabled is the default on both sides and is omitted.
   - `ManualRenewalPeriodBase` = `now` becomes `renewal_base = "now"` in `[circulation]` ([renewal](../circulation/renewal.md), item 5). `date_due` is the default on both sides and is omitted.
   - `AutomaticRenewalPeriodBase` = `now` becomes `automatic_renewal_base = "now"` in `[circulation]` ([automatic renewal](../circulation/automatic-renewal.md), item 6). `date_due` is the default on both sides and is omitted.
   - `AutoRenewalNotices` = `never` or `cron` becomes `automatic_renewal_notices = false` in `[circulation]` ([automatic renewal](../circulation/automatic-renewal.md), item 13). `preferences` is the default on both sides and is omitted.
   - `AllowPatronToControlAutorenewal` = `1` becomes `patrons_control_automatic_renewal = true` in `[circulation]` ([automatic renewal](../circulation/automatic-renewal.md), item 16). `0` is the default on both sides and is omitted.
   - Disabling `QueryAutoTruncate` (`0`) becomes `complete_words = false` in `[search]` ([search](../catalog/search.md), item 5a). Enabled is the default on both sides and is omitted.
   - `BorrowerRenewalPeriodBase` = `dateexpiry` or `combination` becomes `enrolment_renewal_base = "expiry"` or `"combination"` in `[circulation]` ([patrons](../circulation/patrons.md), item 27). `now` is the default on both sides and is omitted.
   - Disabling `PreserveSerialNotes` (`0`) becomes `carry_notes = false` in `[serials]` ([receiving](../serials/receiving.md), item 20). Enabled is the default on both sides and is omitted.
   - `makePreviousSerialAvailable` = `1` becomes `previous_issue_loanable = true` in `[serials]` ([receiving](../serials/receiving.md), item 23). `0` is the default on both sides and is omitted.
   - `SerialsDefaultEmailAddress` and `SerialsDefaultReplyTo` become `claims_from` and `claims_reply_to` in `[serials]` ([late issues](../serials/late-issues.md), item 22), trimmed. Empty is the default on both sides and is omitted; a value that is not one e-mail address goes to `[koha_legacy]` (item 6).
   - `autoBarcode` = `incremental` becomes `auto_barcode = "incremental"` in `[catalog]` ([receiving](../serials/receiving.md), item 22.5). `OFF` is the default on both sides and is omitted; Koha's other formats (`annual`, `hbyymmincr`, `EAN13`) have no field and stay in `[koha_legacy]` for review.
   - A set `PatronAnonymizeDelay` becomes `anonymize_expired_days` in `[privacy]` ([LGPD](../circulation/lgpd.md), item 14).
   - `OpenLibraryCovers`, `GoogleJackets` and `OPACAmazonCoverImages` become `sources` in `[covers]`, listing those that are on in Elzevir's order (`open_library`, `google`, `amazon`) ([covers](../catalog/covers.md), item 28). All three on is Elzevir's default and is omitted; none on writes `sources = []`, and the report says so. A dump without any of the three writes nothing.
   - Enabling `OAI-PMH` writes `[oai]` with any populated fields among `repository_identifier` (`OAI-PMH:archiveID`), `max_count` (`OAI-PMH:MaxCount`), `repository_name` (`LibraryName`), `admin_email` (`KohaAdminEmailAddress`), and `base_url` (`OPACBaseURL` with `/oai` appended). The command sets `enabled = false` and adds a comment explaining that the repository address changes (Koha serves it at `/cgi-bin/koha/oai.pl`) and harvesters need notice before it goes live ([OAI-PMH](../opac/oai-pmh.md), item 2). When `OAI-PMH` is disabled, those preferences follow items 5 to 7.
   - `[opac]` takes password recovery, self-registration and changing one's details ([patron account](../opac/patron-account.md), items 28, 35 to 46, 47 and 50). Enabling `OpacResetPassword` writes `password_reset = false`, since recovery needs the mail server of `[notices.email]`, which Koha keeps outside its preferences. Enabling `PatronSelfRegistration` writes `self_registration` only with a `PatronSelfRegistrationDefaultCategory` the dump's `categories` has, because Koha offers no form without one (`opac-memberentry.pl`). The category becomes its name in the Elzevir (its `description`, or the code without one, as patron migration names it), and `PatronSelfRegistrationLibraryList`, split on `|`, becomes `self_registration_branches` with the names of the branches the dump has; a code it lacks is left out, as Koha offers no branch for it. Enabling `PatronSelfRegistrationVerifyByEmail` writes `self_registration_verify = true` and `self_registration = false`, so that no patron exists unverified before the mail server is set. A `PatronSelfRegistrationExpireTemporaryAccountsDelay` above `0` becomes `self_registration_waiting_days`. When recovery or verification is on, `OPACBaseURL` without the final `/` becomes `address`, and a comment above the section says to set `[notices.email]` and turn them on. A dump without `categories` or `branches` (the preferences table alone) leaves Koha's codes in their place, for the library to replace with names. `OPACPatronDetails` 0 writes `patron_details = false` and `AutoApprovePatronProfileSettings` 1 writes `approve_details = true` (items 47 and 50 there); their defaults write nothing.
5. **At default.** A preference without a field is discarded if its value matches the Koha 26.05 default (`installer/data/mysql/mandatory/sysprefs.sql`, with SQL escapes decoded). Mapped preferences set to their defaults are discarded too.
6. **Non-default.** An unmapped preference whose value differs from the default, a mapped preference whose value does not translate to its field (invalid number, zero lost status, one half of the long-overdue pair), or a preference unknown to Koha 26.05 goes to `[koha_legacy]` as a name and text value. Each has a comment giving the Koha default or indicating that it is not from Koha 26.05. The server accepts this section and ignores it. Use it as a review list, and see the [preferences page](koha-sysprefs.md) for the destination of each preference in Elzevir.
7. **Passwords and keys.** The command never writes values for preferences marked `segredo` in the triage (such as `AutoSelfCheckPass`, `SMSSendPassword`, and `GoogleOAuth2ClientSecret`). Non-default secrets appear in `[koha_legacy]` only as comments without values.
8. **Report.** The report contains names and counts only. It counts preferences read, discarded at defaults, mapped to each field, and placed in `[koha_legacy]` (with preferences not from Koha 26.05 counted separately), plus passwords excluded. When applicable it reminds the library to review and enable `[oai]`, to set `[notices.email]` and enable the `[opac]` options written turned off, and to replace Koha's codes in `[opac]` with names.

### The page

9. [`koha-sysprefs.md`](koha-sysprefs.md), "For Koha administrators: each system preference and its field", lists the Koha 26.05 preferences by tab, with their defaults and destinations in Elzevir (the field, or the triage destination and note). `cargo xtask codegen` generates it from the inventory and triage. CI (`codegen --check`) fails if the page is out of date.

## 2. Edge cases

1. Escapes in `sysprefs.sql` follow MySQL's format. `\n` is a newline and `''` is a quote. Defaults are compared after decoding.
2. Names with different capitalization (`opacuserjs` instead of `OPACUserJS`) refer to the same preference because Koha's column is case-insensitive. Two rows that differ only in case are duplicates (item 2).
3. A value containing quotes, backslashes, or line breaks is escaped as a TOML string and reads back identically.

## 3. Koha sources

- `systempreferences` (`variable`, `value`) and the defaults in `installer/data/mysql/mandatory/sysprefs.sql`, listed in `data/koha-26.05/sysprefs.json`.
- `misc/cronjobs/longoverdue.pl` (reads `DefaultLongOverdueDays`, `DefaultLongOverdueLostValue`, and `DefaultLongOverdueChargeValue`), `C4::Reserves::CancelExpiredReserves` (`ExpireReservesMaxPickUpDelay`), `Koha::Patrons::search_anonymize_candidates` (`PatronAnonymizeDelay`), `Koha::OAI::Server::Repository` (`OAI-PMH`, `OAI-PMH:archiveID`, `OAI-PMH:MaxCount`, `LibraryName`, `KohaAdminEmailAddress`), `opac-password-recovery.pl` (`OpacResetPassword`), and `opac-memberentry.pl`, `opac-registration-verify.pl` and `misc/cronjobs/cleanup_database.pl` (`PatronSelfRegistration*`), and `opac-memberentry.pl` with `Koha::Patron::request_modification` (`OPACPatronDetails`, `AutoApprovePatronProfileSettings`).

## 4. Parity

`livre` (configuration is an area for improvement, per CLAUDE.md). Unit tests in `elzevir-app::koha_prefs` cover each field, discarded defaults, non-default and unknown preferences, passwords, invalid values, incomplete pairs, and escapes. `elzevir-data` tests decoded defaults, and `crates/elzevir/src/config.rs` tests that `[koha_legacy]` accepts only text. `crates/elzevir/tests/cli.rs` verifies that the command generates `elzevir.toml` and a report from a full dump containing default, non-default, unknown, and secret preferences.

## 5. Deviations

- Doc 03 refers to the section as `[koha_legado]`. Its name is `[koha_legacy]`, in English like the other `elzevir.toml` sections.
- Koha deletes waiting patrons only when its cron passes `--del-exp-selfreg`, which the packaged daily cron (`debian/koha-common.cron.daily`) does not; the command writes `self_registration_waiting_days` from the preference alone, so a library whose cron did not pass it removes the line.
- Koha also stores configuration in `koha-conf.xml` (time zone, Z39.50, SMTP). This configuration sits outside the database and the command does not read it.
