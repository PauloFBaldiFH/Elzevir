// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines one record of a MARC file makes, as a basket's page shows and saves them
//! (docs/specs/acquisitions/orders.md, item 15): the fund codes resolved against the
//! funds offered to the staff member, and the file's text read as the line form reads it.

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineDraft;
use elzevir_domain::acquisitions::order_price::file_unit_price;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::catalog::Money;

use crate::order_file::{FileLine, FileOrder, FilePrice, ItemOrder, lines};
use crate::order_line_items::FileCopy;
use crate::suggestion_cost::FundChoice;

/// The fund a line of the file is charged to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileFund {
    /// A fund offered to the staff member, named by the file.
    Named(FundId),
    /// The fund chosen on the page: neither the Item nor the record names one.
    Page,
    /// A code no fund offered to the staff member has.
    NotOffered(String),
}

/// One line planned from a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLine {
    /// The fund, as the file names it.
    pub fund: FileFund,
    /// The terms, the vendor's tax rate and, where the file gives none, its discount.
    pub terms: LineDraft,
    /// The copies the file gives, one per Item; empty when it gives no Items, and then
    /// a basket that makes its Items now takes the fields typed on the page for every
    /// copy (Koha: the "Item information" tab of `addorderiso2709.pl`).
    pub copies: Vec<FileCopy>,
}

/// Why a record makes no line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanProblem {
    /// A fund code that no fund offered to the staff member has.
    FundNotOffered(String),
    /// The quantity is not a whole number.
    Quantity(String),
    /// A price that is not a number as the library writes them.
    Price(String),
    /// A discount that is not a percentage.
    Discount(String),
    /// An Item without a home branch or a circulation policy, when the basket makes the
    /// Items now.
    CopyWithoutPlaces,
}

/// What the page reads a record's lines with.
#[derive(Debug, Clone, Copy)]
pub struct PlanTerms<'a> {
    /// How the library writes numbers.
    pub mark: DecimalMark,
    /// The basket's vendor's terms.
    pub vendor: &'a Purchasing,
    /// Whether the basket makes its lines' Items now, so that the copies need places.
    pub items_now: bool,
}

/// The lines `order` makes for a staff member offered `funds`.
///
/// Koha: `addorderiso2709.pl` and `Koha::MarcOrder::create_items_and_generate_order_hash`.
/// A line takes the file's discount, else the vendor's, and the vendor's tax rate, and
/// its unit price is the price less the discount, not cut to the cent; a line without a
/// price is marked uncertain. A fund code is matched to a fund's code without
/// regard to case, as Koha's `GetBudgetByCode` compares in its database.
///
/// # Errors
/// The first [`PlanProblem`] of the record's lines.
pub fn plan(
    order: &FileOrder,
    funds: &[FundChoice],
    terms: PlanTerms<'_>,
) -> Result<Vec<PlannedLine>, PlanProblem> {
    let resolve = |code: Option<&str>| match code.map(str::trim) {
        None | Some("") => FileFund::Page,
        Some(code) => funds
            .iter()
            .find(|fund| fund.code.eq_ignore_ascii_case(code))
            .map_or_else(
                || FileFund::NotOffered(code.to_owned()),
                |fund| FileFund::Named(fund.id),
            ),
    };
    lines(order, resolve)
        .into_iter()
        .map(|line| planned(line, terms))
        .collect()
}

fn planned(line: FileLine<FileFund>, terms: PlanTerms<'_>) -> Result<PlannedLine, PlanProblem> {
    if let FileFund::NotOffered(code) = &line.fund {
        return Err(PlanProblem::FundNotOffered(code.clone()));
    }
    let quantity = if line.items.is_empty() {
        match line.quantity.as_deref().map(str::trim) {
            None | Some("") => 1,
            Some(text) => text
                .parse::<u16>()
                .map_err(|_| PlanProblem::Quantity(text.to_owned()))?,
        }
    } else {
        // `read` keeps a record's Items to a line's most copies.
        u16::try_from(line.items.len()).unwrap_or(u16::MAX)
    };
    let price = match &line.price {
        None => None,
        Some(FilePrice::Found(amount)) => Some(*amount),
        Some(FilePrice::Mapped(text)) => Some(amount(text, terms.mark)?),
    };
    let replacement = line
        .replacement_price
        .as_deref()
        .map(|text| amount(text, terms.mark))
        .transpose()?;
    let discount = match line.discount.as_deref() {
        Some(text) => {
            Discount::parse(text, terms.mark).map_err(|_| PlanProblem::Discount(text.to_owned()))?
        }
        None => terms.vendor.discount,
    };
    let copies = line
        .items
        .iter()
        .map(|item| copy(item, terms))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PlannedLine {
        fund: line.fund,
        terms: LineDraft {
            quantity,
            list_price: price.unwrap_or(Amount::ZERO),
            discount: discount.unwrap_or(Discount::ZERO),
            tax_rate: terms.vendor.tax_rate.unwrap_or(TaxRate::ZERO),
            replacement,
            // Koha stores the file's price less the discount, uncut, as the unit price.
            unit: price.map(|price| file_unit_price(price, discount.unwrap_or(Discount::ZERO))),
            uncertain: price.is_none(),
            note: String::new(),
            vendor_note: String::new(),
            delivery_on: None,
        },
        copies,
    })
}

/// `text` as an amount written as the library writes numbers.
pub(crate) fn amount(text: &str, mark: DecimalMark) -> Result<Amount, PlanProblem> {
    Amount::parse(text.trim(), mark).map_err(|_| PlanProblem::Price(text.to_owned()))
}

