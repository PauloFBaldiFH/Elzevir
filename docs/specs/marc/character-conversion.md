# Converting MARC-8 and ISO 5426 to UTF-8 (v0)

> Status: v0, task 1.4. Basis: Koha 26.05.05 (`C4::Charset`) and Perl library `MARC::Charset` 1.35, which Koha uses for MARC-8 (see §6 on the version). Covers text conversion and the encoding decision for a MARC21 record on import.

## 1. Behavior

### MARC21 record with unknown encoding (`MarcToUTF8Record`)

1. If all record values are valid UTF-8, treat the record as UTF-8. Ignore leader position 9 because many systems set it incorrectly. A record of ASCII bytes alone is valid UTF-8 and can still be MARC-8: when it has an escape sequence that designates a character set (item 7), convert it as MARC-8.
2. Otherwise, convert each subfield value from MARC-8. If any byte fails to map in any subfield, discard the entire attempt and convert the whole record from ISO-8859-1 (each byte becomes the Unicode character with the same number).
   - **2a.** An accent with no letter to go on also means that the record is not MARC-8: one at the end of a value, or before a space or a punctuation sign. Latin-1 puts the accent in the letter itself, so `Paraná` ends in a byte that MARC-8 reads as a lone accent. Convert the whole record from Latin-1, as in item 2 (§5).
   - **2b.** The operator may choose the character set of a file instead ([import](../catalog/import.md), items 2b to 2d). Latin-1 is then read as Windows writes it, with bytes `0x80` to `0x9F`.
3. Leave control fields and indicators as they are.
4. Output the leader with position 9 = `a`. Report which encoding was used: UTF-8, MARC-8, or ISO-8859-1.

### MARC-8 text (`MARC::Charset::marc8_to_utf8`)

5. Each value starts with G0 = basic ASCII (`B`) and G1 = extended Latin, ANSEL (`E`).
6. Space, `\t`, `\n`, `\v`, `\f`, and `\r` pass through unchanged.
7. Escape sequences:
   - `ESC g`, `ESC b`, `ESC p`, and `ESC s` switch G0 to Greek symbols, subscripts, superscripts, or ASCII;
   - `ESC (` or `ESC ,` + F switch G0 to F. `ESC )` or `ESC -` + F switch G1 to F;
   - `ESC $` + F switches **G0** to F, even when F is `)` or `-`. This follows `MARC::Charset`: standard forms `ESC $ ,`, `ESC $ )`, and `ESC $ -` are never recognized as such, and the next byte is read as a character;
   - an `ESC` outside a sequence is read as a character (U+001B).
8. Look up the character in G0 first and then G1:
   - in the CJK set (EACC), each character occupies 3 bytes;
   - look up `0x21`–`0x7E` in G0 and `0xA1`–`0xFE` in G1 (byte minus `0x80`);
   - look up `0x88`–`0x8E` in extended Latin and `0x1B`–`0x1F` in basic ASCII.
9. Diacritics (combining characters) precede the letter in MARC-8 and follow it in Unicode. Buffer them and emit them immediately after the next non-combining character.
10. Discard the second halves of the ligature (`0xEC`) and double tilde (`0xFB`) because the first half already becomes the Unicode double diacritic.
11. Skip unmapped bytes and record an error.
12. Tables: Library of Congress tables (`data/loc/marc8.json`) plus six nonstandard EACC characters added by `MARC::Charset` and used by system III (ellipsis, curly quotation marks, em dash, registered trademark).

### ISO 5426 text (`C4::Charset::char_decode5426`)

13. Bytes from `0x00` through `0x7F` pass through unchanged except `0x00`, `0x01`, and `0x0F`, which are removed.
14. For `0xC0` through `0xDF` (diacritics), if the pair with the next byte is in Koha's table, emit that character and consume both bytes. Otherwise look up the byte alone, falling back to the Unicode character with the same number.
15. Other bytes (`0x80`–`0xBF`, `0xE0`–`0xFF`): look up the individual byte or use the Unicode character with the same number.

### Into the model

