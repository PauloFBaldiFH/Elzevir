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
6. It is found by its degree, institution and year ([search](search.md), item 2a).

## 2. Recorded on Koha

Recorded on 2026-12-31 on Koha 26.05.06 with `tools/marc-notes-recorder/record.pl` and one fictional record that Elzevir writes (`crates/elzevir-app/tests/data/koha-marc-notes.mrc`): Koha keeps the `502` in parts and the notes and summaries of [MARC21 mapping](marc21-mapping.md), section 1.3, as the file brings them, and `Koha::Biblio::get_marc_notes` shows each one as a note, a thesis as its parts joined by spaces. The answer is in `koha-marc-notes.tsv`, beside the file, and `koha_received_the_notes_as_they_are_written` reads it.

## 3. Out of scope

- Records imported before this version keep the note in the source record, from where the reference and the export read it, until they are read again (pull request 10 of the plan).

## 4. Tests

- `elzevir-app`: `marc_mapping/export/dissertation.rs` (in words and in parts, both ways), `tests/marc_notes.rs` (an imported record comes in whole and leaves as it came; UNIMARC), `citation/reference_tests.rs` (the reference in parts).
