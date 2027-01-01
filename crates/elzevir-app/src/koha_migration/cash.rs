// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's cash registers and cash-ups, read for the migration
//! (docs/specs/circulation/cash-register.md, items 44 and 45): the registers, each cash-up as
//! a session nobody counted, and the session of each account line.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::Money;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::accounts::cents;
use super::circulation::zoned_from_utc;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::cash::{MAX_TEXT_CHARS, RegisterDetails};

/// Most cash-ups in one write command.
pub const CASH_UPS_PER_COMMAND: usize = 500;

/// The methods Koha treats as cash, by code.
///
/// Koha: `Koha::Account::pay` (`RegisterRequired`)
const CASH_CODES: [&str; 2] = ["CASH", "SIP00"];

/// Whether Koha treats the method with this code as cash.
pub(super) fn is_cash(code: &str) -> bool {
    CASH_CODES
        .iter()
        .any(|known| code.eq_ignore_ascii_case(known))
}

/// A cash register (`cash_registers`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCashRegister {
    /// `branch`.
    pub branch: String,
    /// `name`, `description` and `starting_float`.
    pub details: RegisterDetails,
    /// `branch_default`.
    pub is_default: bool,
    /// `archived`.
    pub archived: bool,
    /// Its cash-ups, the first one first.
    pub cash_ups: Vec<KohaCashUp>,
    /// Since when the money of the last lines is in the drawer; `None` when no session opens.
    pub open_since: Option<String>,
}

/// A cash-up (`cash_register_actions` of code `CASHUP`), with what it closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCashUp {
    /// When the one before was made, or the first line, in the library's zone.
    pub opened_at: String,
    /// `timestamp`, in the library's zone.
    pub closed_at: String,
    /// The login of `manager_id`, when that person has a staff account here.
    pub closed_by: Option<String>,
    /// `amount` with the sign of a drawer: above zero when more came in than went out.
    pub amount: Money,
}

/// The session an account line belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCashPlace {
    /// The register's branch.
    pub branch: String,
    /// The register's name.
    pub register: String,
    /// When the session was closed; `None` for the one still open.
    pub closed_at: Option<String>,
    /// Whether the money went through the drawer.
    pub in_drawer: bool,
}

/// What a write of one register did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaCashMigrated {
    /// Registers added.
    pub registers: usize,
    /// Registers left out, because their branch did not come.
    pub registers_left: usize,
    /// Cash-ups added as closed sessions.
    pub cash_ups: usize,
    /// Sessions opened with the money since the last cash-up.
    pub opened: usize,
}

impl KohaCashMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.registers += other.registers;
        self.registers_left += other.registers_left;
        self.cash_ups += other.cash_ups;
        self.opened += other.opened;
    }
}

/// The registers of a Koha, and what reading them found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCash {
    /// `UseCashRegisters`.
    pub used: bool,
    /// The registers, in Koha's order.
    pub registers: Vec<KohaCashRegister>,
    /// Registers without a branch or a name.
    pub registers_left: usize,
    /// Cash-ups without a register that comes, a time, or a readable amount.
    pub cash_ups_left: usize,
    /// Lines since the last cash-up that belong to no session, because none opens.
    pub loose_lines: usize,
    /// Lines at a register of sales to nobody that do not come, because what was sold is not
    /// in the dump.
    pub sales: usize,
    /// What those since the last cash-up left in the drawer of a register that opens, if any.
    pub sales_in_drawer: Option<Money>,
}

/// What a row of `accountlines` says of the drawer.
struct AtRegister {
    register: u64,
    at: String,
    in_drawer: bool,
    /// A void, which Koha ties to no register: it is here for the money since the last
    /// cash-up only, whose expected amount no Koha wrote.
    is_void: bool,
}

/// One cash-up as read: when, in the dump's own time, and what it closed.
type CashUps = BTreeMap<String, (Money, Option<u64>)>;