/// One Item's copy; without places when the basket makes no Items now, since the
/// copies then only count.
fn copy(item: &ItemOrder, terms: PlanTerms<'_>) -> Result<FileCopy, PlanProblem> {
    let (home_branch, policy) = match (&item.home_branch, &item.policy) {
        (Some(home), Some(policy)) => (home.clone(), policy.clone()),
        _ if terms.items_now => return Err(PlanProblem::CopyWithoutPlaces),
        (home, policy) => (
            home.clone().unwrap_or_default(),
            policy.clone().unwrap_or_default(),
        ),
    };
    let price = item
        .price
        .as_deref()
        .map(|text| amount(text, terms.mark))
        .transpose()?
        .map(|amount| Money(amount.cents()));
    Ok(FileCopy {
        home_branch,
        holding_branch: item.holding_branch.clone(),
        policy,
        location: item.location.clone(),
        collection: item.collection.clone(),
        call_number: item.call_number.clone(),
        barcode: item.barcode.clone(),
        copy_number: item.copy_number.clone(),
        price,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::order_file::RecordOrder;

    fn fund(id: i64, code: &str) -> FundChoice {
        FundChoice {
            id: FundId(id),
            code: code.to_owned(),
            name: code.to_owned(),
            budget: "2027".to_owned(),
            active: true,
        }
    }

    fn item(fund: Option<&str>, price: Option<&str>) -> ItemOrder {
        ItemOrder {
            home_branch: Some("CEN".to_owned()),
            policy: Some("LIVRO".to_owned()),
            price: price.map(str::to_owned),
            fund: fund.map(str::to_owned),
            ..ItemOrder::default()
        }
    }

    fn terms(vendor: &Purchasing, items_now: bool) -> PlanTerms<'_> {
        PlanTerms {
            mark: DecimalMark::Comma,
            vendor,
            items_now,
        }
    }

    #[test]
    fn a_record_s_text_becomes_terms_with_the_vendor_s_rates() {
        let vendor = Purchasing {
            discount: Discount::parse("10", DecimalMark::Comma).unwrap(),
            tax_rate: TaxRate::parse("5", DecimalMark::Comma).unwrap(),
            ..Purchasing::default()
        };
        let order = FileOrder {
            record: RecordOrder {
                price: Some(FilePrice::Mapped("1.234,50".into())),
                quantity: Some("3".into()),
                fund: Some("liv".into()),
                ..RecordOrder::default()
            },
            items: Vec::new(),
        };
        let funds = [fund(7, "LIV")];
        let planned = plan(&order, &funds, terms(&vendor, false)).unwrap();
        assert_eq!(planned.len(), 1);
        let line = &planned[0];
        assert_eq!(line.fund, FileFund::Named(FundId(7)));
        assert_eq!(line.terms.quantity, 3);
        assert_eq!(
            line.terms.list_price,
            Amount::parse("1234.5", DecimalMark::Point).unwrap()
        );
        assert_eq!(Some(line.terms.discount), vendor.discount);
        assert_eq!(Some(line.terms.tax_rate), vendor.tax_rate);
        assert!(!line.terms.uncertain);

        // No price is uncertain; no fund is the page's; no Items take the page's fields.
        let bare = FileOrder::default();
        let planned = plan(&bare, &funds, terms(&vendor, true)).unwrap();
        assert!(planned[0].copies.is_empty());
        assert_eq!(planned[0].fund, FileFund::Page);
        assert_eq!(planned[0].terms.quantity, 1);
        assert!(planned[0].terms.uncertain);
    }

    #[test]
    fn items_give_copies_and_unreadable_text_is_the_record_s_problem() {
        let vendor = Purchasing::default();
        let funds = [fund(7, "LIV"), fund(8, "INF")];
        let order = FileOrder {
            record: RecordOrder::default(),
            items: vec![item(Some("LIV"), Some("12,90")), item(Some("INF"), None)],
        };
        let planned = plan(&order, &funds, terms(&vendor, true)).unwrap();
        assert_eq!(planned.len(), 2);
        assert_eq!(planned[0].copies.len(), 1);
        assert_eq!(planned[0].copies[0].price, Some(Money(1_290)));
        assert_eq!(planned[1].fund, FileFund::Named(FundId(8)));

        let problem = |order: &FileOrder, items_now: bool| {
            plan(order, &funds, terms(&vendor, items_now)).unwrap_err()
        };
        let mut other = order.clone();
        other.items[1].fund = Some("XYZ".into());
        assert_eq!(
            problem(&other, true),
            PlanProblem::FundNotOffered("XYZ".into())
        );
        let mut placeless = order.clone();
        placeless.items[0].policy = None;
        assert_eq!(problem(&placeless, true), PlanProblem::CopyWithoutPlaces);
        // Copies that only count need no places.
        assert!(plan(&placeless, &funds, terms(&vendor, false)).is_ok());
        let mut priced = order.clone();
        priced.items[0].price = Some("doze".into());
        assert_eq!(problem(&priced, true), PlanProblem::Price("doze".into()));
        let mut counted = FileOrder::default();
        counted.record.quantity = Some("2,5".into());
        assert_eq!(
            problem(&counted, false),
            PlanProblem::Quantity("2,5".into())
        );
        counted.record.quantity = None;
        counted.record.discount = Some("dez".into());
        assert_eq!(
            problem(&counted, false),
            PlanProblem::Discount("dez".into())
        );
    }
}