16. The model takes the text of the data fields in Unicode NFC, each accent in one character with its letter, whether the record came by file, MARCXML, Z39.50, SRU, or OAI-PMH, and whatever its character set. The two tables above write accents apart, as Koha's do, and Koha joins them afterwards (`SetUTF8Flag`, NFC unless asked for NFD). Without this, a title is not found by its own words and one author becomes two. The record kept as it arrived is not touched, and neither is what is already in the database. A value that is not UTF-8 is left as it is.
16. Then remove only the **first** occurrence of each, in this order: `ESC` followed by any character other than `\n`, `0x0E`, and `ESC [`.

## 2. Source in Koha

- `reference/koha/C4/Charset.pm`:
  - `MarcToUTF8Record` and `_default_marc21_charconv_to_utf8`;
  - `_marc_marc8_to_utf8` and `_marc_to_utf8_via_text_iconv`;
  - `char_decode5426` and the `%chars` table, already extracted into `data/koha-26.05/iso5426.json`;
  - `IsStringUTF8ish` and `SetMarcUnicodeFlag`.
- `MARC::Charset` (<https://github.com/perl4lib/marc-perl>, `marc-charset/`):
  - `marc8_to_utf8` and `_process_escape` in `lib/MARC/Charset.pm`;
  - `lib/MARC/Charset/Compiler.pm`: G1→G0 shift for sets `45`, `51`, and `34`, `alt` when `ucs` is missing, and halves of double diacritics;
  - `etc/codetables.xml`: same LC data plus `marc_left_half` and `marc_right_half`;
  - `etc/additional-iii-characters.xml`.

## 3. Parity

`exigida` (importing records later exported and exchanged over Z39.50). Evidence in this version:

- Unit tests for the cases documented in `MARC::Charset` tests, such as the ligature and double tilde.
- Unit tests for each behavior noted above, and `crates/elzevir/tests/accents.rs` for item 16.

The differential scenario with a corpus of legacy records converted by the oracle awaits import (task 1.7). Batch import in Koha requires staff sign-in.

## 4. Edge cases

1. Diacritics at the end of a value, with no letter afterward: **lost** in the conversion of the text, as in `MARC::Charset`; in a record they say that it is Latin-1 (item 2a).
2. Diacritic followed by a space: emit the space first and attach the diacritic to the next letter; in a record, item 2a applies.
3. Second ligature half without the first: discarded anyway.
4. CJK with fewer than 3 bytes remaining: lookup fails and attempts G1 with 1 byte.
5. A MARC-8 error in any subfield sends the **entire** record to ISO-8859-1, even subfields that converted correctly.
6. ISO 5426 with a diacritic in the last byte: look up the individual byte.
7. ISO 5426: a second `ESC x` or `0x0E` in the same value remains in the text.
8. Control field with non-ASCII bytes in a MARC-8 record: unchanged. The resulting record may contain invalid UTF-8 in those fields, and MARCXML writing refuses it.
9. Text containing only printable ASCII and spaces: return without copying (`Cow::Borrowed`).

## 5. Deviations

[DEV-0108](../../known-deviations.md#dev-0108-a-lone-accent-says-that-a-record-is-latin-1): a lone accent says that the record is Latin-1 (item 2a), and ASCII with MARC-8 escapes is converted (item 1).

## 6. Out of scope

- **`MARC::Charset` version.** Version 1.36 (October 2026) adds a CCCII character (`0x212024` → U+FF65) and fixes a failure with `%` in text. This spec follows the earlier 1.35 without that character. The installed oracle version still needs confirmation (`dpkg -l libmarc-charset-perl`).
- Record with leader 9 = `a` and bytes that are invalid UTF-8: Koha's `MARC::File::USMARC` decodes before conversion, and this path has not been verified.
- UNIMARC record conversion (record-level ISO 5426 and marking in `100$a`) is in [UNIMARC](../catalog/unimarc.md), item 2. This spec covers ISO 5426 text conversion.
- NFC/NFD normalization on export (1.11).
- User-selected encodings other than the three of item 2b (`$source_encoding` via `Text::Iconv`).
