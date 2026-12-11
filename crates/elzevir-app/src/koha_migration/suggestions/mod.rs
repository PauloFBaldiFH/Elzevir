// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's purchase suggestions for the switch: `suggestions` and the `OPAC_SUG` and
//! `SUGGEST` authorised values (docs/specs/acquisitions/suggestions.md, item 29).
//!
//! The plan keeps Koha's numbers and codes: the writer finds the patron, branch, Instance
//! and format through the keys and translations the switch already keeps, and counts what
//! it cannot find.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};
use crate::purchase_suggestions::{
    MAX_ISBN_CHARS, MAX_NOTE_CHARS, MAX_QUANTITY, MAX_REASON_CHARS, MAX_TEXT_CHARS, MAX_YEAR,
};

/// A day and the staff account of one of Koha's marks, either of which may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaMark {
    /// The day (`manageddate`, `accepteddate`...).
    pub on: Option<Date>,
    /// The login of the staff account (`managedby`, `acceptedby`...), when the switch
    /// brings that account.
    pub by: Option<String>,
}

/// A row of `suggestions` as the dump has it, staff already as logins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaSuggestionRow {
    /// `suggestionid`, Koha's key.
    pub id: u64,
    /// `suggestedby`, the patron's `borrowernumber`.
    pub patron: Option<u64>,
    /// `suggesteddate`.
    pub suggested_on: Option<Date>,
    /// `manageddate` and `managedby`.
    pub managed: KohaMark,
    /// `accepteddate` and `acceptedby`.
    pub accepted: KohaMark,
    /// `rejecteddate` and `rejectedby`.
    pub rejected: KohaMark,
    /// `lastmodificationdate` and `lastmodificationby`.
    pub changed: KohaMark,
    /// Staff numbers of the row whose account the switch does not bring.
    pub staff_missing: usize,
    /// `STATUS` as written.
    pub status: String,
    /// `archived`.
    pub archived: bool,
    /// `title`.
    pub title: Option<String>,
    /// `author`.
    pub author: Option<String>,
    /// `publishercode`.
    pub publisher: Option<String>,
    /// `place`.
    pub place: Option<String>,
    /// `collectiontitle`, the series.
    pub series: Option<String>,
    /// `isbn`.
    pub isbn: Option<String>,
    /// `publicationyear`, or `copyrightdate` when that is empty or 0.
    pub year: Option<i64>,
    /// `quantity`.
    pub quantity: Option<i64>,
    /// `itemtype`, a Koha type code.
    pub item_type: Option<String>,
    /// `patronreason`.
    pub reader_reason: Option<String>,
    /// `note`, the reader's.
    pub note: Option<String>,
    /// `branchcode`.
    pub branch: Option<String>,
    /// `biblionumber`.
    pub biblionumber: Option<u64>,
    /// `reason`, the staff's.
    pub staff_reason: Option<String>,
    /// `staff_note`.
    pub staff_note: Option<String>,
    /// Whether `volumedesc` had text, which no field keeps.
    pub volume: bool,
    /// `budgetid`, the Koha fund.
    pub fund: Option<u64>,
    /// `price`, as Koha wrote it.
    pub price: Option<String>,
    /// `currency`, the name of a Koha currency.
    pub currency: Option<String>,
}

/// The fund, price and currency of a Koha suggestion (budgets.md, items 21 and 22); the
/// writer finds the fund and the currency and computes the total.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSuggestionCost {
    /// Koha's `budget_id` of the fund.
    pub fund: Option<u64>,
    /// The price of one copy.
    pub price: Option<Amount>,
    /// The name of the Koha currency of the price; none without a price.
    pub currency: Option<String>,
}

