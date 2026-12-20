# Handoff: W1-15 PR 2 (migration 216, history from the log)

**Goal:** link the commands already in `audit_log` to the entities they touched, so the per-entity history (W1-15 PRs 3 and 4) starts with the past and not empty. Done when migration 216 backfills `audit_entities` from the logged JSON, is proven a subset of what the store links live, is idempotent, and is measured on 1,000,000 rows.

**Done:** migration 216 (`SELECT 1;` plus the Rust hook `ENTITY_HISTORY_VERSION` in `schema.rs`), `PAST` table and `backfill` in `crates/elzevir-store/src/audit_entities.rs`, rewind headers, spec `docs/specs/catalog/history.md` section 4 item 7, test `migration_216_backfills_from_the_log_what_the_store_links_live`.

**Next:** PR 3 (history frame for patron, Item, hold and account line), PR 4 (other entities), then W1-9 and W1-8a.

**Decisions:** creations are not backfilled (their id is only in the result, not logged); catalog kinds are left to migration 37 and live linking; barcode and login resolve at migration time; only integer JSON values link (anonymized fields are null).

**Dead ends:** none.

**How to check:** `cargo nextest run -p elzevir-store -E 'binary(audit_entities)'`; measurement: a throwaway test inserting 1,000,000 `audit_log` rows and 20,000 Items, `PRAGMA user_version = 215`, reopen in release (3.1 s, 1,300,000 links).
