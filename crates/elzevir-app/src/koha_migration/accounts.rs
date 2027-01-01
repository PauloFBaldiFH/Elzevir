// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's patron accounts, read for the migration (docs/specs/migration/koha-circulation.md,
//! items 9 to 13): every line, paid or not, and the offsets between them.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::account::{CreditType, DebitType};
use elzevir_domain::catalog::Money;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item, zoned_from_utc};
use super::dump::{Row, Table};
use super::{KohaItem, KohaPlan, number, text};
use crate::accounts::{LineKind, MAX_ENTRY_REASON_CHARS};
use crate::patron_payment_methods::MAX_METHOD_CHARS;

/// Most account lines in one write command; a patron's account is never split.
pub const ACCOUNT_LINES_PER_COMMAND: usize = 500;

/// One line of a patron's account (`accountlines`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAccountLine {
    /// `accountlines_id`.
    pub accountlines_id: u64,
    /// The debit or credit type; one this version does not know is `MANUAL` or `CREDIT`.
    pub kind: LineKind,
    /// `status`.
    pub status: Option<String>,
    /// `amount`: positive for a debit, negative for a credit.
    pub amount: Money,
    /// `amountoutstanding`.
    pub outstanding: Money,
    /// The Item it is about (`itemnumber`).
    pub item: Option<KohaItem>,
    /// The Item of the current loan it is about (`issue_id`).
    pub loan: Option<KohaItem>,
    /// `branchcode`.
    pub branch: Option<String>,
    /// The name of its `payment_type`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// `credit_number`, the number Koha gave the credit (receipts.md, item 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_number: Option<String>,
    /// The session of a cash register it belongs to (cash-register.md, item 44).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cash: Option<super::KohaCashPlace>,
    /// Whether Koha counted it to the limit of loans, for a debit of a type the library made,
    /// which comes as `MANUAL` (`account_debit_types.restricts_checkouts`; account.md, item
    /// 8a). The types this version knows are said once, in the plan's `debts_not_counted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts_to_loans: Option<bool>,
    /// `description`, the reason of a charge or a credit made by hand (item 10c).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `date`, else `timestamp`, in the library's zone.
    pub created_at: String,
    /// `timestamp`, in the library's zone.
    pub updated_at: String,
}

/// One movement between lines (`account_offsets`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOffset {
    /// `credit_id`.
    pub credit: Option<u64>,
    /// `debit_id`.
    pub debit: Option<u64>,
    /// `type`.
    pub kind: String,
    /// `amount`.
    pub amount: Money,
    /// `created_on`, in the library's zone.
    pub created_at: String,
}

/// A patron's whole account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAccount {
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// The lines, oldest first.
    pub lines: Vec<KohaAccountLine>,
    /// The offsets between them.
    pub offsets: Vec<KohaOffset>,
}

/// One write of accounts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAccountBatch {
    /// The accounts to add.
    pub accounts: Vec<KohaAccount>,
}

/// What a write of accounts did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaAccountsMigrated {
    /// Accounts added.
    pub accounts: usize,
    /// Lines added.
    pub lines: usize,
    /// Offsets added.
    pub offsets: usize,
    /// Accounts a former run already added.
    pub already_migrated: usize,
    /// Accounts left out, by `borrowernumber`: the patron did not come.
    pub accounts_left: Vec<u64>,
}

impl KohaAccountsMigrated {
    /// Adds what another write did.
    pub fn add(&mut self, other: Self) {
        self.accounts += other.accounts;
        self.lines += other.lines;
        self.offsets += other.offsets;
        self.already_migrated += other.already_migrated;
        self.accounts_left.extend(other.accounts_left);
    }
}

/// What reading the accounts found besides the accounts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountsRead {
    /// Lines the dump does not describe well enough, by `accountlines_id` (0 when none).
    pub lines_left: Vec<u64>,
    /// How many of them name no patron: a sale to nobody, or a patron Koha deleted.
    pub lines_of_nobody: usize,
    /// Offsets that name no line that comes, or lack a value.
    pub offsets_left: usize,
    /// Types this version does not know, with how many lines came as `MANUAL` or `CREDIT`.
    pub other_types: BTreeMap<String, usize>,
    /// Amounts with more than cents, rounded.
    pub rounded: usize,
}