/// A Koha suggestion, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSuggestion {
    /// Koha's `suggestionid`, kept at the edge.
    pub koha_id: u64,
    /// The patron's `borrowernumber`.
    pub patron: Option<u64>,
    /// The title, 1 to 255 characters.
    pub title: String,
    /// The author.
    pub author: Option<String>,
    /// The publisher.
    pub publisher: Option<String>,
    /// The place of publication.
    pub place: Option<String>,
    /// The series.
    pub series: Option<String>,
    /// The ISBN as typed.
    pub isbn: Option<String>,
    /// The year, 1 to 9999.
    pub year: Option<u16>,
    /// The quantity, 1 to 999.
    pub quantity: Option<u16>,
    /// The Koha type code the writer translates into a format.
    pub item_type: Option<String>,
    /// The reader's reason, as text.
    pub reader_reason: Option<String>,
    /// The reader's note.
    pub note: Option<String>,
    /// The branch's Koha code.
    pub branch: Option<String>,
    /// The record's `biblionumber`.
    pub biblionumber: Option<u64>,
    /// The status (item 15).
    pub status: SuggestionStatus,
    /// The day suggested.
    pub suggested_on: Date,
    /// The last status change; Koha's `managedby` is also the manager (item 19).
    pub managed: KohaMark,
    /// Accepted.
    pub accepted: KohaMark,
    /// Rejected.
    pub rejected: KohaMark,
    /// The last edit.
    pub changed: KohaMark,
    /// The staff reason, as text.
    pub staff_reason: Option<String>,
    /// The staff note.
    pub staff_note: Option<String>,
    /// Archived.
    pub archived: bool,
    /// The fund, price and currency.
    #[serde(default)]
    pub cost: KohaSuggestionCost,
}

/// The suggestions and the two reason lists of a switch, written in one command.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSuggestionsBatch {
    /// The reader reasons (`OPAC_SUG`), by Koha's order.
    pub reader_reasons: Vec<String>,
    /// The staff reasons (`SUGGEST`), by Koha's order.
    pub staff_reasons: Vec<String>,
    /// The suggestions, by `suggestionid`.
    pub suggestions: Vec<KohaSuggestion>,
}

/// What the writer did with the batch (item 29).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaSuggestionsMigrated {
    /// Suggestions written.
    pub suggestions: usize,
    /// Suggestions an earlier switch brought, found again by their Koha number and left
    /// as they are.
    pub again: usize,
    /// Reasons added to the two lists; one the list has already is not added again.
    pub reasons: usize,
    /// Suggestions whose patron did not come or is gone.
    pub patron_missing: usize,
    /// Suggestions whose branch did not come.
    pub branch_missing: usize,
    /// Suggestions whose record did not come.
    pub record_missing: usize,
    /// Suggestions whose Koha type has no format in the library's translation.
    pub format_missing: usize,
    /// Suggestions whose fund did not come, brought without one (budgets.md, item 22).
    pub fund_missing: usize,
    /// Suggestions whose price's currency has no code, priced in the active one.
    pub currency_missing: usize,
    /// Suggestions whose total would pass the largest amount, brought without a price.
    pub total_too_large: usize,
}

/// Why a Koha suggestion does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SuggestionLeftover {
    /// No title, which item 1 requires.
    NoTitle,
    /// No `suggesteddate`, or not a date.
    NoDate,
}

/// What reading the suggestions found, for the report (item 29). No count names a patron.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuggestionsRead {
    /// Suggestions that do not come, by why.
    pub left: BTreeMap<SuggestionLeftover, usize>,
    /// Suggestions with a custom `SUGGEST_STATUS`, which come as pending.
    pub custom_status: usize,
    /// Suggestions with a text cut at its limit, or a control character taken out.
    pub cut: usize,
    /// Suggestions with a year or quantity outside item 1's limits, which comes as none.
    pub out_of_range: usize,
    /// Suggestions naming a staff member whose account the switch does not bring.
    pub staff_missing: usize,
    /// Suggestions with `volumedesc`, which no field keeps.
    pub volume: usize,
    /// Suggestions whose price is negative, unreadable or too large, brought without one
    /// (budgets.md, item 22).
    pub bad_price: usize,
}

