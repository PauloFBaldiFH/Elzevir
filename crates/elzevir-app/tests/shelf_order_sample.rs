// SPDX-License-Identifier: GPL-3.0-or-later
//! The shelf order (docs/specs/catalog/shelf-order.md) on the call numbers of the sample
//! catalog, against the order of Koha's Dewey sort key.

use std::collections::BTreeSet;

use elzevir_domain::inventory::shelf_key;
use elzevir_domain::shelf_order::{Placement, ShelfMark, ShelfScheme};
use elzevir_marc::{Limits, RecordRef, Tag};

const STAFF_EXPORT: &[u8] = include_bytes!("data/koha-staff-bibs-1-200.mrc");

#[test]
fn a_dewey_collection_stands_as_in_koha() {
    let mut call_numbers = BTreeSet::new();
    let records = STAFF_EXPORT
        .split_inclusive(|&byte| byte == 0x1d)
        .filter(|raw| raw.len() > 1);
    for raw in records {
        let record = RecordRef::parse(raw, &Limits::default()).unwrap();
        for item in record.fields_with_tag(Tag::new(*b"952")) {
            for value in item.subfield_values(b'o') {
                call_numbers.insert(String::from_utf8(value.to_vec()).unwrap());
            }
        }
    }
    let mut shelf: Vec<ShelfMark> = call_numbers
        .iter()
        .filter_map(|text| ShelfMark::read(text, ShelfScheme::Dewey))
        .collect();
    shelf.sort();
    let (read, unread): (Vec<_>, Vec<_>) = shelf
        .iter()
        .partition(|mark| mark.placement() == Placement::ByScheme);
    // A spreadsheet turned one call number into a power of ten; it has no place.
    let unread: Vec<&str> = unread.iter().map(|mark| mark.text()).collect();
    assert_eq!(unread, ["3,4E+85"]);
    assert_eq!(read.len(), 185);
    let read: Vec<&str> = read.iter().map(|mark| mark.text()).collect();
    let mut koha = read.clone();
    koha.sort_by_key(|text| shelf_key(text));
    assert_eq!(read, koha);
}
