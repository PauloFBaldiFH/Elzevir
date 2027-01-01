// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha sold at its point of sale, read for the migration
//! (docs/specs/circulation/sales.md, items 23 to 25): the kinds of charge that were for sale
//! become articles, and each payment of a purchase becomes a sale with its account lines.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::account::{CreditType, DebitType};
use elzevir_domain::catalog::Money;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::accounts::{self, AccountsRead, KohaAccountLine, KohaOffset, cents};
use super::circulation::zoned_from_utc;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::accounts::LineKind;
use crate::sales::{MAX_ARTICLE_NAME, MAX_PRICE, MAX_QUANTITY};

/// Most sales, or articles, in one write command.
pub const SALES_PER_COMMAND: usize = 200;

/// An article (`account_debit_types` with `can_be_sold`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaArticle {
    /// `description`, or the code when it has none.
    pub name: String,
    /// `default_amount`; zero when there is none.
    pub price: Money,
    /// The codes of the branches it is limited to; none is all of them.
    pub branches: Vec<String>,
    /// `archived`.
    pub archived: bool,
}

/// What a charge of a sale was for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSoldItem {
    /// The `accountlines_id` of the charge.
    pub line: u64,
    /// The name of its kind.
    pub name: String,
    /// `note`, when it says how many.
    pub quantity: u32,
    /// What each cost.
    pub unit: Money,
}

/// A sale: a payment of the kind `PURCHASE` by nobody the library knows, with what it paid
/// and what was given back of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSale {
    /// The `accountlines_id` of the payment.
    pub payment: u64,
    /// `branchcode`.
    pub branch: String,
    /// The login of `manager_id`, when that person has a staff account here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seller: Option<String>,
    /// When, in the library's zone.
    pub at: String,
    /// The lines, oldest first.
    pub lines: Vec<KohaAccountLine>,
    /// What each charge of them was for.
    pub sold: Vec<KohaSoldItem>,
    /// The offsets between them.
    pub offsets: Vec<KohaOffset>,
}

/// One write of articles and sales.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSalesBatch {
    /// The articles to add.
    pub articles: Vec<KohaArticle>,
    /// The sales to add.
    pub sales: Vec<KohaSale>,
}

/// What a write of them did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaSalesMigrated {
    /// Articles added.
    pub articles: usize,
    /// Articles left out: none of their branches came.
    pub articles_left: usize,
    /// Sales added.
    pub sales: usize,
    /// Sales a former run already added.
    pub sales_existing: usize,
    /// Sales left out: their branch did not come.
    pub sales_left: usize,
}

impl KohaSalesMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.articles += other.articles;
        self.articles_left += other.articles_left;
        self.sales += other.sales;
        self.sales_existing += other.sales_existing;
        self.sales_left += other.sales_left;
    }
}

/// The point of sale of a Koha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaSales {
    /// `EnablePointOfSale`.
    pub used: bool,
    /// The articles, in Koha's order.
    pub articles: Vec<KohaArticle>,
    /// The sales, the first one first.
    pub sales: Vec<KohaSale>,
}

/// A line of nobody as read.
struct Loose {
    line: KohaAccountLine,
    /// The code of the kind of charge.
    code: Option<String>,
    note: Option<String>,
    manager: Option<u64>,
}

/// Reads the articles and the sales. What becomes of a sale leaves the lines and the offsets
/// that the accounts left out.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let used = preference(tables, "EnablePointOfSale")
        .is_some_and(|value| !matches!(value.as_str(), "" | "0"));
    let names = kinds(rows(Table::DebitTypes));
    let articles = articles(
        rows(Table::DebitTypes),
        rows(Table::DebitTypeBranches),
        &names,
    );
    let loose = loose(tables, zone);
    let (links, mut offsets) = offsets(rows(Table::AccountOffsets), &loose, zone);
    let logins: BTreeMap<u64, &str> = (plan.staff_accounts.accounts.iter())
        .map(|staff| (staff.borrowernumber, staff.login.as_str()))
        .collect();
    let known = Known {
        loose: &loose,
        names: &names,
        logins: &logins,
    };
    let mut taken: BTreeSet<u64> = BTreeSet::new();
    let mut sales = Vec::new();
    for (id, payment) in &loose {
        if payment.line.kind != LineKind::Credit(CreditType::Purchase) || taken.contains(id) {
            continue;
        }
        let group = group(*id, &links);
        let Some(sale) = sale((*id, payment), &group, &known, &mut offsets) else {
            continue;
        };
        taken.extend(group);
        sales.push(sale);
    }
    let read = &mut plan.accounts_read;
    let before = read.lines_left.len();
    read.lines_left.retain(|id| !taken.contains(id));
    // Every one of them was of nobody.
    let came = before - read.lines_left.len();
    read.lines_of_nobody = read.lines_of_nobody.saturating_sub(came);
    let brought: usize = sales.iter().map(|sale: &KohaSale| sale.offsets.len()).sum();
    read.offsets_left = read.offsets_left.saturating_sub(brought);
    plan.sales = KohaSales {
        used,
        articles,
        sales,
    };
}