/// Reads `suggestions` into `plan.suggestions`, after the staff, and the two authorised
/// value categories into the reason lists.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let logins: BTreeSet<&str> = plan
        .staff_accounts
        .accounts
        .iter()
        .map(|account| account.login.as_str())
        .collect();
    let staff: BTreeMap<u64, String> = rows(Table::Borrowers)
        .iter()
        .filter_map(|row| {
            let login = text(row, "userid").filter(|login| logins.contains(login.as_str()))?;
            Some((number(text(row, "borrowernumber").as_deref())?, login))
        })
        .collect();
    for row in rows(Table::AuthorisedValues) {
        let list = match text(row, "category").as_deref() {
            Some("OPAC_SUG") => &mut plan.suggestion_reader_reasons,
            Some("SUGGEST") => &mut plan.suggestion_staff_reasons,
            _ => continue,
        };
        if let Some(name) = text(row, "lib").or_else(|| text(row, "authorised_value")) {
            list.push(name);
        }
    }
    for row in rows(Table::Suggestions) {
        let Some(id) = number(text(row, "suggestionid").as_deref()) else {
            continue;
        };
        plan.suggestions.push(suggestion_row(row, id, &staff));
    }
    plan.suggestions.sort_by_key(|row| row.id);
}

fn suggestion_row(row: &Row, id: u64, staff: &BTreeMap<u64, String>) -> KohaSuggestionRow {
    let mut staff_missing = 0;
    let mut mark = |day: &str, by: &str| {
        let number = number(text(row, by).as_deref());
        let login = number.and_then(|number| staff.get(&number).cloned());
        staff_missing += usize::from(number.is_some() && login.is_none());
        KohaMark {
            on: date(text(row, day).as_deref()),
            by: login,
        }
    };
    let managed = mark("manageddate", "managedby");
    let accepted = mark("accepteddate", "acceptedby");
    let rejected = mark("rejecteddate", "rejectedby");
    let changed = mark("lastmodificationdate", "lastmodificationby");
    let whole = |column| text(row, column).and_then(|value| value.parse::<i64>().ok());
    let filled = |column| text(row, column).is_some_and(|value| value != "0");
    KohaSuggestionRow {
        id,
        patron: number(text(row, "suggestedby").as_deref()),
        suggested_on: date(text(row, "suggesteddate").as_deref()),
        managed,
        accepted,
        rejected,
        changed,
        staff_missing,
        status: text(row, "status").unwrap_or_default(),
        archived: filled("archived"),
        title: text(row, "title"),
        author: text(row, "author"),
        publisher: text(row, "publishercode"),
        place: text(row, "place"),
        series: text(row, "collectiontitle"),
        isbn: text(row, "isbn"),
        year: whole("publicationyear")
            .filter(|year| *year != 0)
            .or_else(|| whole("copyrightdate")),
        quantity: whole("quantity"),
        item_type: text(row, "itemtype"),
        reader_reason: text(row, "patronreason"),
        note: text(row, "note"),
        branch: text(row, "branchcode"),
        biblionumber: number(text(row, "biblionumber").as_deref()),
        staff_reason: text(row, "reason"),
        staff_note: text(row, "staff_note"),
        volume: text(row, "volumedesc").is_some(),
        fund: number(text(row, "budgetid").as_deref()),
        price: text(row, "price"),
        currency: text(row, "currency"),
    }
}

/// `text` without the control characters item 1 refuses, trimmed and cut to `most`
/// characters; `None` when nothing is left. The flag says whether anything changed.
fn fitted(text: Option<&str>, most: usize, multiline: bool) -> (Option<String>, bool) {
    let Some(text) = text else {
        return (None, false);
    };
    let kept = |c: &char| !c.is_control() || (multiline && matches!(c, '\n' | '\r' | '\t'));
    let clean: String = text.chars().filter(kept).collect();
    let cut: String = clean.trim().chars().take(most).collect();
    let cut = cut.trim().to_owned();
    let changed = cut != text.trim();
    ((!cut.is_empty()).then_some(cut), changed)
}

/// A number within `1..=most`, or none; 0 is Koha's empty value, not out of range.
fn bounded(value: Option<i64>, most: u16) -> (Option<u16>, bool) {
    match value {
        None | Some(0) => (None, false),
        Some(value) => match u16::try_from(value) {
            Ok(value) if (1..=most).contains(&value) => (Some(value), false),
            _ => (None, true),
        },
    }
}

/// Up to [`MAX_REASON_CHARS`] characters of each name, once each ignoring case, as the
/// reason lists keep them (item 13).
fn reason_list(names: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    names
        .iter()
        .filter_map(|name| fitted(Some(name), MAX_REASON_CHARS, false).0)
        .filter(|name| seen.insert(name.to_lowercase()))
        .collect()
}

