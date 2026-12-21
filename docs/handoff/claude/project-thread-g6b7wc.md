# Handoff: W2-26 PR 2 (Privacy page and the patron's own data export)

**Goal:** the OPAC account gets a Privacy page (`/conta/privacidade`): what the library keeps about the patron (counted from the data export), for how long (sentences generated from the retention in force), how often staff opened the record (per month, no staff names), and a download of the patron's own data that is identical to the staff export, after the patron types their password again. Spec: `docs/specs/opac/patron-account.md` items 64 to 70; `docs/specs/circulation/lgpd.md` item 34.

**Done:** spec (this commit).

**Next:** app `own_data` (tallies, pure), port `PatronAccounts::own_data`, web `opac_privacy.rs`, template, Fluent, `/conta` link, WebConfig retention fields, tests `crates/elzevir/tests/privacy_page.rs`, checks, delete this file, open the PR ready.

**Decisions:** the download asks the password again (Pass 3 doc 60, S-SEG-08) and wrong passwords count toward the sign-in limit (as item 61); it is not logged (item 57's reasoning). Sections listed in a fixed order in the web; a test makes every export key have a label.

**How to check:** `cargo nextest run -p elzevir --test privacy_page`, `cargo nextest run -p elzevir-app own_data`.
