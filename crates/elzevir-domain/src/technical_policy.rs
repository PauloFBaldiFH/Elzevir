// SPDX-License-Identifier: GPL-3.0-or-later
//! How the library runs its technical services, as it chose: the `technical` domain of the
//! choice registry, resolved once for every reader (ADR 0021, items 1, 2 and 4;
//! docs/specs/operations/policy-choices.md, item 129).

use elzevir_data::policy_choice::ChoiceKey;

use crate::acquisitions::basket::ItemsMade;
use crate::acquisitions::totals::{FundValues, PriceRounding};
use crate::policy::{Resolved, Source, koha_boolean, saved_or_file};

/// The institution row of the domain, `technical_settings`: a column per choice, `None` where
/// the library saved nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnicalRow {
    /// `technical.acquisitions.create_items` (Koha: `AcqCreateItem`).
    pub create_items: Option<ItemsMade>,
    /// `technical.acquisitions.fund_values_include_tax` (Koha:
    /// `CalculateFundValuesIncludingTax`).
    pub fund_values_include_tax: Option<bool>,
    /// `technical.acquisitions.price_rounding` (Koha: `OrderPriceRounding`).
    pub price_rounding: Option<PriceRounding>,
    /// `technical.acquisitions.orders_from` (Koha: `AcquisitionsDefaultEmailAddress`).
    pub orders_from: Option<String>,
    /// `technical.acquisitions.orders_reply_to` (Koha: `AcquisitionsDefaultReplyTo`).
    pub orders_reply_to: Option<String>,
    /// The version of the row, raised by each change.
    pub row_version: i64,
}

impl TechnicalRow {
    /// A row where the library saved nothing.
    pub const EMPTY: Self = Self {
        create_items: None,
        fund_values_include_tax: None,
        price_rounding: None,
        orders_from: None,
        orders_reply_to: None,
        row_version: 0,
    };

    /// The value saved in `column`, with the row's version as its source.
    fn saved<T: Copy>(&self, column: Option<T>) -> Option<Resolved<T>> {
        column.map(|value| Resolved {
            value,
            source: self.source(),
        })
    }

    /// The row as the source of a value.
    const fn source(&self) -> Source {
        Source::Institution {
            row_version: self.row_version,
        }
    }

    /// The text saved in `column`, or the file's under `key`, or none.
    fn text(
        &self,
        column: Option<&String>,
        file: Option<&String>,
        key: &'static str,
    ) -> Resolved<String> {
        let (value, source) = match (column, file) {
            (Some(saved), _) => (saved.clone(), self.source()),
            (None, Some(written)) => (written.clone(), Source::File(key)),
            (None, None) => (String::new(), Source::KohaDefault),
        };
        Resolved { value, source }
    }
}

/// The values of `elzevir.toml` that the library may save instead: `None` where the key is
/// absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TechnicalFile {
    /// `[acquisitions] create_items`.
    pub create_items: Option<ItemsMade>,
    /// `[acquisitions] fund_values_include_tax`.
    pub fund_values_include_tax: Option<bool>,
    /// `[acquisitions] price_rounding`.
    pub price_rounding: Option<PriceRounding>,
    /// `[acquisitions] orders_from`.
    pub orders_from: Option<String>,
    /// `[acquisitions] orders_reply_to`.
    pub orders_reply_to: Option<String>,
}

/// The policy of the technical services in force, each value with its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnicalPolicy {
    create_items: Resolved<ItemsMade>,
    fund_values_include_tax: Resolved<bool>,
    price_rounding: Resolved<PriceRounding>,
    orders_from: Resolved<String>,
    orders_reply_to: Resolved<String>,
}