impl KohaPlan {
    /// The suggestions and reasons that come, and what was left out or changed (item 29).
    #[must_use]
    pub fn suggestions_batch(&self) -> (KohaSuggestionsBatch, SuggestionsRead) {
        let mut read = SuggestionsRead::default();
        let mut batch = KohaSuggestionsBatch {
            reader_reasons: reason_list(&self.suggestion_reader_reasons),
            staff_reasons: reason_list(&self.suggestion_staff_reasons),
            suggestions: Vec::with_capacity(self.suggestions.len()),
        };
        for row in &self.suggestions {
            match suggestion(row, &mut read) {
                Ok(suggestion) => batch.suggestions.push(suggestion),
                Err(why) => *read.left.entry(why).or_default() += 1,
            }
        }
        (batch, read)
    }
}

impl KohaSuggestionRow {
    /// The suggestion this row becomes, or why it is left out, as
    /// [`KohaPlan::suggestions_batch`] decides.
    pub(crate) fn suggestion(&self) -> Result<KohaSuggestion, SuggestionLeftover> {
        suggestion(self, &mut SuggestionsRead::default())
    }
}

fn suggestion(
    row: &KohaSuggestionRow,
    read: &mut SuggestionsRead,
) -> Result<KohaSuggestion, SuggestionLeftover> {
    let mut cut = false;
    let mut fit = |text: &Option<String>, most, multiline| {
        let (text, changed) = fitted(text.as_deref(), most, multiline);
        cut |= changed;
        text
    };
    let title = fit(&row.title, MAX_TEXT_CHARS, false).ok_or(SuggestionLeftover::NoTitle)?;
    let suggested_on = row.suggested_on.ok_or(SuggestionLeftover::NoDate)?;
    let status = SuggestionStatus::from_koha(&row.status).unwrap_or_else(|| {
        read.custom_status += 1;
        SuggestionStatus::Pending
    });
    let suggestion = KohaSuggestion {
        koha_id: row.id,
        patron: row.patron,
        title,
        author: fit(&row.author, MAX_TEXT_CHARS, false),
        publisher: fit(&row.publisher, MAX_TEXT_CHARS, false),
        place: fit(&row.place, MAX_TEXT_CHARS, false),
        series: fit(&row.series, MAX_TEXT_CHARS, false),
        isbn: fit(&row.isbn, MAX_ISBN_CHARS, false),
        year: None,
        quantity: None,
        item_type: row.item_type.clone(),
        reader_reason: fit(&row.reader_reason, MAX_REASON_CHARS, false),
        note: fit(&row.note, MAX_NOTE_CHARS, true),
        branch: row.branch.clone(),
        biblionumber: row.biblionumber,
        status,
        suggested_on,
        managed: row.managed.clone(),
        accepted: row.accepted.clone(),
        rejected: row.rejected.clone(),
        changed: row.changed.clone(),
        staff_reason: fit(&row.staff_reason, MAX_REASON_CHARS, false),
        staff_note: fit(&row.staff_note, MAX_NOTE_CHARS, true),
        archived: row.archived,
        cost: KohaSuggestionCost::default(),
    };
    let (year, year_out) = bounded(row.year, MAX_YEAR);
    let (quantity, quantity_out) = bounded(row.quantity, MAX_QUANTITY);
    read.cut += usize::from(cut);
    read.out_of_range += usize::from(year_out || quantity_out);
    read.staff_missing += usize::from(row.staff_missing > 0);
    read.volume += usize::from(row.volume);
    let cost = cost(row);
    read.bad_price += usize::from(row.price.is_some() && cost.price.is_none());
    Ok(KohaSuggestion {
        year,
        quantity,
        cost,
        ..suggestion
    })
}

/// The fund, price and currency of `row`: a price Koha wrote, zero included, unless it
/// is negative, unreadable or too large; its currency only beside a price, since Koha's
/// staff form always sends the active one (budgets.md, item 22).
fn cost(row: &KohaSuggestionRow) -> KohaSuggestionCost {
    let price = row
        .price
        .as_deref()
        .and_then(|text| Amount::parse(text, DecimalMark::Point).ok());
    KohaSuggestionCost {
        fund: row.fund,
        price,
        currency: price.and(row.currency.clone().filter(|name| !name.trim().is_empty())),
    }
}

#[cfg(test)]
mod tests;
