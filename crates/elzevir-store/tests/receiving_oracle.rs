// SPDX-License-Identifier: GPL-3.0-or-later
//! The proof of receiving and invoices (docs/specs/acquisitions/receiving.md, item 22)
//! against the oracle's recording (`tools/koha-parity/receiving_switch.pl`): the
//! Elzevir switches Koha's rows as they were before the first receipt, then takes the
//! same 18 steps with its own commands (receipts, shipping, adjustments, undone receipts,
//! a merge and the closing), and every line, Item, invoice, adjustment and fund total must
//! be what Koha stored after each step, apart from item 5's deviation (a merge keeps the
//! other invoice's adjustments). Koha's rows after the last step are switched too, and
//! must come as Koha left them, with verify-koha finding nothing.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "integration test: helper functions and lookups fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::baskets::BasketCommand;
use elzevir_app::budgets::{BudgetCommand, Budgets};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::currencies::CurrencyCommand;
use elzevir_app::invoice_adjustments::{AdjustmentChange, InvoiceAdjustment};
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices,
    InvoicesError,
};
use elzevir_app::items::ItemFields;
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::koha_verify;
use elzevir_app::order_line_items::{LineCopies, OrderItems};
use elzevir_app::order_lines::{LineCommand, LineId, OrderLines};
use elzevir_app::order_receipts::{LineReceipt, ReceiptPrice, ReceiptUndo};
use elzevir_app::vendors::VendorCommand;
use elzevir_domain::acquisitions::adjustment::Adjustment;
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::{FundId, FundNode};
use elzevir_domain::acquisitions::invoice::InvoiceDraft;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::acquisitions::totals::{FundValues, PriceRounding, fund_totals};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, ItemId, MatchRule, PolicyId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::{Connection, OptionalExtension};

const STEPS: &str = include_str!("data/koha-receiving-oracle.tsv");
const BEFORE: &str = include_str!("data/koha-receiving-before-oracle.sql");
const AFTER: &str = include_str!("data/koha-receiving-after-oracle.sql");

/// The day of every receipt, as the recording gives it.
const RECEIVED: Date = date(2027, 2, 10);
/// The day the invoices are closed; Koha closed them on the day of the recording, which
/// the recording names "today".
const TODAY: Date = date(2027, 2, 11);

/// Koha's rows after each step: kind, then the rows without the step number, in order.
type Recorded = BTreeMap<u32, BTreeMap<&'static str, Vec<String>>>;

fn recorded() -> Recorded {
    let mut steps = Recorded::new();
    for line in STEPS.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let kind = match fields[0] {
            "line" => "line",
            "item" => "item",
            "invoice" => "invoice",
            "adjustment" => "adjustment",
            "fund" => "fund",
            _ => continue,
        };
        let step: u32 = fields[1].parse().unwrap();
        steps
            .entry(step)
            .or_default()
            .entry(kind)
            .or_default()
            .push(fields[2..].join("\t"));
    }
    steps
}

/// The names the recording gives Koha's numbers, from a dump's last line: kind, then
/// Koha number to name.
fn names(dump: &str) -> BTreeMap<String, BTreeMap<u64, String>> {
    let line = dump
        .lines()
        .find(|line| line.starts_with("-- names"))
        .unwrap();
    let mut names: BTreeMap<String, BTreeMap<u64, String>> = BTreeMap::new();
    for entry in line.split('\t').skip(1) {
        let (kind, rest) = entry.split_once(':').unwrap();
        let (number, name) = rest.split_once('=').unwrap();
        names
            .entry(kind.to_owned())
            .or_default()
            .insert(number.parse().unwrap(), name.to_owned());
    }
    names
}

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

/// Millionths as Koha prints a `decimal(28,6)`.
fn decimal(millionths: i128) -> String {
    let sign = if millionths < 0 { "-" } else { "" };
    let whole = millionths.abs();
    format!("{sign}{}.{:06}", whole / 1_000_000, whole % 1_000_000)
}