/// Reads the registers, and gives each line of the accounts its session. The accounts and
/// the staff are in the plan already.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let used = preference(tables, "UseCashRegisters")
        .is_some_and(|value| !matches!(value.as_str(), "" | "0"));
    let mut cash = KohaCash {
        used,
        ..KohaCash::default()
    };
    let registers = registers(rows(Table::CashRegisters), &mut cash);
    let ups = cash_ups(
        rows(Table::CashRegisterActions),
        &registers,
        zone,
        &mut cash,
    );
    let logins: BTreeMap<u64, &str> = (plan.staff_accounts.accounts.iter())
        .map(|staff| (staff.borrowernumber, staff.login.as_str()))
        .collect();
    let comes: BTreeSet<u64> = (plan.accounts.iter())
        .flat_map(|account| &account.lines)
        .chain(plan.sales.sales.iter().flat_map(|sale| &sale.lines))
        .map(|line| line.accountlines_id)
        .collect();
    let lines = at_registers(tables, &registers);
    let nothing = CashUps::new();
    // The first line of each session, by the register and the moment it closed.
    let mut first: BTreeMap<(u64, Option<&str>), &str> = BTreeMap::new();
    let closed = |line: &AtRegister| {
        let ups = ups.get(&line.register).unwrap_or(&nothing);
        ups.range(line.at.clone()..)
            .next()
            .map(|(at, _)| at.as_str())
    };
    for (id, line) in &lines {
        if comes.contains(id) {
            let at = first
                .entry((line.register, closed(line)))
                .or_insert(&line.at);
            *at = line.at.as_str().min(at);
        }
    }
    let zoned = |at: &str| zoned_from_utc(Some(at), zone).unwrap_or_default();
    for (id, mut register) in registers.clone() {
        let ups = ups.get(&id).unwrap_or(&nothing);
        let first = |closed_at| first.get(&(id, closed_at)).copied();
        register.cash_ups = sessions(ups, first, &logins, zoned);
        if used && !register.archived {
            let last = ups.last_key_value().map(|(at, _)| at.as_str());
            register.open_since = first(None).map(|line| zoned(last.unwrap_or(line)));
        }
        cash.registers.push(register);
    }
    let opens: BTreeSet<u64> = registers
        .keys()
        .zip(&cash.registers)
        .filter(|(_, register)| register.open_since.is_some())
        .map(|(id, _)| *id)
        .collect();
    let mut places: BTreeMap<u64, KohaCashPlace> = BTreeMap::new();
    for (id, line) in &lines {
        let closed_at = closed(line);
        if !comes.contains(id) {
            continue;
        }
        if closed_at.is_none() && !opens.contains(&line.register) {
            cash.loose_lines += usize::from(!line.is_void);
            continue;
        }
        if line.is_void && closed_at.is_some() {
            continue;
        }
        if let Some(register) = registers.get(&line.register) {
            places.insert(
                *id,
                KohaCashPlace {
                    branch: register.branch.clone(),
                    register: register.details.name.clone(),
                    closed_at: closed_at.map(zoned),
                    in_drawer: line.in_drawer,
                },
            );
        }
    }
    sales(
        rows(Table::AccountLines),
        (&lines, &comes),
        &mut cash,
        |line| closed(line).is_none() && opens.contains(&line.register),
    );
    let of_sales = plan.sales.sales.iter_mut().flat_map(|sale| &mut sale.lines);
    for line in plan
        .accounts
        .iter_mut()
        .flat_map(|account| &mut account.lines)
        .chain(of_sales)
    {
        line.cash = places.remove(&line.accountlines_id);
    }
    plan.cash = cash;
}

/// The cash-ups of one register, each from where the one before ended, or from the `first`
/// line it closed.
fn sessions<'a>(
    ups: &'a CashUps,
    first: impl Fn(Option<&'a str>) -> Option<&'a str>,
    logins: &BTreeMap<u64, &str>,
    zoned: impl Fn(&str) -> String,
) -> Vec<KohaCashUp> {
    let mut before: Option<&str> = None;
    ups.iter()
        .map(|(at, (amount, manager))| {
            let opened = before.or_else(|| first(Some(at)));
            before = Some(at);
            KohaCashUp {
                opened_at: zoned(opened.unwrap_or(at)),
                closed_at: zoned(at),
                closed_by: manager
                    .and_then(|manager| logins.get(&manager))
                    .map(|login| (*login).to_owned()),
                amount: *amount,
            }
        })
        .collect()
}

