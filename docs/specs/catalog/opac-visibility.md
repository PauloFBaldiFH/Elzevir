# Hiding an Instance from OPAC (v0)

> Status: v0, task 2.15. Basis: [editing](editing.md), [search](search.md), and [MARC21 mapping](marc21-mapping.md). Task criterion: **a hidden Instance stays out of OPAC search and its record page, remains in staff, and exports `942 $n`**.

## 1. Behavior

1. Every Instance has a **hidden from OPAC** flag, off by default. It controls how the library displays the record, so it stays outside BIBFRAME and RDF (like Koha's `biblio.opac_suppressed` column outside descriptive MARC).
2. On import, `942 $n` with value `1` (after trimming) enables the flag. `0`, another value, or no subfield leaves it disabled.
3. On export, an Instance whose flag changed since import writes `942 $n 1` when hidden. When visible again, it writes `942 $n 0` if the record already had `$n`. Otherwise, it leaves the subfield absent. Export an unedited record as stored (lossless round trip).
4. Migration 38 creates the column and enables the flag for stored Instances whose source record has `942 $n 1`.
5. The Instance form has a **Hide from OPAC** checkbox under administrative metadata. The change is the `OpacHidden` edit part, increments the Instance's `row_version`, and appears in its [history](history.md). The focused block fields display "Hidden from OPAC" when enabled.
6. OPAC search excludes hidden Instances, including from the total. The `/record/{id}` page for a hidden Instance returns 404, as for a missing Instance. Staff search and screens still show hidden Instances.

## 2. Source in Koha

- `C4::Biblio::TransformMarcToKoha` reads `biblio.opac_suppressed` from `942 $n` (default framework mapping).
- With `OpacSuppression` enabled, OPAC search filters on `suppress:false` and `opac-detail.pl` calls `C4::Output::redirect_if_opac_suppressed`, which redirects to `errors/404.pl` (or `opac-blocked.pl` with `OpacSuppressionRedirect`).

## 3. Parity

`livre`: interface. Intentional differences: the flag always applies without the `OpacSuppression` preference. There is no `OpacSuppressionRedirect` or `OpacSuppressionByIPRange` (a hidden page always returns 404).

Tests: `crates/elzevir-app/tests/marc_round_trip.rs` (`942 $n` both ways), `crates/elzevir/tests/opac.rs` (OPAC search and page, staff search, and export), and `crates/elzevir-web/tests/staff_catalog.rs` (form field).