/// A Koha `decimal` in cents, rounded half away from zero; whether it was rounded.
pub(super) fn cents(value: Option<&str>) -> Option<(Money, bool)> {
    let value = value?;
    let (negative, digits) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value.strip_prefix('+').unwrap_or(value)),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let digit = |at: usize| i64::from(fraction.as_bytes().get(at).map_or(0, |b| b - b'0'));
    let rest = fraction.get(2..).unwrap_or("");
    let mut amount = whole
        .checked_mul(100)?
        .checked_add(digit(0) * 10 + digit(1))?;
    if digit(2) >= 5 {
        amount = amount.checked_add(1)?;
    }
    let rounded = rest.bytes().any(|b| b != b'0');
    Some((Money(if negative { -amount } else { amount }), rounded))
}

/// The type with this code, when Koha has it: a sale is of the Elzevir only (sales.md, item
/// 10), and a type the library called so is its own.
fn known(code: &str) -> Option<DebitType> {
    DebitType::from_code(code).filter(|kind| *kind != DebitType::Sale)
}

/// The line's type, from exactly one of the two codes, and the code when it is one of this Koha.
fn kind(row: &Row) -> Option<(LineKind, Option<String>)> {
    match (text(row, "debit_type_code"), text(row, "credit_type_code")) {
        (Some(code), None) => Some(match known(&code) {
            Some(kind) => (LineKind::Debit(kind), None),
            None => (LineKind::Debit(DebitType::Manual), Some(code)),
        }),
        (None, Some(code)) => {
            let known = CreditType::from_code(&code).filter(|kind| kind.installed_by_koha());
            Some(match known {
                Some(kind) => (LineKind::Credit(kind), None),
                None => (LineKind::Credit(CreditType::Credit), Some(code)),
            })
        }
        _ => None,
    }
}

/// A method's name as the register keeps it.
fn named(name: &str) -> String {
    let name = name.trim();
    let end = name.char_indices().nth(MAX_METHOD_CHARS);
    end.map_or(name, |(end, _)| name.split_at(end).0.trim_end())
        .to_owned()
}

/// Each `PAYMENT_TYPE` authorised value, by code, with its name, in Koha's order.
fn payment_methods(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter()
        .filter(|row| text(row, "category").as_deref() == Some("PAYMENT_TYPE"))
        .filter_map(|row| {
            let code = text(row, "authorised_value")?;
            let name = text(row, "lib").unwrap_or_else(|| code.clone());
            Some((code, named(&name)))
        })
        .filter(|(_, name)| !name.is_empty())
        .collect()
}

/// The name of each payment method, by code.
pub(super) type MethodNames = BTreeMap<String, String>;

/// The names of the payment methods.
pub(super) fn method_names(rows: &[Row]) -> MethodNames {
    payment_methods(rows).into_iter().collect()
}

/// The name of the method with this code.
pub(super) fn method_of(methods: &MethodNames, code: &str) -> String {
    methods.get(code).cloned().unwrap_or_else(|| named(code))
}

const fn credit_line(kind: LineKind) -> bool {
    matches!(kind, LineKind::Credit(_))
}

/// The types of credit Koha marked to take a number (`credit_number_enabled`), or `None`
/// when the dump has no table of credit types. The mark of a type the library made brings
/// nothing, as its lines do not come.
fn numbered_credits(rows: Option<&Vec<Row>>) -> Option<Vec<CreditType>> {
    let marked: Vec<String> = rows?
        .iter()
        .filter(|row| text(row, "credit_number_enabled").is_some_and(|mark| mark != "0"))
        .filter_map(|row| text(row, "code"))
        .collect();
    let kinds = CreditType::ALL.into_iter();
    Some(
        kinds
            .filter(|kind| kind.installed_by_koha() && marked.iter().any(|c| c == kind.code()))
            .collect(),
    )
}

