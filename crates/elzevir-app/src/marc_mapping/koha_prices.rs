// SPDX-License-Identifier: GPL-3.0-or-later
//! The prices of an Item as Koha keeps them, when the library chose it
//! (docs/specs/catalog/items.md, item 54a).

use elzevir_marc::{Field, Record, Subfield};
use jiff::civil::Date;

use super::items::cents;

/// The codes of the prices of a `952`: what was paid and what replacing it costs.
const PRICES: [u8; 2] = *b"gv";

/// Koha's way with the prices of a `952`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KohaPrices {
    /// The day of the import, for an Item that brings none for its replacement price;
    /// `None` leaves it empty, as in a preview.
    pub today: Option<Date>,
}

impl KohaPrices {
    /// Leaves in `record` only what Koha would keep: a price written `45.90`, and the day of
    /// the import as the day of the replacement price of an Item that brings none.
    ///
    /// Koha: `C4::Items::AddItemFromMarc` and `Koha::Item::store`, recorded by
    /// `tools/koha-parity/item_origin.pl`.
    pub fn follow(self, record: &mut Record) {
        for field in &mut record.fields {
            let Field::Data { tag, subfields, .. } = field else {
                continue;
            };
            if tag.as_bytes() != b"952" {
                continue;
            }
            subfields.retain(|subfield| !is_dropped(subfield));
            let dated = subfields
                .iter()
                .any(|subfield| subfield.code == b'w' && !subfield.value.trim_ascii().is_empty());
            if let Some(today) = self.today
                && !dated
            {
                subfields.retain(|subfield| subfield.code != b'w');
                subfields.push(Subfield {
                    code: b'w',
                    value: today.to_string().into_bytes(),
                });
            }
        }
    }

    /// The Items of `record`, counted from 0, with a price that is not kept.
    pub(crate) fn dropped(record: &Record) -> Vec<usize> {
        record
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Data { tag, subfields, .. } if tag.as_bytes() == b"952" => Some(subfields),
                _ => None,
            })
            .enumerate()
            .filter_map(|(item, subfields)| subfields.iter().any(is_dropped).then_some(item))
            .collect()
    }
}

/// Whether a subfield is a price that Koha would not keep.
fn is_dropped(subfield: &Subfield) -> bool {
    let value = subfield.value.trim_ascii();
    PRICES.contains(&subfield.code) && !value.is_empty() && !is_plain(value)
}

/// Whether a price is digits, with a point before the cents or without them, and one that
/// an Item holds.
fn is_plain(price: &[u8]) -> bool {
    let digits = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    let mut parts = price.splitn(2, |byte| *byte == b'.');
    parts.next().is_some_and(digits)
        && parts.next().is_none_or(digits)
        && std::str::from_utf8(price).is_ok_and(|price| cents(price).is_some())
}
