# Thesis note

> Status: batch 1 of stage 2 of the cataloging study (finding BF-5, pull request 8 of its plan). Based on the [MARC21 mapping](marc21-mapping.md) and on the [catalog card](catalog-card.md), item 14a.

A thesis, a dissertation or an undergraduate paper says which degree it was presented for, at which institution and when. BIBFRAME has a place for it, `bf:dissertation` of the Work, and MARC another, `502`. This specification makes them one: what is imported shows in the form, and what is typed leaves in MARC and in the ABNT reference. The academic repository uses the same property.

## 1. Behavior

1. Each `502` becomes a `bf:Dissertation`:

| `502` | `bf:Dissertation` |
|---|---|
| `$a` note in words | label |
| `$b` degree | `bf:degree` |
| `$c` institution | `bf:grantingInstitution`, a `bf:Agent` |
| `$d` year | `bf:date` |
| `$g` other information, repeated | `bf:note` |
| `$o` identifier, repeated | `bf:identifiedBy`, a `bf:DissertationIdentifier` |

2. A note in words is not taken apart: how it is written is a habit of each library, and a wrong guess would become a fact of the record.
3. It goes back to `502` with the same subfields. One not changed keeps its field byte for byte. In UNIMARC it is `328` (`$a`, `$b`, `$e`, `$d`), and `$g` and `$o` do not go, which the export says ([what a MARC export leaves out](marc-left-out.md)).
4. The ABNT reference is that of an academic work for a note in words and for one in parts ([catalog card](catalog-card.md), item 14a).
5. The OPAC shows it under "More details" ([search and record](../opac/search-and-record.md), item 7b).

## 2. Out of scope

- Records imported before this version keep the note in the source record, from where the reference and the export read it, until they are read again (pull request 10 of the plan).
- Finding a thesis by its institution or degree (pull request 11).

## 3. Tests

- `elzevir-app`: `marc_mapping/export/dissertation.rs` (in words and in parts, both ways), `tests/marc_notes.rs` (an imported record comes in whole and leaves as it came; UNIMARC), `citation/reference_tests.rs` (the reference in parts).