/// The name of each kind of charge, by code.
fn kinds(rows: &[Row]) -> BTreeMap<String, String> {
    rows.iter()
        .filter_map(|row| {
            let code = text(row, "code")?;
            let name = text(row, "description").unwrap_or_else(|| code.clone());
            Some((code, named(&name)))
        })
        .collect()
}

/// A name as an article keeps it: one line, as long as it may be.
fn named(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ARTICLE_NAME)
        .collect()
}

/// The kinds of charge that are for sale. Two of one name say their codes, so that both come.
///
/// Koha: `pos/pay.pl`, `Koha::Account::DebitTypes` with `can_be_sold`
fn articles(rows: &[Row], limits: &[Row], names: &BTreeMap<String, String>) -> Vec<KohaArticle> {
    let is_on = |row: &Row, column| text(row, column).is_some_and(|value| value != "0");
    let mut seen: BTreeSet<String> = BTreeSet::new();
    rows.iter()
        .filter(|row| is_on(row, "can_be_sold"))
        .filter_map(|row| {
            let code = text(row, "code")?;
            let name = names.get(&code).filter(|name| !name.is_empty())?;
            let name = if seen.insert(name.to_lowercase()) {
                name.clone()
            } else {
                named(&format!("{code} {name}"))
            };
            let price = cents(text(row, "default_amount").as_deref())
                .map_or(0, |(price, _)| price.0.clamp(0, MAX_PRICE.0));
            Some(KohaArticle {
                name,
                price: Money(price),
                branches: limits
                    .iter()
                    .filter(|limit| text(limit, "debit_type_code").as_ref() == Some(&code))
                    .filter_map(|limit| text(limit, "branchcode"))
                    .collect(),
                archived: is_on(row, "archived"),
            })
        })
        .collect()
}

/// The lines with no patron.
fn loose(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone) -> BTreeMap<u64, Loose> {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let methods = accounts::method_names(rows(Table::AuthorisedValues));
    // The kinds and the rounding of these lines were not counted with the patrons' ones.
    let mut read = AccountsRead::default();
    rows(Table::AccountLines)
        .iter()
        .filter(|row| text(row, "borrowernumber").is_none())
        .filter_map(|row| {
            let id = number(text(row, "accountlines_id").as_deref())?;
            let none = (&BTreeMap::new(), &BTreeMap::new());
            let mut line = accounts::line(row, id, zone, none, &mut read)?;
            line.method =
                text(row, "payment_type").map(|code| accounts::method_of(&methods, &code));
            Some((
                id,
                Loose {
                    line,
                    code: text(row, "debit_type_code"),
                    note: text(row, "note"),
                    manager: number(text(row, "manager_id").as_deref()),
                },
            ))
        })
        .collect()
}

/// Which lines move each other, and every movement by the first line it names.
type Links = BTreeMap<u64, Vec<u64>>;

fn offsets(
    rows: &[Row],
    loose: &BTreeMap<u64, Loose>,
    zone: &TimeZone,
) -> (Links, BTreeMap<u64, Vec<KohaOffset>>) {
    let mut links = Links::new();
    let mut offsets: BTreeMap<u64, Vec<KohaOffset>> = BTreeMap::new();
    for row in rows {
        let of =
            |column| number(text(row, column).as_deref()).filter(|id: &u64| loose.contains_key(id));
        let (credit, debit) = (of("credit_id"), of("debit_id"));
        let Some(first) = credit.or(debit) else {
            continue;
        };
        if let (Some(credit), Some(debit)) = (credit, debit) {
            links.entry(credit).or_default().push(debit);
            links.entry(debit).or_default().push(credit);
        }
        let Some((amount, _)) = cents(text(row, "amount").as_deref()) else {
            continue;
        };
        let (Some(kind), Some(created_at)) = (
            text(row, "type"),
            zoned_from_utc(text(row, "created_on").as_deref(), zone),
        ) else {
            continue;
        };
        offsets.entry(first).or_default().push(KohaOffset {
            credit,
            debit,
            kind,
            amount,
            created_at,
        });
    }
    (links, offsets)
}

/// The lines tied to `payment`: what it paid, and the refunds of that with their payouts.
fn group(payment: u64, links: &Links) -> BTreeSet<u64> {
    let mut group = BTreeSet::from([payment]);
    let mut next = vec![payment];
    while let Some(id) = next.pop() {
        for other in links.get(&id).into_iter().flatten() {
            if group.insert(*other) {
                next.push(*other);
            }
        }
    }
    group
}