fn registers(rows: &[Row], cash: &mut KohaCash) -> BTreeMap<u64, KohaCashRegister> {
    let is_on = |row: &Row, column| text(row, column).is_some_and(|value| value != "0");
    let mut names: BTreeSet<(String, String)> = BTreeSet::new();
    let mut registers = BTreeMap::new();
    for row in rows {
        let read = (|| {
            let id = number(text(row, "id").as_deref())?;
            let branch = text(row, "branch")?;
            let mut name = text(row, "name")?.trim().to_owned();
            if !names.insert((branch.clone(), name.to_lowercase())) {
                name = format!("{name} ({id})");
            }
            let description = text(row, "description").unwrap_or_default();
            let float = cents(text(row, "starting_float").as_deref())
                .map_or(Money(0), |(float, _)| Money(float.0.max(0)));
            let details = RegisterDetails {
                name,
                description: description.trim().chars().take(MAX_TEXT_CHARS).collect(),
                float,
            };
            let archived = is_on(row, "archived");
            Some((
                id,
                KohaCashRegister {
                    branch,
                    details: details.checked().ok()?,
                    is_default: is_on(row, "branch_default") && !archived,
                    archived,
                    cash_ups: Vec::new(),
                    open_since: None,
                },
            ))
        })();
        match read {
            Some((id, register)) => {
                registers.insert(id, register);
            }
            None => cash.registers_left += 1,
        }
    }
    registers
}

/// The cash-ups of each register. Two in the same second close the same lines, so they are
/// one, with both amounts.
fn cash_ups(
    rows: &[Row],
    registers: &BTreeMap<u64, KohaCashRegister>,
    zone: &TimeZone,
    cash: &mut KohaCash,
) -> BTreeMap<u64, CashUps> {
    let mut ups: BTreeMap<u64, CashUps> = BTreeMap::new();
    for row in rows {
        if text(row, "code").as_deref() != Some("CASHUP") {
            continue;
        }
        let read = (|| {
            let register = number(text(row, "register_id").as_deref())?;
            registers.get(&register)?;
            let at = text(row, "timestamp")?;
            zoned_from_utc(Some(&at), zone)?;
            // Koha writes no amount only when there was nothing to add up.
            let amount = match text(row, "amount") {
                Some(amount) => cents(Some(&amount))?.0,
                None => Money(0),
            };
            Some((register, at, Money(amount.0.checked_neg()?)))
        })();
        let Some((register, at, amount)) = read else {
            cash.cash_ups_left += 1;
            continue;
        };
        let manager = number(text(row, "manager_id").as_deref());
        ups.entry(register)
            .or_default()
            .entry(at)
            .and_modify(|(sum, _)| sum.0 = sum.0.saturating_add(amount.0))
            .or_insert((amount, manager));
    }
    ups
}

/// The lines at a register that comes, by number, and the voids of the payments among them.
///
/// Koha: `Koha::Account::Line::void`, which gives the void no register
fn at_registers(
    tables: &BTreeMap<Table, Vec<Row>>,
    registers: &BTreeMap<u64, KohaCashRegister>,
) -> BTreeMap<u64, AtRegister> {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut lines: BTreeMap<u64, AtRegister> = BTreeMap::new();
    let mut voids: BTreeMap<u64, String> = BTreeMap::new();
    for row in rows(Table::AccountLines) {
        let (Some(id), Some(at)) = (
            number(text(row, "accountlines_id").as_deref()),
            text(row, "date").or_else(|| text(row, "timestamp")),
        ) else {
            continue;
        };
        let register = number(text(row, "register_id").as_deref());
        if let Some(register) = register.filter(|id| registers.contains_key(id)) {
            let in_drawer = text(row, "payment_type").is_none_or(|code| is_cash(&code));
            lines.insert(
                id,
                AtRegister {
                    register,
                    at,
                    in_drawer,
                    is_void: false,
                },
            );
        } else if text(row, "debit_type_code").as_deref() == Some(DebitType::Void.code()) {
            voids.insert(id, at);
        }
    }
    for row in rows(Table::AccountOffsets) {
        let (Some(credit), Some(debit)) = (
            number(text(row, "credit_id").as_deref()),
            number(text(row, "debit_id").as_deref()),
        ) else {
            continue;
        };
        let Some(paid) = lines.get(&credit).filter(|line| !line.is_void) else {
            continue;
        };
        let (register, in_drawer) = (paid.register, paid.in_drawer);
        if let Some(at) = voids.remove(&debit) {
            lines.insert(
                debit,
                AtRegister {
                    register,
                    at,
                    in_drawer,
                    is_void: true,
                },
            );
        }
    }
    lines
}

