# Privacy policy

> Status: v0. Asked for by Paulo on 2026-12-21. The Microsoft Store requires a privacy policy for every Win32 product, with its address given in Partner Center ([Store Policies](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies) 7.20, section 10.5.1).

The policy is [PRIVACY.md](../../../PRIVACY.md), with its Brazilian Portuguese version in [PRIVACY.pt-BR.md](../../../PRIVACY.pt-BR.md). It tells apart what the author of Elzevir receives (nothing) from what each library keeps about its patrons.

## 1. Behavior

1. **Two texts, one content.** The two files say the same thing and change together, with a new version date in both.
2. **Only what the code does.** Each statement about data kept or sent is checked in the code. A pull request that adds or changes a connection to the internet, a kind of personal data kept, or a period changes the two files and the table of section 2 in the same pull request.
3. **Where it is linked.** The operator menu of the staff header has "Privacy policy". The patron's Privacy page ([patron account](../opac/patron-account.md), items 64 to 70) links it at the end, because that page is about the library's data and the policy is about the program. Both READMEs link it.
4. **The link.** It opens the file of the interface's language on GitHub, in a new tab, with `rel="noopener noreferrer"`. Nothing is requested before the person follows it. In the desktop window it opens in the system's browser ([desktop app](desktop-app.md), item 6).
5. **Contact.** The policy names the public issues of the repository as the contact until Paulo chooses another.

## 2. Connections to the internet

What was checked on 2026-12-21, on `main` at `f8241036`. "Default" is what happens in a new installation.

| Connection | Code | Default | Setting |
| --- | --- | --- | --- |
| Release list, `api.github.com` | `crates/elzevir/src/release.rs`, called by `panel_cli.rs` when the panel opens and by `desktop/src/updates.rs` after 30 seconds and daily | on | none |
| Update packages and rclone, `github.com` | `release.rs`, `managed_tools.rs`, `desktop/src/updates.rs` | asked for | none |
| Cover lookups by the server: `openlibrary.org`, `covers.openlibrary.org`, `archive.org`, `books.google.com`, `images-na.ssl-images-amazon.com` | `crates/elzevir/src/cover_run.rs`, `cover_finder.rs` ([covers](../catalog/covers.md), items 18 to 34) | on, hourly | `[covers] sources` |
| Cover pictures by the reader's browser: `books.google.com`, `images-na.ssl-images-amazon.com` | page policy in `crates/elzevir-web/src/security.rs` (covers, items 12 and 27) | on | `[covers] sources` |
| Candidate covers by the staff member's browser | `crates/elzevir-web/src/cover_choices.rs` (covers, item 33) | asked for | `[covers] sources` |
| Mail server | `crates/elzevir/src/notice_mail.rs` | off | `[notices.email]`; a copy for the library with `[notices] notice_copy_to`, and how many mistakes and problems the public reported with `mistakes_to` and `problems_to` |
| WhatsApp and SMS gateways, Telegram | `notice_phone.rs`, `notice_telegram.rs` | off | `[notices.whatsapp]`, `[notices.sms]`, `[notices.telegram]` |
| Draft and authority sources (SRU, Z39.50) | `draft_search.rs`, `crates/elzevir-sources` | none listed | the library's list of servers, first filled from `[[draft_sources]]` |
| AI provider | `crates/elzevir-ai`, `capture_provider`, `assistant_host` | off | the AI Center (`/equipe/admin/ia`), or `[ai]`, `[[ai_profiles]]` |
| Numbers and dates of a patron, to the AI provider | `crates/elzevir-app/src/assistant/patron.rs` and `renewal.rs` ([assistant](../interface/assistant.md#212-questions-about-a-patron), items 2.12, 5.6 and 5.9) | off | "Questions about patrons" in the AI Center |
| Backups to WebDAV, S3 and rclone destinations | `object_storage`, `cloud` | off | the operations panel |
| Google (`accounts.google.com` in the person's browser; `oauth2.googleapis.com` and `www.googleapis.com` from the server) | `object_storage/google.rs` ([cloud](cloud.md#google-drive)) | off | the panel's Backup section, `elzevir storage google` |
| Certificate authority, `acme-v02.api.letsencrypt.org` or the one chosen | `crates/elzevir/src/publishing/` ([publishing](publishing.md)) | off | the panel's Access section, `elzevir publish` |
| Cloudflare, through the library's own tunnel; the library's own public address, to check it | `crates/elzevir/src/publishing/tunnel.rs`, `visitor.rs` ([tunnel](tunnel.md)) | off | the panel's Access section, `elzevir publish start --tunnel` |
| Names read from a Koha | `koha_codes.rs` | asked for | the command's arguments |

## 3. Origin in Koha

Koha has no privacy policy of its own. Its `GDPR_Policy` and `PrivacyPolicyURL` preferences serve the library's own policy, which is not part of this item.

## 4. Parity

Outside parity areas.

## 5. Out of this version

- The library's own privacy notice for its patrons, with its address and consent.
- A setting that turns the update check off.