impl TechnicalPolicy {
    /// The first value that is set: the row's, the file's, then Koha's default.
    #[must_use]
    pub fn resolve(file: &TechnicalFile, row: &TechnicalRow) -> Self {
        Self {
            create_items: saved_or_file(
                row.saved(row.create_items),
                file.create_items,
                "[acquisitions] create_items",
                ItemsMade::Ordering,
            ),
            fund_values_include_tax: saved_or_file(
                row.saved(row.fund_values_include_tax),
                file.fund_values_include_tax,
                "[acquisitions] fund_values_include_tax",
                koha_boolean(ChoiceKey::FundValuesIncludeTax),
            ),
            price_rounding: saved_or_file(
                row.saved(row.price_rounding),
                file.price_rounding,
                "[acquisitions] price_rounding",
                PriceRounding::Exact,
            ),
            orders_from: row.text(
                row.orders_from.as_ref(),
                file.orders_from.as_ref(),
                "[acquisitions] orders_from",
            ),
            orders_reply_to: row.text(
                row.orders_reply_to.as_ref(),
                file.orders_reply_to.as_ref(),
                "[acquisitions] orders_reply_to",
            ),
        }
    }

    /// Koha's defaults, with nothing saved.
    #[must_use]
    pub fn koha_defaults() -> Self {
        Self::resolve(&TechnicalFile::default(), &TechnicalRow::EMPTY)
    }

    /// When the Items of a basket that names no moment are made (Koha: `AcqCreateItem`,
    /// on ordering; docs/specs/acquisitions/orders.md, item 3).
    #[must_use]
    pub const fn create_items(&self) -> Resolved<ItemsMade> {
        self.create_items
    }

    /// Whether funds sum prices with tax (Koha: `CalculateFundValuesIncludingTax`, yes;
    /// docs/specs/acquisitions/budgets.md, item 19).
    #[must_use]
    pub const fn fund_values_include_tax(&self) -> Resolved<bool> {
        self.fund_values_include_tax
    }

    /// How unit prices are rounded (Koha: `OrderPriceRounding`, not at all).
    #[must_use]
    pub const fn price_rounding(&self) -> Resolved<PriceRounding> {
        self.price_rounding
    }

    /// Both, as the sums take them.
    #[must_use]
    pub const fn fund_values(&self) -> FundValues {
        FundValues {
            include_tax: self.fund_values_include_tax.value,
            rounding: self.price_rounding.value,
        }
    }

    /// The sender of orders to vendors, empty for the library's own (Koha:
    /// `AcquisitionsDefaultEmailAddress`; docs/specs/acquisitions/orders.md, item 8).
    #[must_use]
    pub const fn orders_from(&self) -> &Resolved<String> {
        &self.orders_from
    }

    /// Where vendors answer orders, empty for the library's own (Koha:
    /// `AcquisitionsDefaultReplyTo`).
    #[must_use]
    pub const fn orders_reply_to(&self) -> &Resolved<String> {
        &self.orders_reply_to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_wins_over_the_file_and_the_file_over_koha() {
        let koha = TechnicalPolicy::koha_defaults();
        assert_eq!(koha.fund_values(), FundValues::default());
        assert_eq!(koha.create_items().source, Source::KohaDefault);
        let file = TechnicalFile {
            create_items: Some(ItemsMade::Receiving),
            orders_from: Some("Compras <compras@example.org>".to_owned()),
            ..TechnicalFile::default()
        };
        let of_file = TechnicalPolicy::resolve(&file, &TechnicalRow::EMPTY);
        assert_eq!(of_file.create_items().value, ItemsMade::Receiving);
        assert_eq!(
            of_file.orders_from().source,
            Source::File("[acquisitions] orders_from")
        );
        let row = TechnicalRow {
            create_items: Some(ItemsMade::Cataloguing),
            price_rounding: Some(PriceRounding::NearestCent),
            orders_from: Some(String::new()),
            row_version: 4,
            ..TechnicalRow::EMPTY
        };
        let saved = TechnicalPolicy::resolve(&file, &row);
        assert_eq!(saved.create_items().value, ItemsMade::Cataloguing);
        assert_eq!(saved.fund_values().rounding, PriceRounding::NearestCent);
        // An empty text saved is the library's own address, whatever the file says.
        assert!(saved.orders_from().value.is_empty());
        assert_eq!(
            saved.orders_from().source,
            Source::Institution { row_version: 4 }
        );
        assert!(ItemsMade::from_name("cataloguing").is_some());
        assert_eq!(
            PriceRounding::from_name("exact").unwrap(),
            PriceRounding::Exact
        );
    }
}