/// The lines of a sale to nobody that does not come (sales.md, item 24): how many, and the money of those `in_open` a drawer.
fn sales(
    rows: &[Row],
    (lines, comes): (&BTreeMap<u64, AtRegister>, &BTreeSet<u64>),
    cash: &mut KohaCash,
    in_open: impl Fn(&AtRegister) -> bool,
) {
    for row in rows {
        if text(row, "borrowernumber").is_some() {
            continue;
        }
        let Some(line) = number(text(row, "accountlines_id").as_deref())
            .filter(|id| !comes.contains(id))
            .and_then(|id| lines.get(&id))
            .filter(|line| !line.is_void)
        else {
            continue;
        };
        cash.sales += 1;
        if line.in_drawer
            && in_open(line)
            && let Some((amount, _)) = cents(text(row, "amount").as_deref())
        {
            let had = cash.sales_in_drawer.map_or(0, |had| had.0);
            cash.sales_in_drawer = Some(Money(had.saturating_sub(amount.0)));
        }
    }
}

impl KohaPlan {
    /// The writes of the registers, each of one register with at most
    /// [`CASH_UPS_PER_COMMAND`] cash-ups. The last one of a register opens its session.
    #[must_use]
    pub fn cash_batches(&self) -> Vec<KohaCashRegister> {
        let mut batches = Vec::new();
        for register in &self.cash.registers {
            let mut chunks: Vec<&[KohaCashUp]> =
                register.cash_ups.chunks(CASH_UPS_PER_COMMAND).collect();
            let last = chunks.pop().unwrap_or_default();
            let part = |cash_ups: &[KohaCashUp], open_since| KohaCashRegister {
                branch: register.branch.clone(),
                details: register.details.clone(),
                is_default: register.is_default,
                archived: register.archived,
                cash_ups: cash_ups.to_vec(),
                open_since,
            };
            batches.extend(chunks.into_iter().map(|chunk| part(chunk, None)));
            batches.push(part(last, register.open_since.clone()));
        }
        batches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseCashRegisters','1');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'X1','Fictional','CTR','ADU');
CREATE TABLE `cash_registers` (`id` int, `name` varchar(24), `description` longtext,
  `branch` varchar(10), `branch_default` tinyint(1), `starting_float` decimal(28,6),
  `archived` tinyint(1));
INSERT INTO `cash_registers` VALUES (1,'Desk','','CTR',1,20.000000,0),
  (2,'Old','','CTR',1,NULL,1),(3,'','','CTR',0,NULL,0),(4,'Quiet','','CTR',0,NULL,0);
CREATE TABLE `cash_register_actions` (`id` int, `code` varchar(24), `register_id` int,
  `manager_id` int, `amount` decimal(28,6), `timestamp` timestamp);
INSERT INTO `cash_register_actions` VALUES
  (1,'CASHUP',1,9,-10.000000,'2026-10-01 15:00:00'),
  (2,'CASHUP',1,9,-1.000000,'2026-10-01 15:00:00'),
  (3,'CASHUP',3,9,-1.000000,'2026-10-01 15:00:00'),
  (4,'CASHUP',2,9,2.500000,'2026-10-01 15:00:00'),
  (5,'CASHUP',4,9,NULL,'2026-10-01 15:00:00');
CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, `date` timestamp,
  `amount` decimal(28,6), `credit_type_code` varchar(80), `debit_type_code` varchar(80),
  `payment_type` varchar(80), `amountoutstanding` decimal(28,6), `timestamp` timestamp,
  `register_id` int);
INSERT INTO `accountlines` VALUES
  (1,1,'2026-10-01 12:00:00',-10,'PAYMENT',NULL,'CASH',0,'2026-10-01 12:00:00',1),
  (2,1,'2026-10-01 15:00:00',-1,'PAYMENT',NULL,'CARD',0,'2026-10-01 15:00:00',1),
  (3,1,'2026-10-01 15:00:01',-2,'PAYMENT',NULL,NULL,0,'2026-10-01 15:00:01',1),
  (4,1,'2026-10-01 16:00:00',2,NULL,'VOID',NULL,0,'2026-10-01 16:00:00',NULL),
  (5,1,'2026-10-01 14:00:00',10,NULL,'VOID',NULL,0,'2026-10-01 14:00:00',NULL),
  (6,1,'2026-10-01 16:00:00',-3,'PAYMENT',NULL,'CASH',0,'2026-10-01 16:00:00',2),
  (7,NULL,'2026-10-01 16:00:00',-4,'PURCHASE',NULL,'CASH',0,'2026-10-01 16:00:00',1),
  (8,NULL,'2026-10-01 16:00:00',-5,'PURCHASE',NULL,'CARD',0,'2026-10-01 16:00:00',1),
  (9,1,'2026-10-01 16:00:00',-6,'PAYMENT',NULL,'CASH',0,'2026-10-01 16:00:00',3);
CREATE TABLE `account_offsets` (`id` int, `credit_id` int, `debit_id` int, `type` varchar(16),
  `amount` decimal(26,6), `created_on` timestamp);
INSERT INTO `account_offsets` VALUES (1,3,4,'APPLY',-2,'2026-10-01 16:00:00'),
  (2,1,5,'APPLY',-10,'2026-10-01 14:00:00');
";

