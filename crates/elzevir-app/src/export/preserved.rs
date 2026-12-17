// SPDX-License-Identifier: GPL-3.0-or-later
//! The preserved cells an import kept for an Instance, as the staff's MARC21 exports write
//! them: one field `887` per cell, after the record's other fields, derived at the boundary
//! and never stored in the record (docs/specs/catalog/import-recipe.md, Keeping preserved
//! cells and lineage, point 8).

use elzevir_marc::{Field, Record, Subfield, Tag};

/// The `887 $2` that marks a field as a preserved cell of an Elzevir import.
pub const PRESERVED_SOURCE: &str = "elzevir-import";

const TAG: [u8; 3] = *b"887";

/// Appends one `887` with blank indicators per cell, `$a` holding `header: value` and `$2`
/// [`PRESERVED_SOURCE`]. A cell the record already carries, as a MARC record imported
/// from such an export does in its stored source, is not written twice.
pub(super) fn place_preserved(record: &mut Record, cells: &[[String; 2]]) {
    let present = preserved_cells(record);
    for cell in cells {
        if present.contains(cell) {
            continue;
        }
        let [header, value] = cell;
        record.fields.push(Field::Data {
            tag: Tag::new(TAG),
            indicators: *b"  ",
            subfields: vec![
                subfield(b'a', &format!("{header}: {value}")),
                subfield(b'2', PRESERVED_SOURCE),
            ],
        });
    }
}

/// The preserved cells `record` carries, read back from its `887` fields whose `$2` is
/// [`PRESERVED_SOURCE`], in field order: the text of `$a` before its first `: ` is the
/// header and the rest the value. An `$a` without `: ` is a cell with an empty header.
#[must_use]
pub fn preserved_cells(record: &Record) -> Vec<[String; 2]> {
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data { tag, subfields, .. } if *tag.as_bytes() == TAG => Some(subfields),
            _ => None,
        })
        .filter(|subfields| {
            subfields
                .iter()
                .any(|s| s.code == b'2' && s.value == PRESERVED_SOURCE.as_bytes())
        })
        .filter_map(|subfields| subfields.iter().find(|s| s.code == b'a'))
        .map(|a| {
            let text = String::from_utf8_lossy(&a.value);
            match text.split_once(": ") {
                Some((header, value)) => [header.to_owned(), value.to_owned()],
                None => [String::new(), text.into_owned()],
            }
        })
        .collect()
}

fn subfield(code: u8, value: &str) -> Subfield {
    Subfield {
        code,
        value: value.as_bytes().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Record {
        Record {
            leader: [b' '; 24],
            fields: Vec::new(),
        }
    }

    fn cell(header: &str, value: &str) -> [String; 2] {
        [header.to_owned(), value.to_owned()]
    }

    #[test]
    fn each_cell_is_an_887_after_the_other_fields_and_reads_back() {
        let mut record = empty();
        record.fields.push(Field::Data {
            tag: Tag::new(*b"245"),
            indicators: *b"00",
            subfields: vec![subfield(b'a', "Iracema")],
        });
        let cells = vec![cell("id", "2"), cell("Shelf: note", "A: 3")];
        place_preserved(&mut record, &cells);
        let tags: Vec<_> = record.fields.iter().map(|f| *f.tag().as_bytes()).collect();
        assert_eq!(tags, vec![*b"245", TAG, TAG]);
        let Some(Field::Data {
            indicators,
            subfields,
            ..
        }) = record.fields.get(1)
        else {
            panic!("an 887 was written");
        };
        assert_eq!(indicators, b"  ");
        assert_eq!(subfields[0].value, b"id: 2");
        assert_eq!(subfields[1].value, PRESERVED_SOURCE.as_bytes());
        // A header holding ": " reads back split at its first one.
        assert_eq!(
            preserved_cells(&record),
            vec![cell("id", "2"), cell("Shelf", "note: A: 3")]
        );
    }

    #[test]
    fn a_cell_the_record_carries_is_not_written_twice_and_other_887s_are_not_cells() {
        let mut record = empty();
        record.fields.push(Field::Data {
            tag: Tag::new(TAG),
            indicators: *b"  ",
            subfields: vec![subfield(b'a', "id: 2"), subfield(b'2', "other")],
        });
        place_preserved(&mut record, &[cell("id", "2")]);
        place_preserved(&mut record, &[cell("id", "2")]);
        assert_eq!(record.fields.len(), 2);
        assert_eq!(preserved_cells(&record), vec![cell("id", "2")]);
    }
}