/// What a sale is read with.
struct Known<'a> {
    /// The lines with no patron.
    loose: &'a BTreeMap<u64, Loose>,
    /// The name of each kind of charge.
    names: &'a BTreeMap<String, String>,
    /// The logins of the staff who have an account here, by `borrowernumber`.
    logins: &'a BTreeMap<u64, &'a str>,
}

/// The sale of a payment; `None` when it has no branch or paid nothing this dump has.
///
/// Koha: `Koha::Charges::Sales::purchase`
fn sale(
    (id, payment): (u64, &Loose),
    group: &BTreeSet<u64>,
    known: &Known<'_>,
    offsets: &mut BTreeMap<u64, Vec<KohaOffset>>,
) -> Option<KohaSale> {
    let branch = payment.line.branch.clone()?;
    let mut lines = Vec::with_capacity(group.len());
    let mut sold = Vec::new();
    for found in group.iter().filter_map(|id| known.loose.get(id)) {
        let mut line = found.line.clone();
        if let LineKind::Debit(kind) = line.kind
            && !matches!(kind, DebitType::Payout | DebitType::Void)
        {
            line.kind = LineKind::Debit(DebitType::Sale);
            line.reason = None;
            sold.push(item(found, known.names));
        }
        lines.push(line);
    }
    if sold.is_empty() {
        return None;
    }
    let offsets = group
        .iter()
        .filter_map(|id| offsets.remove(id))
        .flatten()
        .collect();
    Some(KohaSale {
        payment: id,
        branch,
        seller: (payment.manager)
            .and_then(|manager| known.logins.get(&manager))
            .map(|login| (*login).to_owned()),
        at: payment.line.created_at.clone(),
        lines,
        sold,
        offsets,
    })
}

/// What a charge was for. Koha keeps how many in the note.
fn item(found: &Loose, names: &BTreeMap<String, String>) -> KohaSoldItem {
    let amount = found.line.amount.0;
    let quantity = (found.note.as_deref())
        .and_then(|note| note.trim().parse::<u32>().ok())
        .filter(|many| (1..=MAX_QUANTITY).contains(many) && amount % i64::from(*many) == 0)
        .unwrap_or(1);
    let code = found.code.clone().unwrap_or_default();
    KohaSoldItem {
        line: found.line.accountlines_id,
        name: (names.get(&code).filter(|name| !name.is_empty()).cloned())
            .unwrap_or_else(|| named(&code)),
        quantity,
        unit: Money(amount / i64::from(quantity)),
    }
}

impl KohaPlan {
    /// The writes of the articles and of the sales, at most [`SALES_PER_COMMAND`] each.
    #[must_use]
    pub fn sales_batches(&self) -> Vec<KohaSalesBatch> {
        let articles = self.sales.articles.chunks(SALES_PER_COMMAND);
        let sales = self.sales.sales.chunks(SALES_PER_COMMAND);
        articles
            .map(|articles| KohaSalesBatch {
                articles: articles.to_vec(),
                sales: Vec::new(),
            })
            .chain(sales.map(|sales| KohaSalesBatch {
                articles: Vec::new(),
                sales: sales.to_vec(),
            }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseCashRegisters','1'),('EnablePointOfSale','1');
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `account_debit_types` (`code` varchar(80), `description` varchar(200),
  `can_be_invoiced` tinyint(1), `can_be_sold` tinyint(1), `default_amount` decimal(28,6),
  `is_system` tinyint(1), `archived` tinyint(1));
INSERT INTO `account_debit_types` VALUES ('OVERDUE','Overdue fine',0,0,NULL,1,0),
  ('BAG','Cloth bag',0,1,12.500000,0,0),('BAG2','Cloth  bag',0,1,NULL,0,1);
CREATE TABLE `account_debit_types_branches` (`debit_type_code` varchar(80),
  `branchcode` varchar(10));
INSERT INTO `account_debit_types_branches` VALUES ('BAG2','CTR');
CREATE TABLE `cash_registers` (`id` int, `name` varchar(24), `description` longtext,
  `branch` varchar(10), `branch_default` tinyint(1), `starting_float` decimal(28,6),
  `archived` tinyint(1));
INSERT INTO `cash_registers` VALUES (1,'Desk','','CTR',1,20.000000,0);
CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, `date` timestamp,
  `amount` decimal(28,6), `credit_type_code` varchar(80), `debit_type_code` varchar(80),
  `payment_type` varchar(80), `amountoutstanding` decimal(28,6), `timestamp` timestamp,
  `register_id` int, `branchcode` varchar(10), `note` mediumtext, `manager_id` int);
INSERT INTO `accountlines` VALUES
  (1,NULL,'2026-10-01 12:00:00',25,NULL,'BAG',NULL,0,'2026-10-01 12:00:00',NULL,'CTR','2',9),
  (2,NULL,'2026-10-01 12:00:00',3,NULL,'BAG2',NULL,0,'2026-10-01 12:00:00',NULL,'CTR','x',9),
  (3,NULL,'2026-10-01 12:00:00',-28,'PURCHASE',NULL,'CASH',0,'2026-10-01 12:00:00',1,'CTR',
   'POS SALE',9),
  (4,NULL,'2026-10-01 13:00:00',-5,'REFUND',NULL,'CASH',0,'2026-10-01 13:00:00',NULL,'CTR',
   NULL,9),
  (5,NULL,'2026-10-01 13:00:00',5,NULL,'PAYOUT','CASH',0,'2026-10-01 13:00:00',1,'CTR',NULL,9),
  (6,NULL,'2026-10-01 14:00:00',7,NULL,'OVERDUE',NULL,7,'2026-10-01 14:00:00',NULL,'CTR',
   NULL,9);
CREATE TABLE `account_offsets` (`id` int, `credit_id` int, `debit_id` int, `type` varchar(16),
  `amount` decimal(26,6), `created_on` timestamp);
INSERT INTO `account_offsets` VALUES (1,NULL,1,'CREATE',25,'2026-10-01 12:00:00'),
  (2,NULL,2,'CREATE',3,'2026-10-01 12:00:00'),(3,3,NULL,'CREATE',-28,'2026-10-01 12:00:00'),
  (4,3,1,'APPLY',-25,'2026-10-01 12:00:00'),(5,3,2,'APPLY',-3,'2026-10-01 12:00:00'),
  (6,4,1,'APPLY',-5,'2026-10-01 13:00:00'),(7,4,5,'APPLY',5,'2026-10-01 13:00:00'),
  (8,NULL,6,'CREATE',7,'2026-10-01 14:00:00');
";

    fn plan(dump: &str) -> KohaPlan {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 12, 1), &zone).unwrap()
    }

