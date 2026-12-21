# Handoff: CN-04b, resolve managed author sections at generation time

## Goal

CN-04b of the [call number roadmap](../../architecture/call-number-roadmap.md):
generation reads one consistent view of managed (SQLite) and file sections,
pins the revisions each preview used, refuses a stale preview on apply and
proves that a switch never renumbers saved Items. No activation route.

## Done

- Branch created from main `b7bdce0` (CN-04a #1442 merged).

## Next

1. App `call_number::tables` (resolved view, pin), store read with a
   content-addressed cache, `CatalogSettingsStore::author_tables`.
2. Grid suggestion, preview and profile validation use the view.
3. Preview returns a pin; `POST .../exemplares/chamada/vigente` checks it;
   the grid checks before applying.
4. Store test of a live switch and concurrent reader; server test of
   restart and rollback with saved Items unchanged.
5. Spec section 17, roadmap row, checks, draft PR.

## Decisions

- A managed section shadows the file section with the same ID. A corrupt
  managed section refuses generation for that section only.
- Cache keyed by format and SHA-256: content with a verified digest is
  immutable, so a hit never serves other content.
- The pin covers the profiles a preview used and the state of each section
  they consult (managed revision, version and digest, or a digest of the
  file section). Settings inspection of managed sections is deferred.

## Dead ends

None yet.

## How to check

```sh
cargo test -p elzevir-app --lib call_number
cargo test -p elzevir-store --test catalog_settings
cargo test -p elzevir --test catalog_settings_page
```
