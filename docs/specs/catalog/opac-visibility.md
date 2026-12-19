# Hiding an Instance from OPAC (v0)

> Status: v0, task 2.15. Basis: [editing](editing.md), [search](search.md), and [MARC21 mapping](marc21-mapping.md). Task criterion: **a hidden Instance stays out of OPAC search and its record page, remains in staff, and exports `942 $n`**.

## 1. Behavior

1. Every Instance has a **hidden from OPAC** flag, off by default. It controls how the library displays the record, so it stays outside BIBFRAME and RDF (like Koha's `biblio.opac_suppressed` column outside descriptive MARC).
2. On import, `942 $n` with value `1` (after trimming) enables the flag. `0`, another value, or no subfield leaves it disabled.
3. On export, an Instance whose flag changed since import writes `942 $n 1` when hidden. When visible again, it writes `942 $n 0` if the record already had `$n`. Otherwise, it leaves the subfield absent. Export an unedited record as stored (lossless round trip).
4. Migration 38 creates the column and enables the flag for stored Instances whose source record has `942 $n 1`.
5. The Instance form has a **Hide from OPAC** checkbox under administrative metadata. The change is the `OpacHidden` edit part, increments the Instance's `row_version`, and appears in its [history](history.md). The focused block fields display "Hidden from OPAC" when enabled.
6. OPAC search excludes hidden Instances, including from the total. The `/record/{id}` page for a hidden Instance returns 404, as for a missing Instance. Staff search and screens still show hidden Instances.
7. **The database decides, at once (evolution roadmap item W1-1).** A hidden Instance leaves every public path the moment the change commits, before the indexer catches up: OPAC search, its total and pages, its facets and the live count of the advanced panel, browsing, the home carousel, public lists, the REST API (`/api/v1/search` and `/api/v1/instances/{id}`), SRU, Z39.50, OAI-PMH, and the guided discovery, which opens the OPAC search. The index still carries the flag, as a cheap filter for the documents it holds up to date. The database is the source of truth for the rest: before taking a searcher, every public query reads, through the store's read pool, the Instances hidden from the OPAC among those with a reindex effect after the cursor of the newest searcher (`OpacVisibility::hidden_after`), and leaves them out too. That window is short while the indexer keeps up and costs one range read of the outbox. With more than 4,096 effects waiting (a new or rebuilt index), it reads every hidden Instance instead, which is cheaper than the backlog. While the database hides more than the index knows, facet counts are counted afresh rather than read from the cache kept per searcher generation. Showing an Instance again takes effect when the indexer reindexes it: until then the index's flag keeps it out, so a race never shows what the staff hid. When the database cannot be read, the public query fails rather than answer without it. The record page, its exports, OAI-PMH and the guided discovery also read the flag from the database, as before.

## 2. Source in Koha

- `C4::Biblio::TransformMarcToKoha` reads `biblio.opac_suppressed` from `942 $n` (default framework mapping).
- With `OpacSuppression` enabled, OPAC search filters on `suppress:false` and `opac-detail.pl` calls `C4::Output::redirect_if_opac_suppressed`, which redirects to `errors/404.pl` (or `opac-blocked.pl` with `OpacSuppressionRedirect`).

## 3. Parity

`livre`: interface. Intentional differences: the flag always applies without the `OpacSuppression` preference. There is no `OpacSuppressionRedirect` or `OpacSuppressionByIPRange` (a hidden page always returns 404). In Koha the search filter reads the `suppress` index field, which follows the record only when the indexer has processed it (`Koha::SearchEngine::Elasticsearch::Indexer::update_index_background` enqueues an `UpdateElasticIndex` background job; Zebra reads its queue), while `opac-detail.pl` reads the database: a suppressed record stays in OPAC results until then. Elzevir closes that window (item 7), because a record withdrawn from the public (a cataloguing error, a court order, sensitive material) must not stay announced; this is an improvement in a `livre` area, not a parity deviation.

Tests: `crates/elzevir-app/tests/marc_round_trip.rs` (`942 $n` both ways), `crates/elzevir/tests/opac.rs` (OPAC search and page, staff search, and export), `crates/elzevir/tests/opac_visibility.rs` (item 7: every public surface with the index pending, indexed, rebuilt, and with the Instance shown again; a full page and a true total), `crates/elzevir-store/src/effects.rs` (the window and its fallback), and `crates/elzevir-web/tests/staff_catalog.rs` (form field).
