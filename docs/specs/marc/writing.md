# Writing MARC records in ISO 2709 and MARCXML (v0)

> Status: v0, task 1.3. Basis: Koha 26.05.05, which writes MARC with Perl libraries `MARC::Record` 2.0.7 (`MARC::File::USMARC`) and `MARC::File::XML`. This covers **serialization** of a prepared record. Field selection and text normalization for each export screen are in "Out of scope."

## 1. Behavior

1. A record has a 24-byte leader and an ordered list of fields.
   - Control field: a `00X` tag and a value.
   - Data field: tag, two indicators, and an ordered list of subfields (one-byte code and value).
2. **ISO 2709**:
   - Serialize each field as follows:
     - control field: the value followed by `0x1E`;
     - data field: the two indicators, each subfield as `0x1F` + code + value, and `0x1E` at the end.
   - Each directory entry is tag (3) + field length including terminator (4 digits) + starting position relative to the base (5 digits), in field order.
   - Base address = 24 + 12 × number of fields + 1. Record length = base + summed field lengths + 1.
   - The leader receives the length (positions 0–4), base (12–16), and MARC21 constants `22` (10–11) and `4500` (20–23). The other positions retain their original values.
   - Output: leader, directory, `0x1E`, fields, `0x1D`.
3. **Single-record MARCXML** (`as_xml_record`, used by OPAC):
   - Full `<?xml …?>` header and `<record>` with MARC21 slim namespace and `schemaLocation` attributes, one line per attribute, followed by a blank line.
   - `  <leader>`, `  <controlfield tag="…">`, `  <datafield tag="…" ind1="…" ind2="…">`, and `    <subfield code="…">`, one line per element, separated by `\n`.
   - Ends with `</record>\n`.
4. **Collection MARCXML** (staff export):
   - The file begins with `<?xml version="1.0" encoding="UTF-8"?>` and `<collection>` with the same attributes (indented two spaces), followed by a blank line.
   - Each record follows item 3, but starts with `<record>` without attributes and is followed by a blank line.
   - The file ends with `</collection>` and a newline.
5. XML escaping: `&`, `<`, `>`, `'`, and `"` become `&amp;`, `&lt;`, `&gt;`, `&apos;`, and `&quot;` in text, indicators, tags, and codes. Only these characters are escaped.
6. MARCXML requires a UTF-8 record (leader 9 = `a`). MARC-8 conversion is task 1.4.
7. **Atomic publication:**
   - Write the export to a temporary file in the same directory, flush it to disk, and then rename it to the final name.
   - Readers of the final file see the previous version or the new version in full.
   - On write failure, delete the temporary file and leave the previous file intact.
8. **A note too long for ISO 2709** (audit item I-3, deviation DEV-0111):
   - Only in ISO 2709, a note whose field would take more than 9,999 bytes goes as as many notes as it needs, one after the other, with the same tag and indicators. No text is lost.
   - It applies to the notes that may repeat: in MARC21, `5XX` but `507` and `514`, and the `887` of a cell an import kept; in UNIMARC, `3XX`.
   - The text breaks between subfields when it can, otherwise at a space, which the break takes the place of, and between two characters where there is no space. `$2`, `$3` and `$5` say something of the whole note and go in each part.
   - The same is done to a record that comes in with such a note from MARCXML, from mnemonic text, from a draft source, or whose text grew when it became UTF-8: Elzevir keeps the source as ISO 2709, and the note comes in as several. The record as it came stays beside it. A long summary (`520`) becomes the summary and, beside it, the rest.
   - A record already stored with its source and not changed goes out with its stored bytes, as before.
9. **The formats without a limit take the record whole.** MARCXML, UNIMARC XML, OAI-PMH, the citations and the count of what a MARC export leaves out are written from the record itself and not from its ISO 2709 bytes, so no note is broken there and no length is refused. The leader has the lengths the record has in ISO 2709, or zeros when it does not fit there.

## 2. Source in Koha

- `MARC::File::USMARC::encode` and `_build_tag_directory`, `MARC::Record::set_leader_lengths`, `MARC::Field::as_usmarc`: <https://github.com/perl4lib/marc-perl>, `marc-record/lib/MARC/`.
- `MARC::File::XML::record`, `header`, `footer`, `escape`, and `encode`: same repository, `marc-xml/lib/MARC/File/XML.pm`.
- `reference/koha/opac/opac-export.pl`, `utf8` and `marcxml` formats.
- `reference/koha/Koha/Exporter/Record.pm` (`export`), `iso2709` and `xml` formats.
- `reference/koha/C4/Record.pm`: `marc2marcxml` and `_entity_encode`.

## 3. Parity

`exigida` (MARC export, doc 04 §2). Evidence: `crates/elzevir-marc/tests/koha_export.rs`, with record 1 exported by the oracle OPAC on 2026-11-12 in `utf8` (ISO 2709) and `marcxml` formats, in `crates/elzevir-marc/tests/data/`.

- Reading and rewriting ISO 2709 produces byte-for-byte identical output.
- Elzevir's MARCXML is byte-for-byte identical to Koha's after applying the same NFC normalization and `&#x…;` entities as `C4::Record::_entity_encode`.

## 4. Edge cases

1. Record with no fields: base 25, length 26.
2. Data field with no subfields: indicators and terminator only.
3. Field longer than 9,999 bytes that is not a note of item 8, or record longer than 99,999, in ISO 2709: Elzevir refuses the record with an error, and it still goes in the formats of item 9.
   - `MARC::Record` would write an invalid record (length truncated to 99999, or a directory entry with 5 digits in place of 4).
   - Koha staff export rereads each record and skips records with warnings, so refusal gives the same result there.
4. Value containing `0x1D`, `0x1E`, or `0x1F`, or a subfield code or indicator equal to one of those bytes: refused for the same reason as item 3.
5. Record read with bytes between the indicators and the first `0x1F`, or with an empty subfield without a code: these bytes are lost when rewritten, as in `MARC::Record`.
6. Data field read with fewer than two bytes: missing indicators become spaces.
7. Control characters (below `0x20`, except `\t`, `\n`, and `\r`) in a value are written raw in XML, as in Koha. The XML is invalid. This is recorded here for a future deviation if the library wants one.
8. Atomic publication when the destination directory does not exist: error, with no temporary file left behind.

## 5. Deviations

None. Items 3 and 4 of §4 follow staff export. Koha OPAC would return the corrupt record.

## 6. Out of scope

- Field selection and embedded items (`952`), OPAC visibility filters, and hidden field filters: tasks 1.6 and 1.11.
- Unicode normalization on export: the OPAC `utf8` format converts data fields to NFD (`C4::Charset::SetUTF8Flag`), and OPAC `marcxml` applies NFC and `&#x…;` entities. These belong to task 1.11, along with export screens and CLI.
- MARC-8 in XML: task 1.4. UNIMARC is written in UTF-8 ([UNIMARC](../catalog/unimarc.md), item 15).