/// The codes of the types of debt Koha lent in spite of (`restricts_checkouts` off).
///
/// Koha: `Koha::Account::non_issues_charges`
fn spared_types(rows: &[Row]) -> BTreeSet<String> {
    rows.iter()
        .filter(|row| text(row, "restricts_checkouts").as_deref() == Some("0"))
        .filter_map(|row| text(row, "code"))
        .collect()
}

/// Reads `accountlines` and `account_offsets` into the plan, by patron.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let barcodes = barcodes(tables);
    let loans: BTreeMap<u64, KohaItem> = rows(Table::Issues)
        .iter()
        .filter_map(|row| {
            Some((
                number(text(row, "issue_id").as_deref())?,
                row_item(row, &barcodes)?,
            ))
        })
        .collect();
    let methods = payment_methods(rows(Table::AuthorisedValues));
    plan.payment_methods = methods.iter().map(|(_, name)| name.clone()).collect();
    plan.cash_methods = (methods.iter())
        .filter(|(code, _)| super::cash::is_cash(code))
        .map(|(_, name)| name.clone())
        .collect();
    plan.numbered_credits = numbered_credits(tables.get(&Table::CreditTypes));
    let spared = spared_types(rows(Table::DebitTypes));
    plan.debts_not_counted = DebitType::ALL
        .into_iter()
        .filter(|kind| *kind != DebitType::Sale && spared.contains(kind.code()))
        .collect();
    let methods: MethodNames = methods.into_iter().collect();
    let read = &mut plan.accounts_read;
    let mut accounts: BTreeMap<u64, KohaAccount> = BTreeMap::new();
    let mut owners: BTreeMap<u64, u64> = BTreeMap::new();
    for row in rows(Table::AccountLines) {
        let id = number(text(row, "accountlines_id").as_deref()).unwrap_or(0);
        let borrowernumber = number(text(row, "borrowernumber").as_deref());
        let line = borrowernumber.and_then(|_| line(row, id, zone, (&barcodes, &loans), read));
        let (Some(borrowernumber), Some(mut line)) = (borrowernumber, line) else {
            read.lines_left.push(id);
            read.lines_of_nobody += usize::from(text(row, "borrowernumber").is_none());
            continue;
        };
        line.counts_to_loans = text(row, "debit_type_code")
            .filter(|code| known(code).is_none())
            .map(|code| !spared.contains(&code));
        // A dump without the names still says which one it was.
        line.method = text(row, "payment_type").map(|code| method_of(&methods, &code));
        owners.insert(id, borrowernumber);
        accounts
            .entry(borrowernumber)
            .or_insert_with(|| KohaAccount {
                borrowernumber,
                lines: Vec::new(),
                offsets: Vec::new(),
            })
            .lines
            .push(line);
    }
    for row in rows(Table::AccountOffsets) {
        let credit = number(text(row, "credit_id").as_deref());
        let debit = number(text(row, "debit_id").as_deref());
        let owner = [credit, debit]
            .into_iter()
            .flatten()
            .find_map(|id| owners.get(&id));
        let offset = cents(text(row, "amount").as_deref()).and_then(|(amount, _)| {
            Some(KohaOffset {
                credit: credit.filter(|id| owners.contains_key(id)),
                debit: debit.filter(|id| owners.contains_key(id)),
                kind: text(row, "type")?,
                amount,
                created_at: zoned_from_utc(text(row, "created_on").as_deref(), zone)?,
            })
        });
        match (owner.and_then(|owner| accounts.get_mut(owner)), offset) {
            (Some(account), Some(offset)) => account.offsets.push(offset),
            _ => read.offsets_left += 1,
        }
    }
    for account in accounts.values_mut() {
        account.lines.sort_by_key(|line| line.accountlines_id);
    }
    plan.accounts = accounts.into_values().collect();
}