/// Cents as Koha prints a `decimal(8,2)`.
fn cents(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// A tax rate in ten-thousandths as Koha prints a `decimal(6,4)`.
fn rate_text(ten_thousandths: i64) -> String {
    format!(
        "{}.{:04}",
        ten_thousandths / 10_000,
        ten_thousandths % 10_000
    )
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: Connection,
    /// Local ids to the recording's names, by kind.
    named: BTreeMap<&'static str, BTreeMap<i64, String>>,
}

impl Library {
    fn submit(&self, command: WriteCommand) -> WriteOutput {
        self.store.submit(command).unwrap().wait().unwrap()
    }

    fn invoices(&self, command: InvoiceCommand) -> Result<InvoiceOutput, InvoicesError> {
        match self
            .store
            .submit(WriteCommand::Invoices(command))
            .unwrap()
            .wait()
        {
            Ok(WriteOutput::Invoices(output)) => Ok(output),
            Ok(other) => panic!("expected an invoice output, got {other:?}"),
            Err(CommandFailed::Rejected(WriteRefusal::Invoices(refusal))) => {
                Err(InvoicesError::Refused(refusal))
            }
            Err(failure) => panic!("the writer failed: {failure:?}"),
        }
    }

    fn id(&self, kind: &'static str, name: &str) -> i64 {
        *self.named[kind]
            .iter()
            .find(|(_, found)| *found == name)
            .unwrap_or_else(|| panic!("no {kind} {name}"))
            .0
    }

    fn name(&self, kind: &'static str, id: Option<i64>) -> String {
        id.map_or_else(
            || "-".to_owned(),
            |id| {
                self.named
                    .get(kind)
                    .and_then(|named| named.get(&id))
                    .cloned()
                    .unwrap_or_else(|| format!("?{id}"))
            },
        )
    }

    fn version(&self, table: &str, id: i64) -> i64 {
        // The table name is one of this file's constants.
        self.db
            .query_row(
                &format!("SELECT row_version FROM {table} WHERE id = ?1"),
                [id],
                |row| row.get(0),
            )
            .unwrap()
    }
}

/// Switches `dump` as `migrate-koha` does, after what the earlier steps of the switch
/// leave: a branch and a policy, the records of the lines and the Items Koha made on
/// ordering, as the catalog's switch brings them.
fn switched(dump: &str, items: &[&str]) -> (Library, KohaPlan) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(&path).unwrap();
    let koha = plan(dump.as_bytes(), date(2027, 2, 1), &TimeZone::UTC).unwrap();
    let names = names(dump);
    let local = seed(&db, dump, &names, items);
    let library = Library {
        _dir: dir,
        store,
        db,
        named: local,
    };
    let names_of = |kind: &str| names.get(kind).cloned().unwrap_or_default();
    // Neither Koha currency has an ISO code: `migrate-koha --currency` names them.
    let currencies = BTreeMap::from([
        ("FICT".to_owned(), CurrencyCode::parse("USD").unwrap()),
        ("REAL".to_owned(), CurrencyCode::parse("BRL").unwrap()),
    ]);
    library.submit(WriteCommand::Currencies(CurrencyCommand::MigrateKoha(
        Box::new(koha.currencies_batch(&currencies).0),
    )));
    for vendor in koha.vendors_batch().0.vendors {
        library.submit(WriteCommand::Vendors(VendorCommand::MigrateKoha(Box::new(
            vendor,
        ))));
    }
    for budget in koha.budgets_batch().0.budgets {
        library.submit(WriteCommand::Budgets(BudgetCommand::MigrateKoha(Box::new(
            budget,
        ))));
    }
    library.submit(WriteCommand::Baskets(BasketCommand::MigrateKoha(Box::new(
        koha.baskets_batch().0,
    ))));
    library.submit(WriteCommand::OrderLines(LineCommand::MigrateKoha(
        koha.order_lines_batch().0,
    )));
    let batch = koha.invoices_batch().0;
    library
        .invoices(InvoiceCommand::MigrateKohaReasons(batch.reasons))
        .unwrap();
    for invoice in batch.invoices {
        library
            .invoices(InvoiceCommand::MigrateKoha(Box::new(invoice)))
            .unwrap();
    }
    library
        .invoices(InvoiceCommand::MigrateKohaReceipts(koha.receipts_batch().0))
        .unwrap();
    let mut library = library;
    for (kind, key) in [
        ("fund", 14),
        ("vendor", 15),
        ("line", 28),
        ("invoice", 29),
        ("adjustment", 30),
    ] {
        let koha = names_of(kind);
        let mut statement = library
            .db
            .prepare("SELECT koha_key, local_id FROM koha_keys WHERE kind = ?1")
            .unwrap();
        let found: Vec<(String, i64)> = statement
            .query_map([key], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        drop(statement);
        for (koha_key, local) in found {
            if let Some(name) = koha.get(&koha_key.parse::<u64>().unwrap()) {
                library
                    .named
                    .entry(kind)
                    .or_default()
                    .insert(local, name.clone());
            }
        }
    }
    (library, koha)
}

/// The branch, policy, records and Items the earlier steps of the switch leave; the
/// Items in `items` are named as the recording names them.
fn seed(
    db: &Connection,
    dump: &str,
    names: &BTreeMap<String, BTreeMap<u64, String>>,
    items: &[&str],
) -> BTreeMap<&'static str, BTreeMap<i64, String>> {
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Fictícia');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');",
    )
    .unwrap();
    let biblios: Vec<u64> = plan_biblios(dump);
    for (at, biblio) in biblios.iter().enumerate() {
        let id = i64::try_from(at).unwrap() + 1;
        db.execute(
            "INSERT INTO works (id, title) VALUES (?1, 'Livro fictício')",
            [id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO instances (id, work_id, title) VALUES (?1, ?1, 'Livro fictício')",
            [id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, ?3)",
            rusqlite::params![MatchRule::KohaBiblionumber.code(), biblio.to_string(), id],
        )
        .unwrap();
    }
    let mut local: BTreeMap<&'static str, BTreeMap<i64, String>> = BTreeMap::new();
    for (koha, name) in &names["item"] {
        if !items.contains(&name.as_str()) {
            continue;
        }
        // The Item's record is its line's: the line's name before the dash.
        let line = name.split('-').next().unwrap();
        let instance = instance_of_line(dump, names, line, &biblios);
        db.execute(
            "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, not_for_loan)
             VALUES (?1, 1, 1, 1, 0)",
            [instance],
        )
        .unwrap();
        let id = db.last_insert_rowid();
        db.execute(
            "INSERT INTO item_origins (origin, system, external_id, item_id)
             VALUES ('dump', 'koha.itemnumber', ?1, ?2)",
            rusqlite::params![koha.to_string(), id],
        )
        .unwrap();
        local.entry("item").or_default().insert(id, name.clone());
    }
    local
}

