// SPDX-License-Identifier: GPL-3.0-or-later
//! The call number of an Item that came without one, from the classification the library
//! chose (docs/specs/catalog/items.md, item 56).

use elzevir_domain::technical_policy::CallNumberFrom;
use elzevir_marc::Record;

use super::{DataField, Marc};
use crate::catalog::RecordItems;

/// Gives the Items of `record` whose `952` has no `$o` the number the library chose. The
/// record's own call number (`090`) comes first, whatever the choice.
pub fn give_call_numbers(from: CallNumberFrom, record: &Record, items: &mut RecordItems) {
    let RecordItems::Marc(items) = items else {
        return;
    };
    let marc = Marc(record);
    let number = own(&marc).or_else(|| match from {
        CallNumberFrom::Dewey => dewey(&marc),
        CallNumberFrom::Udc => marc.first(b"080").and_then(universal),
        CallNumberFrom::Nothing => None,
    });
    for (field, item) in marc.data(b"952").zip(items) {
        if field.raw(b'o').is_none() {
            item.call_number.clone_from(&number);
        }
    }
}

/// The call number the record itself has, in `090`.
pub(super) fn own(marc: &Marc<'_>) -> Option<String> {
    marc.first(b"090").and_then(|field| field.raw_joined(b"ab"))
}

/// The Dewey number (`ARCHITECTURE_VISION.md`, B.4).
pub(super) fn dewey(marc: &Marc<'_>) -> Option<String> {
    marc.first(b"082").and_then(|field| field.raw(b'a'))
}

/// The number of a `080`: the class with its auxiliaries (`$a` and each `$x`), which are
/// written with nothing between them, and then the item number (`$b`).
fn universal(field: DataField<'_>) -> Option<String> {
    let class: String = field
        .subfields
        .iter()
        .filter(|subfield| matches!(subfield.code, b'a' | b'x'))
        .map(|subfield| String::from_utf8_lossy(&subfield.value).trim().to_owned())
        .collect();
    let number = [
        Some(class).filter(|class| !class.is_empty()),
        field.raw(b'b'),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    (!number.is_empty()).then_some(number)
}
