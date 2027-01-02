// SPDX-License-Identifier: GPL-3.0-or-later
//! Items from Koha's `952` (spec §1.4, Koha's default MARC21 framework).

use elzevir_domain::catalog::Money;

use super::locators::is_web;
use super::{DataField, MappingError, Marc};
use crate::catalog::{ItemData, ItemNotes, ItemStatus};
use crate::item_origin::ItemOrigin;

/// What every `952` of a record falls back on.
pub(super) struct ItemDefaults {
    item_type: Option<String>,
    call_number: Option<String>,
}

pub(super) fn defaults(marc: &Marc<'_>) -> ItemDefaults {
    ItemDefaults {
        item_type: marc.first(b"942").and_then(|field| field.raw(b'c')),
        call_number: fallback_call_number(marc),
    }
}

pub(super) fn map(marc: &Marc<'_>) -> Result<Vec<ItemData>, MappingError> {
    let defaults = defaults(marc);
    marc.data(b"952")
        .enumerate()
        .map(|(position, field)| {
            let mut item = item_of(position, field, &defaults)?;
            if let Some(barcode) = item.barcode.as_deref() {
                let mut links = marc
                    .data(b"876")
                    .filter(|f| f.raw(b'p').as_deref() == Some(barcode))
                    .filter_map(|f| f.raw(b'8'));
                if let Some(link) = links.next()
                    && links.next().is_none()
                {
                    let mut holdings = marc
                        .data(b"863")
                        .filter(|f| f.raw(b'8').as_ref() == Some(&link));
                    if let Some(holding) = holdings.next()
                        && holdings.next().is_none()
                    {
                        item.enumeration = holding.raw_joined(b"abcdefgh");
                        item.chronology = holding.raw_joined(b"ijklm");
                    }
                }
            }
            Ok(item)
        })
        .collect()
}

/// The Item one `952` describes; `position` is its place among the record's `952`s.
pub(super) fn item_of(
    position: usize,
    field: DataField<'_>,
    defaults: &ItemDefaults,
) -> Result<ItemData, MappingError> {
    let home_branch = field
        .raw(b'a')
        .ok_or(MappingError::MissingHomeBranch { position })?;
    let item_type = field
        .raw(b'y')
        .or_else(|| defaults.item_type.clone())
        .ok_or(MappingError::MissingItemType { position })?;
    Ok(ItemData {
        issue_statement: field.raw(b'h'),
        enumeration: None,
        chronology: None,
        barcode: field.raw(b'p'),
        inventory_number: field.raw(b'i'),
        holding_branch: field.raw(b'b').unwrap_or_else(|| home_branch.clone()),
        home_branch,
        item_type,
        call_number: field.raw(b'o').or_else(|| defaults.call_number.clone()),
        location: field.raw(b'c'),
        collection: field.raw(b'8'),
        price: field.raw(b'g').and_then(|price| cents(&price)),
        replacement_price: field.raw(b'v').and_then(|price| cents(&price)),
        copy_number: field.raw(b't'),
        status: status(field),
        acquired_on: field.raw(b'd'),
        notes: ItemNotes {
            public: field.raw(b'z'),
            staff: field.raw(b'x'),
            parts: field.raw(b'3'),
        },
        origin: ItemOrigin {
            came_from: field.raw(b'e'),
            replacement_price_on: field.raw(b'w'),
            address: field.raw(b'u').filter(|address| is_web(address)),
        },
    })
}

/// Without `952$o`: `090$a` and `$b`, else `082$a` (vision B.4).
fn fallback_call_number(marc: &Marc<'_>) -> Option<String> {
    marc.first(b"090")
        .and_then(|field| field.raw_joined(b"ab"))
        .or_else(|| marc.first(b"082").and_then(|field| field.raw(b'a')))
}

fn status(field: DataField<'_>) -> ItemStatus {
    let number = |code| {
        field
            .raw(code)
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0)
    };
    ItemStatus {
        not_for_loan: number(b'7'),
        damaged: number(b'4'),
        lost: number(b'1'),
        withdrawn: number(b'0'),
        restricted: number(b'5'),
    }
}

/// `45.90`, `45,90`, `R$ 45,90` or `1.234,56` → cents; anything else (`doação`) → `None`
/// (items.md, item 54). One separator before three digits (`1.234`) is a thousand for some
/// and a fraction for others, so it is not read.
pub(crate) fn cents(price: &str) -> Option<Money> {
    let price = price.trim();
    let price = price.strip_prefix("R$").map_or(price, str::trim_start);
    let (whole, fraction) = match price.rfind(['.', ',']) {
        None => (price.to_owned(), ""),
        Some(at) => {
            let (before, after) = price.split_at(at);
            let (separator, last) = after.split_at(1);
            if before.contains(separator) {
                // Twice the same separator: both are of thousands.
                (grouped(price, separator)?, "")
            } else if last.len() > 2 {
                return None;
            } else if before.contains(['.', ',']) {
                let thousands = if separator == "," { "." } else { "," };
                (grouped(before, thousands)?, last)
            } else {
                (before.to_owned(), last)
            }
        }
    };
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = format!("{fraction:0<2}").parse().ok()?;
    whole.checked_mul(100)?.checked_add(fraction).map(Money)
}

/// `1.234.567` without the separators, when each group after the first has three digits.
fn grouped(number: &str, separator: &str) -> Option<String> {
    let mut groups = number.split(separator);
    let first = groups.next()?;
    let whole = (1..=3).contains(&first.len()) && groups.all(|group| group.len() == 3);
    whole.then(|| number.replace(separator, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_become_cents() {
        assert_eq!(cents("45.90"), Some(Money(4590)));
        assert_eq!(cents("12,5"), Some(Money(1250)));
        assert_eq!(cents("30"), Some(Money(3000)));
        assert_eq!(cents("doação"), None);
        assert_eq!(cents("1.234"), None);
        assert_eq!(cents("1,234"), None);
        for (written, read) in [
            ("R$ 45,90", 4590),
            ("R$45.90", 4590),
            ("R$\u{a0}45,9", 4590),
            ("1.234,56", 123_456),
            ("1,234.56", 123_456),
            ("R$ 1.234.567,8", 123_456_780),
            ("1.234.567", 123_456_700),
        ] {
            assert_eq!(cents(written), Some(Money(read)), "{written}");
        }
        for unclear in [
            "12.34,56",
            "1.234,567",
            "1234.567,00",
            "US$ 4",
            "R$",
            "1.2.3",
            "-4",
        ] {
            assert_eq!(cents(unclear), None, "{unclear}");
        }
        assert_eq!(cents(""), None);
    }
}