    fn plan(dump: &str) -> KohaPlan {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 12, 1), &zone).unwrap()
    }

    fn places(plan: &KohaPlan) -> Vec<(u64, &str, bool, bool)> {
        (plan.accounts.iter())
            .flat_map(|account| &account.lines)
            .filter_map(|line| {
                let place = line.cash.as_ref()?;
                let open = place.closed_at.is_none();
                Some((
                    line.accountlines_id,
                    place.register.as_str(),
                    open,
                    place.in_drawer,
                ))
            })
            .collect()
    }

    #[test]
    fn each_line_goes_to_the_cash_up_that_closed_it_or_to_the_open_drawer() {
        let plan = plan(DUMP);
        let read = &plan.cash;
        assert_eq!(read.registers_left, 1);
        assert_eq!(read.cash_ups_left, 1);
        let names: Vec<_> = (read.registers.iter())
            .map(|r| (r.details.name.as_str(), r.is_default, r.details.float.0))
            .collect();
        assert_eq!(
            names,
            [("Desk", true, 2000), ("Old", false, 0), ("Quiet", false, 0)]
        );
        // Two cash-ups of the same second are one; the void before it changes nothing Koha
        // wrote.
        let [up] = read.registers[0].cash_ups.as_slice() else {
            panic!("{:?}", read.registers[0]);
        };
        assert_eq!(up.amount, Money(1100));
        assert_eq!(up.opened_at, "2026-10-01T09:00:00-03:00[America/Sao_Paulo]");
        assert_eq!(up.closed_at, "2026-10-01T12:00:00-03:00[America/Sao_Paulo]");
        assert_eq!(read.registers[0].open_since.as_ref(), Some(&up.closed_at));
        assert_eq!(read.registers[1].cash_ups[0].amount, Money(-250));
        assert_eq!(read.registers[2].cash_ups[0].amount, Money(0));
        assert_eq!(
            places(&plan),
            [
                (1, "Desk", false, true),
                (2, "Desk", false, false),
                (3, "Desk", true, true),
                (4, "Desk", true, true),
            ]
        );
        // The archived register does not open, nor one with nothing since its cash-up.
        assert_eq!(read.registers[1].open_since, None);
        assert_eq!(read.registers[2].open_since, None);
        assert_eq!(read.loose_lines, 1);
        assert_eq!(read.sales, 2);
        assert_eq!(read.sales_in_drawer, Some(Money(400)));
    }

    #[test]
    fn a_library_that_stopped_using_the_registers_opens_none() {
        let plan = plan(&DUMP.replace("'UseCashRegisters','1'", "'UseCashRegisters','0'"));
        assert!(!plan.cash.used);
        assert!(plan.cash.registers.iter().all(|r| r.open_since.is_none()));
        assert_eq!(places(&plan).len(), 2);
        assert_eq!(plan.cash.loose_lines, 2);
        assert_eq!(plan.cash.sales_in_drawer, None);
    }

    #[test]
    fn many_cash_ups_are_written_in_parts_and_only_the_last_opens() {
        let mut plan = plan(DUMP);
        let up = plan.cash.registers[0].cash_ups[0].clone();
        plan.cash.registers.truncate(1);
        plan.cash.registers[0].cash_ups = vec![up; CASH_UPS_PER_COMMAND + 1];
        let parts: Vec<_> = (plan.cash_batches().iter())
            .map(|part| (part.cash_ups.len(), part.open_since.is_some()))
            .collect();
        assert_eq!(parts, [(CASH_UPS_PER_COMMAND, false), (1, true)]);
        plan.cash.registers[0].cash_ups.clear();
        assert_eq!(plan.cash_batches().len(), 1);
    }
}