/// The records the dump's lines name, in the order of the lines.
fn plan_biblios(dump: &str) -> Vec<u64> {
    let mut biblios: Vec<u64> = Vec::new();
    for (_, biblio) in order_rows(dump) {
        if !biblios.contains(&biblio) {
            biblios.push(biblio);
        }
    }
    biblios
}

/// Each `aqorders` row of `dump`: Koha's line number and record.
fn order_rows(dump: &str) -> Vec<(u64, u64)> {
    let insert = dump
        .lines()
        .find(|line| line.starts_with("INSERT INTO `aqorders` VALUES"))
        .unwrap();
    insert
        .trim_start_matches("INSERT INTO `aqorders` VALUES (")
        .split("),(")
        .map(|row| {
            let mut fields = row.split(',');
            (
                fields.next().unwrap().parse().unwrap(),
                fields.next().unwrap().parse().unwrap(),
            )
        })
        .collect()
}

/// The local record of line `line`.
fn instance_of_line(
    dump: &str,
    names: &BTreeMap<String, BTreeMap<u64, String>>,
    line: &str,
    biblios: &[u64],
) -> i64 {
    let koha = names["line"]
        .iter()
        .find(|(_, name)| *name == line)
        .unwrap()
        .0;
    let biblio = order_rows(dump)
        .into_iter()
        .find(|row| row.0 == *koha)
        .unwrap()
        .1;
    i64::try_from(biblios.iter().position(|found| *found == biblio).unwrap()).unwrap() + 1
}