    #[test]
    fn what_was_for_sale_comes_as_articles() {
        let plan = plan(DUMP);
        assert!(plan.sales.used);
        let kept: Vec<_> = (plan.sales.articles.iter())
            .map(|one| {
                (
                    one.name.as_str(),
                    one.price.0,
                    one.branches.len(),
                    one.archived,
                )
            })
            .collect();
        // Two of one name say their codes.
        assert_eq!(
            kept,
            [
                ("Cloth bag", 1250, 0, false),
                ("BAG2 Cloth bag", 0, 1, true)
            ]
        );
    }

    #[test]
    fn a_purchase_comes_with_what_it_paid_and_what_was_given_back() {
        let plan = plan(DUMP);
        let [sale] = plan.sales.sales.as_slice() else {
            panic!("{:?}", plan.sales.sales);
        };
        assert_eq!((sale.payment, sale.branch.as_str()), (3, "CTR"));
        let sold: Vec<_> = (sale.sold.iter())
            .map(|one| (one.line, one.name.as_str(), one.quantity, one.unit.0))
            .collect();
        // A note that is no number is one of them.
        assert_eq!(sold, [(1, "Cloth bag", 2, 1250), (2, "Cloth bag", 1, 300)]);
        let lines: Vec<_> = sale.lines.iter().map(|one| one.accountlines_id).collect();
        assert_eq!(lines, [1, 2, 3, 4, 5]);
        assert_eq!(sale.offsets.len(), 7);
        // The charge of a patron who was deleted stays in Koha, as before.
        assert_eq!(plan.accounts_read.lines_left, [6]);
        assert_eq!(plan.accounts_read.lines_of_nobody, 1);
        assert_eq!(plan.accounts_read.offsets_left, 1);
        // The money is in the drawer, and nothing of it is left apart.
        assert_eq!(plan.cash.sales, 0);
        assert_eq!(plan.cash.sales_in_drawer, None);
        let at_desk: Vec<_> = (sale.lines.iter())
            .filter(|line| line.cash.is_some())
            .map(|line| line.accountlines_id)
            .collect();
        assert_eq!(at_desk, [3, 5]);
    }

    #[test]
    fn many_sales_are_written_in_parts() {
        let mut plan = plan(DUMP);
        let one = plan.sales.sales[0].clone();
        plan.sales.sales = vec![one; SALES_PER_COMMAND + 1];
        let parts: Vec<_> = (plan.sales_batches().iter())
            .map(|batch| (batch.articles.len(), batch.sales.len()))
            .collect();
        assert_eq!(parts, [(2, 0), (0, SALES_PER_COMMAND), (0, 1)]);
    }
}