/// A line but for its method, whoever it is of.
pub(super) fn line(
    row: &Row,
    id: u64,
    zone: &TimeZone,
    (barcodes, loans): (&BTreeMap<u64, String>, &BTreeMap<u64, KohaItem>),
    read: &mut AccountsRead,
) -> Option<KohaAccountLine> {
    let accountlines_id = (id > 0).then_some(id)?;
    let (amount, amount_rounded) = cents(text(row, "amount").as_deref())?;
    // Koha reads an empty one as nothing owed. One that is there and cannot be read is not.
    let (outstanding, outstanding_rounded) = match text(row, "amountoutstanding") {
        Some(written) => cents(Some(&written))?,
        None => (Money(0), false),
    };
    let updated_at = zoned_from_utc(text(row, "timestamp").as_deref(), zone);
    let created_at =
        zoned_from_utc(text(row, "date").as_deref(), zone).or_else(|| updated_at.clone())?;
    let (kind, local) = kind(row)?;
    if let Some(code) = local {
        *read.other_types.entry(code).or_default() += 1;
    }
    read.rounded += usize::from(amount_rounded || outstanding_rounded);
    Some(KohaAccountLine {
        accountlines_id,
        kind,
        status: text(row, "status"),
        amount,
        outstanding,
        item: row_item(row, barcodes),
        loan: number(text(row, "issue_id").as_deref()).and_then(|issue| loans.get(&issue).cloned()),
        branch: text(row, "branchcode"),
        method: None,
        counts_to_loans: None,
        reason: reason(row, kind),
        receipt_number: text(row, "credit_number")
            .filter(|number| !number.trim().is_empty() && credit_line(kind)),
        cash: None,
        updated_at: updated_at.unwrap_or_else(|| created_at.clone()),
        created_at,
    })
}

/// The reason of a charge or a credit made by hand, which Koha shows to the staff and to the
/// patron, as the Elzevir does. The other lines say what they are by their type, and Koha's
/// `note`, which only its staff reads, stays there: here the patron would read it.
fn reason(row: &Row, kind: LineKind) -> Option<String> {
    let by_hand = matches!(
        kind,
        LineKind::Debit(DebitType::Manual) | LineKind::Credit(CreditType::Credit)
    );
    text(row, "description")
        .filter(|_| by_hand)
        .map(|reason| reason.chars().take(MAX_ENTRY_REASON_CHARS).collect())
}

impl KohaPlan {
    /// The writes of accounts, each whole, about [`ACCOUNT_LINES_PER_COMMAND`] lines each.
    #[must_use]
    pub fn account_batches(&self) -> Vec<KohaAccountBatch> {
        let mut batches = Vec::new();
        let mut batch = KohaAccountBatch::default();
        let mut lines = 0;
        for account in &self.accounts {
            if lines > 0 && lines + account.lines.len() > ACCOUNT_LINES_PER_COMMAND {
                batches.push(std::mem::take(&mut batch));
                lines = 0;
            }
            lines += account.lines.len();
            batch.accounts.push(account.clone());
        }
        if !batch.accounts.is_empty() {
            batches.push(batch);
        }
        batches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_method_name_is_cut_where_the_register_ends_it() {
        assert_eq!(named(" Pix "), "Pix");
        assert_eq!(named(&"é".repeat(101)), "é".repeat(100));
    }

    #[test]
    fn koha_decimals_become_cents() {
        let money = |value| cents(Some(value));
        assert_eq!(money("5.000000"), Some((Money(500), false)));
        assert_eq!(money("-2.500000"), Some((Money(-250), false)));
        assert_eq!(money("0.333333"), Some((Money(33), true)));
        assert_eq!(money("1.005000"), Some((Money(101), true)));
        assert_eq!(money("12"), Some((Money(1200), false)));
        assert_eq!(money(".5"), Some((Money(50), false)));
        for wrong in ["", "-", ".", "1e3", "1.2.3", "abc"] {
            assert_eq!(money(wrong), None, "{wrong}");
        }
    }
}