/// The Elzevir's rows, in the shape of the recording.
impl Library {
    fn lines(&self) -> Vec<String> {
        let mut statement = self
            .db
            .prepare(
                "SELECT l.id, r.parent_id, l.fund_id, r.invoice_id, l.quantity, l.received,
                     l.status, r.received_on, l.replacement, l.unit, l.unit_tax_included,
                     l.unit_tax_excluded, l.estimated_tax_included, l.estimated_tax_excluded,
                     l.tax_rate, l.tax_value, r.tax_rate, r.tax_value, r.invoice_price,
                     r.invoice_currency
                 FROM order_lines l LEFT JOIN order_line_receipts r ON r.line_id = l.id
                 ORDER BY l.id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                let money = |at: usize| -> rusqlite::Result<String> {
                    Ok(row
                        .get::<_, Option<i64>>(at)?
                        .map_or_else(|| "-".to_owned(), |value| decimal(value.into())))
                };
                let rate = |at: usize| -> rusqlite::Result<String> {
                    Ok(row
                        .get::<_, Option<i64>>(at)?
                        .map_or_else(|| "-".to_owned(), rate_text))
                };
                let price: Option<i64> = row.get(18)?;
                let currency = match (price, row.get::<_, Option<String>>(19)?.as_deref()) {
                    (None, _) => "-".to_owned(),
                    (Some(_), Some("USD")) => "FICT".to_owned(),
                    (Some(_), _) => "active".to_owned(),
                };
                Ok([
                    self.name("line", Some(row.get(0)?)),
                    self.name("line", row.get(1)?),
                    self.name("fund", Some(row.get(2)?)),
                    self.name("invoice", row.get(3)?),
                    row.get::<_, i64>(4)?.to_string(),
                    row.get::<_, i64>(5)?.to_string(),
                    row.get(6)?,
                    row.get::<_, Option<String>>(7)?
                        .unwrap_or_else(|| "-".to_owned()),
                    money(8)?,
                    money(9)?,
                    money(10)?,
                    money(11)?,
                    money(12)?,
                    money(13)?,
                    rate(14)?,
                    money(15)?,
                    rate(16)?,
                    money(17)?,
                    money(18)?,
                    currency,
                ]
                .join("\t"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn items(&self) -> Vec<String> {
        let mut statement = self
            .db
            .prepare(
                "SELECT i.id, o.line_id, i.not_for_loan, i.price_cents,
                     i.replacement_price_cents, i.acquired_on, i.last_seen
                 FROM items i JOIN order_line_items o ON o.item_id = i.id ORDER BY i.id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                let money = |at: usize| -> rusqlite::Result<String> {
                    Ok(row
                        .get::<_, Option<i64>>(at)?
                        .map_or_else(|| "-".to_owned(), cents))
                };
                let day = |at: usize| -> rusqlite::Result<String> {
                    Ok(row
                        .get::<_, Option<String>>(at)?
                        .map_or_else(|| "-".to_owned(), |day| day[..10].to_owned()))
                };
                Ok([
                    self.name("item", Some(row.get(0)?)),
                    self.name("line", Some(row.get(1)?)),
                    row.get::<_, i64>(2)?.to_string(),
                    money(3)?,
                    money(4)?,
                    day(5)?,
                    day(6)?,
                ]
                .join("\t"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn invoice_rows(&self) -> Vec<String> {
        let mut statement = self
            .db
            .prepare(
                "SELECT id, vendor_id, shipping, shipping_fund_id, closed_on FROM invoices
                 ORDER BY id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                let closed: Option<String> = row.get(4)?;
                Ok([
                    self.name("invoice", Some(row.get(0)?)),
                    self.name("vendor", Some(row.get(1)?)),
                    row.get::<_, Option<i64>>(2)?
                        .map_or_else(|| "-".to_owned(), |value| decimal(value.into())),
                    self.name("fund", row.get(3)?),
                    match closed {
                        None => "-".to_owned(),
                        Some(day) if day == TODAY.to_string() => "today".to_owned(),
                        Some(day) => day,
                    },
                ]
                .join("\t"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn adjustments(&self) -> Vec<String> {
        let mut statement = self
            .db
            .prepare(
                "SELECT id, invoice_id, amount, encumber_while_open, fund_id, reason
                 FROM invoice_adjustments ORDER BY id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                Ok([
                    self.name("adjustment", Some(row.get(0)?)),
                    self.name("invoice", Some(row.get(1)?)),
                    decimal(row.get::<_, i64>(2)?.into()),
                    row.get::<_, i64>(3)?.to_string(),
                    self.name("fund", row.get(4)?),
                    // Koha keeps the reason's code, the Elzevir its name.
                    row.get::<_, Option<String>>(5)?
                        .map_or_else(|| "-".to_owned(), |_| "FICT-FRETE".to_owned()),
                ]
                .join("\t"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn funds(&self) -> Vec<String> {
        let budget: i64 = self
            .db
            .query_row("SELECT id FROM budgets", [], |row| row.get(0))
            .unwrap();
        let budget = BudgetId(budget);
        let funds = self.store.funds(budget).unwrap();
        let nodes: Vec<FundNode> = funds
            .iter()
            .map(|fund| FundNode {
                id: fund.id,
                parent: fund.draft.fund.parent,
                allocated: fund.draft.fund.allocated,
            })
            .collect();
        let lines: Vec<_> = self
            .store
            .budget_lines(budget)
            .unwrap()
            .into_iter()
            .map(|line| line.cost)
            .collect();
        let invoices: Vec<_> = self
            .store
            .budget_invoices(budget)
            .unwrap()
            .into_iter()
            .map(|invoice| invoice.cost)
            .collect();
        let mut rows = Vec::new();
        for include_tax in [false, true] {
            let totals = fund_totals(
                &nodes,
                &lines,
                &invoices,
                FundValues {
                    include_tax,
                    rounding: PriceRounding::Exact,
                },
            );
            for code in ["A", "A1", "B"] {
                let found = &totals[&FundId(self.id("fund", code))];
                rows.push(
                    [
                        code.to_owned(),
                        u8::from(include_tax).to_string(),
                        decimal(found.own.ordered.millionths()),
                        decimal(found.own.spent.millionths()),
                        decimal(found.subtree.ordered.millionths()),
                        decimal(found.subtree.spent.millionths()),
                    ]
                    .join("\t"),
                );
            }
        }
        rows
    }

    /// Every row of the Elzevir after a step, by kind, in the recording's order.
    fn rows(&self) -> BTreeMap<&'static str, Vec<String>> {
        BTreeMap::from([
            ("line", self.lines()),
            ("item", self.items()),
            ("invoice", self.invoice_rows()),
            ("adjustment", self.adjustments()),
            ("fund", self.funds()),
        ])
    }
}

/// Koha's rows of a step in the Elzevir's shape: the Items without their vendor and the
/// day of their replacement price, which the Elzevir does not keep, and with the day
/// last seen as a day; the days Koha gave the Items it made on ordering (the day of the
/// recording) are those the catalog's switch brings, so they are not compared.
fn expected(koha: &BTreeMap<&'static str, Vec<String>>) -> BTreeMap<&'static str, Vec<String>> {
    let mut rows = koha.clone();
    rows.entry("adjustment").or_default();
    if let Some(items) = rows.get_mut("item") {
        for item in items.iter_mut() {
            let fields: Vec<&str> = item.split('\t').collect();
            let day = |text: &str| text.get(..10).unwrap_or(text).to_owned();
            *item = [
                fields[0].to_owned(),
                fields[1].to_owned(),
                fields[3].to_owned(),
                fields[4].to_owned(),
                fields[5].to_owned(),
                day(fields[6]),
                day(fields[7]),
            ]
            .join("\t");
        }
    }
    rows
}

/// The Elzevir's rows with the days of the Items made on ordering, before any receipt,
/// read as "today" where Koha has it.
fn unseeded(
    mut found: BTreeMap<&'static str, Vec<String>>,
    wanted: &BTreeMap<&'static str, Vec<String>>,
) -> BTreeMap<&'static str, Vec<String>> {
    if let (Some(items), Some(koha)) = (found.get_mut("item"), wanted.get("item")) {
        for (item, koha) in items.iter_mut().zip(koha) {
            let mut fields: Vec<String> = item.split('\t').map(str::to_owned).collect();
            for (at, koha) in koha.split('\t').enumerate() {
                if koha == "today" {
                    "today".clone_into(&mut fields[at]);
                }
            }
            *item = fields.join("\t");
        }
    }
    found
}

/// Item 5's deviation after the merge (step 17 on): the Elzevir keeps J5, moved to I1,
/// and its 1.50 still counts for fund B, as ordered while I1 is open and as spent once it
/// is closed.
fn merged(
    mut rows: BTreeMap<&'static str, Vec<String>>,
    closed: bool,
) -> BTreeMap<&'static str, Vec<String>> {
    rows.entry("adjustment")
        .or_default()
        .push("J5\tI1\t1.500000\t1\tB\t-".to_owned());
    for fund in rows.get_mut("fund").unwrap() {
        let mut fields: Vec<String> = fund.split('\t').map(str::to_owned).collect();
        if fields[0] == "B" {
            for at in if closed { [3, 5] } else { [2, 4] } {
                let value = amount(&fields[at]).millionths() + 1_500_000;
                fields[at] = decimal(value.into());
            }
            *fund = fields.join("\t");
        }
    }
    rows
}

fn copies() -> LineCopies {
    LineCopies {
        fields: ItemFields {
            barcode: None,
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            copy_number: None,
            price: None,
        },
        auto_barcode: AutoBarcode::Off,
        acquired_on: RECEIVED,
    }
}

/// A receipt of the recording: line, invoice, copies, the price typed ("invoice:20" for
/// an invoice price in the foreign currency), the tax rate on receiving in ten-thousandths,
/// the fund, the Items received.
struct Receipt {
    line: &'static str,
    invoice: &'static str,
    copies: u16,
    price: &'static str,
    tax: i64,
    fund: &'static str,
    items: &'static [&'static str],
}

impl Library {
    fn receive(&mut self, receipt: &Receipt) {
        let line = self.id("line", receipt.line);
        let invoice = self.id("invoice", receipt.invoice);
        let (replacement, made): (i64, Option<String>) = self
            .db
            .query_row(
                "SELECT l.replacement, b.items_made FROM order_lines l
                 JOIN baskets b ON b.id = l.basket_id WHERE l.id = ?1",
                [line],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let on_receiving = made.as_deref() == Some("receiving");
        let price = match receipt.price.strip_prefix("invoice:") {
            Some(foreign) => ReceiptPrice::Foreign {
                amount: amount(foreign),
                currency: CurrencyCode::parse("USD").unwrap(),
            },
            None => ReceiptPrice::Local(amount(receipt.price)),
        };
        let items = receipt
            .items
            .iter()
            .filter(|_| !on_receiving)
            .map(|name| ItemId(self.id("item", name)))
            .collect();
        let output = self
            .invoices(InvoiceCommand::Receive(Box::new(LineReceipt {
                branches: None,
                line: LineId(line),
                line_version: self.version("order_lines", line),
                invoice: InvoiceId(invoice),
                invoice_version: self.version("invoices", invoice),
                copies: receipt.copies,
                received_on: RECEIVED,
                today: None,
                early: false,
                fund: FundId(self.id("fund", receipt.fund)),
                price,
                tax_rate: TaxRate::from_ten_thousandths(receipt.tax).unwrap(),
                replacement: Amount::from_millionths(replacement).unwrap(),
                note: String::new(),
                rounding: PriceRounding::Exact,
                items,
                item_status: ItemStatusChange::Unchanged,
                made: OrderItems::Checked {
                    library: ItemsMade::Ordering,
                    copies: on_receiving.then(copies),
                },
                suggestion: None,
            })))
            .unwrap();
        let InvoiceOutput::Received(received) = output else {
            panic!("expected a receipt, got {output:?}")
        };
        let kept = received.split.map_or(line, |split| split.0);
        if let Some(split) = received.split {
            let splits = self.named["line"]
                .values()
                .filter(|name| name.starts_with(&format!("{}.", receipt.line)))
                .count();
            self.named
                .get_mut("line")
                .unwrap()
                .insert(split.0, format!("{}.{}", receipt.line, splits + 1));
        }
        if on_receiving {
            let made: Vec<i64> = self
                .db
                .prepare("SELECT item_id FROM order_line_items WHERE line_id = ?1 ORDER BY item_id")
                .unwrap()
                .query_map([kept], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            for (id, name) in made.into_iter().zip(receipt.items) {
                self.named
                    .entry("item")
                    .or_default()
                    .insert(id, (*name).to_owned());
            }
        }
    }

    fn undo(&self, name: &str) -> Result<InvoiceOutput, InvoicesError> {
        let line = self.id("line", name);
        self.invoices(InvoiceCommand::UndoReceipt(ReceiptUndo {
            line: LineId(line),
            line_version: self.version("order_lines", line),
            library: ItemsMade::Ordering,
            item_status: ItemStatusChange::Unchanged,
            rounding: PriceRounding::Exact,
        }))
    }

    fn stored_invoice(&self, name: &str) -> (InvoiceId, i64, InvoiceHeader) {
        let id = InvoiceId(self.id("invoice", name));
        let stored = self.store.invoice(id).unwrap().unwrap();
        (
            id,
            stored.row_version,
            InvoiceHeader {
                invoice: InvoiceDraft {
                    number: stored.invoice.number,
                    shipped_on: stored.invoice.shipped_on,
                    billed_on: stored.invoice.billed_on,
                    shipping: stored.invoice.shipping,
                },
                shipping_fund: stored.shipping_fund,
            },
        )
    }

    fn ship(&self, name: &str, shipping: &str, fund: &str) {
        let (id, row_version, mut header) = self.stored_invoice(name);
        header.invoice.shipping = Some(amount(shipping));
        header.shipping_fund = Some(FundId(self.id("fund", fund)));
        self.invoices(InvoiceCommand::Edit {
            id,
            row_version,
            header,
        })
        .unwrap();
    }

    fn adjust(
        &mut self,
        name: &str,
        invoice: &str,
        value: &str,
        encumber: bool,
        fund: Option<&str>,
        reason: bool,
    ) {
        let reason = reason.then(|| {
            self.db
                .query_row("SELECT name FROM adjustment_reasons", [], |row| row.get(0))
                .unwrap()
        });
        let output = self
            .invoices(InvoiceCommand::Adjustment(AdjustmentChange::Add {
                send: None,
                invoice: InvoiceId(self.id("invoice", invoice)),
                adjustment: InvoiceAdjustment {
                    adjustment: Adjustment {
                        amount: value.strip_prefix('-').map_or_else(
                            || amount(value).millionths(),
                            |credit| -amount(credit).millionths(),
                        ),
                        reason,
                        note: format!("Ajuste fictício {name}"),
                        encumber_while_open: encumber,
                    },
                    fund: fund.map(|fund| FundId(self.id("fund", fund))),
                },
            }))
            .unwrap();
        let InvoiceOutput::AdjustmentSaved { id, .. } = output else {
            panic!("expected an adjustment, got {output:?}")
        };
        self.named
            .entry("adjustment")
            .or_default()
            .insert(id.0, name.to_owned());
    }

    fn close(&self, name: &str) {
        let (id, row_version, _) = self.stored_invoice(name);
        self.invoices(InvoiceCommand::Close {
            id,
            row_version,
            today: TODAY,
        })
        .unwrap();
    }
}

const RECEIPTS: [(u32, Receipt); 9] = [
    (
        1,
        Receipt {
            line: "L1",
            invoice: "I1",
            copies: 2,
            price: "29.99",
            tax: 1_200,
            fund: "A",
            items: &["L1-1", "L1-2"],
        },
    ),
    (
        2,
        Receipt {
            line: "L2",
            invoice: "I1",
            copies: 2,
            price: "29.99",
            tax: 1_200,
            fund: "A1",
            items: &["L2-1", "L2-2"],
        },
    ),
    (
        3,
        Receipt {
            line: "L2",
            invoice: "I1",
            copies: 3,
            price: "31.07",
            tax: 500,
            fund: "B",
            items: &["L2-3", "L2-4", "L2-5"],
        },
    ),
    (
        4,
        Receipt {
            line: "L3",
            invoice: "I1",
            copies: 2,
            price: "30.01",
            tax: 2_000,
            fund: "A",
            items: &["L3-1", "L3-2"],
        },
    ),
    (
        5,
        Receipt {
            line: "L4",
            invoice: "I1",
            copies: 1,
            price: "invoice:20",
            tax: 1_200,
            fund: "A",
            items: &["L4-1"],
        },
    ),
    (
        6,
        Receipt {
            line: "L5",
            invoice: "I1",
            copies: 2,
            price: "23.95",
            tax: 1_234,
            fund: "B",
            items: &[],
        },
    ),
    (
        7,
        Receipt {
            line: "L5",
            invoice: "I1",
            copies: 1,
            price: "24.99",
            tax: 1_234,
            fund: "A",
            items: &[],
        },
    ),
    (
        8,
        Receipt {
            line: "L6",
            invoice: "I3",
            copies: 4,
            price: "87.09",
            tax: 500,
            fund: "B",
            items: &[],
        },
    ),
    (
        9,
        Receipt {
            line: "L7",
            invoice: "I2",
            copies: 1,
            price: "0.62",
            tax: 1_200,
            fund: "A",
            items: &["L7-1"],
        },
    ),
];

fn check(library: &Library, koha: &Recorded, step: u32) {
    let wanted = expected(&koha[&step]);
    let wanted = match step {
        17 => merged(wanted, false),
        18 => merged(wanted, true),
        _ => wanted,
    };
    let found = unseeded(library.rows(), &wanted);
    let differing: Vec<_> = wanted
        .iter()
        .filter(|(kind, rows)| found.get(*kind) != Some(rows))
        .map(|(kind, rows)| format!("{kind}\nElzevir {:#?}\nKoha {rows:#?}", found.get(kind)))
        .collect();
    assert!(differing.is_empty(), "after step {step}: {differing:#?}");
}

#[test]
fn the_elzevir_receives_and_invoices_as_koha_did_on_the_oracle() {
    let koha = recorded();
    assert_eq!(koha.len(), 19);
    let ordering = [
        "L1-1", "L1-2", "L2-1", "L2-2", "L2-3", "L2-4", "L2-5", "L7-1",
    ];
    let (mut library, _) = switched(BEFORE, &ordering);
    check(&library, &koha, 0);
    for (step, receipt) in &RECEIPTS {
        library.receive(receipt);
        check(&library, &koha, *step);
    }
    library.ship("I1", "10.00", "A");
    check(&library, &koha, 10);
    library.adjust("J1", "I1", "5.00", true, Some("A"), true);
    library.adjust("J2", "I1", "3.00", false, Some("B"), false);
    library.adjust("J3", "I1", "-2.00", true, Some("A1"), false);
    library.adjust("J4", "I1", "4.00", true, None, false);
    library.adjust("J5", "I2", "1.50", true, Some("B"), false);
    check(&library, &koha, 11);
    library.ship("I3", "7.50", "B");
    check(&library, &koha, 12);
    library.undo("L1").unwrap();
    check(&library, &koha, 13);
    // Koha refuses to undo a split line whose parent was received in full.
    let parent = LineId(library.id("line", "L2"));
    assert!(matches!(
        library.undo("L2.1"),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::ParentReceived(found))) if found == parent
    ));
    check(&library, &koha, 14);
    library.undo("L3.1").unwrap();
    library
        .named
        .get_mut("line")
        .unwrap()
        .retain(|_, name| name != "L3.1");
    check(&library, &koha, 15);
    library.undo("L5.2").unwrap();
    check(&library, &koha, 16);
    let (id, row_version, header) = library.stored_invoice("I1");
    let (other, other_version, _) = library.stored_invoice("I2");
    library
        .invoices(InvoiceCommand::Merge {
            id,
            row_version,
            header,
            others: vec![(other, other_version)],
        })
        .unwrap();
    check(&library, &koha, 17);
    library.close("I1");
    library.close("I3");
    check(&library, &koha, 18);
}

#[test]
fn koha_rows_after_the_last_step_come_as_koha_left_them() {
    let koha = recorded();
    let kept = [
        "L1-1", "L1-2", "L2-1", "L2-2", "L2-3", "L2-4", "L2-5", "L7-1", "L4-1",
    ];
    let (library, plan) = switched(AFTER, &kept);
    // Koha closed the invoices on the day of the recording, which comes as it is.
    let closed: Option<String> = library
        .db
        .query_row("SELECT closed_on FROM invoices LIMIT 1", [], |row| {
            row.get(0)
        })
        .optional()
        .unwrap()
        .flatten();
    let wanted = expected(&koha[&18]);
    let mut found = unseeded(library.rows(), &wanted);
    if let Some(closed) = closed {
        for invoice in found.get_mut("invoice").unwrap() {
            *invoice = invoice.replace(&closed, "today");
        }
    }
    // The Items are the catalog's; their links to the lines are the switch's.
    let link = |rows: &[String]| -> Vec<String> {
        rows.iter()
            .map(|row| row.split('\t').take(2).collect::<Vec<_>>().join("\t"))
            .collect()
    };
    let differing: Vec<_> = wanted
        .iter()
        .filter(|(kind, rows)| {
            if **kind == "item" {
                link(&found[*kind]) != link(rows)
            } else {
                found.get(*kind) != Some(rows)
            }
        })
        .map(|(kind, rows)| format!("{kind}\nElzevir {:#?}\nKoha {rows:#?}", found.get(kind)))
        .collect();
    assert!(differing.is_empty(), "{differing:#?}");
    let footprint = library.store.koha_footprint().unwrap();
    for check in [
        koha_verify::baskets(&plan, &footprint),
        koha_verify::order_lines(&plan, &footprint),
        koha_verify::invoices(&plan, &footprint),
        koha_verify::adjustments(&plan, &footprint),
        koha_verify::receipts(&plan, &footprint),
    ] {
        assert!(check.unexplained.is_empty(), "{check:?}");
    }
    fund_amounts_are_koha_s(&plan, &footprint, &koha[&18]["fund"]);
}

/// koha-verification.md, item 30: the dump's rows summed as `GetBudgetHierarchy` does give
/// the figures Koha's functions gave after the last step, and the Elzevir's equal them,
/// with tax and without, exact and to the cent.
fn fund_amounts_are_koha_s(
    plan: &KohaPlan,
    footprint: &koha_verify::Footprint,
    recorded: &[String],
) {
    let fund_names = &names(AFTER)["fund"];
    let mut figures = Vec::new();
    for include_tax in [false, true] {
        let values = FundValues {
            include_tax,
            rounding: PriceRounding::Exact,
        };
        let by_number = koha_verify::koha_fund_figures(plan, values);
        for code in ["A", "A1", "B"] {
            let (_, found) = by_number
                .iter()
                .find(|(number, _)| fund_names[*number] == code)
                .unwrap();
            figures.push(
                [
                    code.to_owned(),
                    u8::from(include_tax).to_string(),
                    decimal(found.ordered),
                    decimal(found.spent),
                    decimal(found.total_ordered),
                    decimal(found.total_spent),
                ]
                .join("\t"),
            );
        }
        for rounding in [PriceRounding::Exact, PriceRounding::NearestCent] {
            let values = FundValues {
                include_tax,
                rounding,
            };
            let check = koha_verify::fund_amounts(plan, footprint, values, values);
            assert_eq!(check.arrived, plan.funds.len());
            assert!(check.unexplained.is_empty(), "{check:?}");
        }
    }
    assert_eq!(figures, recorded);
    // The Elzevir summing with other settings than Koha's is a difference, with both
    // amounts.
    let koha_values = FundValues {
        include_tax: true,
        rounding: PriceRounding::Exact,
    };
    let other = FundValues {
        include_tax: false,
        ..koha_values
    };
    let check = koha_verify::fund_amounts(plan, footprint, koha_values, other);
    let a1 = fund_names
        .iter()
        .find(|(_, name)| *name == "A1")
        .map(|(number, _)| number.to_string())
        .unwrap();
    assert!(check.unexplained.contains(&(
        a1,
        koha_verify::Unexplained::Amount("spent", 65_177_600, 57_980_000)
    )));
}
