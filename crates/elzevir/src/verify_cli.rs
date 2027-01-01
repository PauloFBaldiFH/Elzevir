// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir verify-koha`: the dump compared with what the Elzevir holds from it, by Koha's
//! numbers (docs/specs/migration/koha-verification.md).

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::Args;
use elzevir_app::circulation_settings::CirculationSettingsStore;
use elzevir_app::import::koha_sql::{DumpError, DumpProblem, read_database_catalog};
use elzevir_app::koha_migration::plan_with;
use elzevir_app::koha_prefs::read_preferences;
use elzevir_app::koha_verify::{
    Cause, OrderCause, OrderPart, SerialCause, SerialPart, Table, TableCheck, Unexplained,
    currencies, fund_amounts, koha_fund_values, verify,
};
use elzevir_domain::acquisitions::totals::FundValues;

use crate::koha_migration_cli::{circulation_leftover, leftover, open};
use crate::open_store;

/// `elzevir verify-koha`.
#[derive(Args)]
pub(crate) struct VerifyKohaArgs {
    /// Institution data directory that received the switch.
    #[arg(long)]
    data_dir: PathBuf,
    /// The dump the switch read (`.sql` or `.sql.gz`).
    dump: PathBuf,
    /// The `--currency NAME=CODE` the switch was given
    /// (docs/specs/acquisitions/budgets.md, item 7).
    #[arg(long = "currency", value_name = "NAME=CODE")]
    currencies: Vec<String>,
}

/// Prints the comparison and fails when a difference has no cause (items 1 to 3).
pub(crate) fn run(args: &VerifyKohaArgs) -> Result<(), String> {
    let currency_names = crate::koha_currencies_cli::names(&args.currencies)?;
    let data = open_store(&args.data_dir)?;
    let loaded = crate::config::load(&args.data_dir)?;
    let zone = loaded.time_zone;
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
    let dumped = |e: DumpError| format!("{}: {e}", args.dump.display());
    let plan = plan_with(open(&args.dump)?, today, &zone, &loaded.numbers).map_err(dumped)?;
    let dump = read_database_catalog(open(&args.dump)?).map_err(dumped)?;
    let authority_notice = crate::switch_cli::authority_notice(dump.authorities.len());
    let catalog = dump.koha_records();
    drop(dump);
    let found = data.store.koha_footprint().map_err(|e| e.to_string())?;
    let mut checks = verify(&plan, &catalog, &found);
    checks.push(currencies(&plan, &currency_names, &found));
    // Koha's figures with the dump's settings, the Elzevir's with its own (item 30). A
    // dump without preferences sums as Koha does by default.
    let koha_values = match read_preferences(open(&args.dump)?) {
        Ok(preferences) => koha_fund_values(&preferences),
        Err(DumpError {
            problem: DumpProblem::MissingPreferences,
            ..
        }) => FundValues::default(),
        Err(error) => return Err(dumped(error)),
    };
    let own_values = CirculationSettingsStore::policies_in_force(&data.store)
        .map_err(|e| e.to_string())?
        .technical
        .fund_values();
    checks.push(fund_amounts(&plan, &found, koha_values, own_values));
    print!("{}", report(&checks));
    if let Some(notice) = authority_notice {
        print!("{notice}");
    }
    let unexplained: usize = checks.iter().map(|check| check.unexplained.len()).sum();
    if unexplained == 0 {
        Ok(())
    } else {
        Err(format!("{unexplained} differences without a cause"))
    }
}

const fn names(table: Table) -> (&'static str, &'static str) {
    match table {
        Table::Branches => ("branches", "branchcode"),
        Table::Categories => ("patron categories", "categorycode"),
        Table::Patrons => ("patrons", "borrowernumber"),
        Table::Records => ("records", "biblionumber"),
        Table::Items => ("Items", "itemnumber"),
        Table::Loans => ("loans", "issue_id"),
        Table::Holds => ("holds", "reserve_id"),
        Table::Bookings => ("bookings", "booking_id"),
        Table::ItemBundles => ("Items in a kit", "item"),
        Table::Recalls => ("recalls, which are holds", "recall_id"),
        Table::Accounts => ("patron accounts", "borrowernumber"),
        Table::AccountLines => ("lines of the accounts", "accountlines_id"),
        Table::Returned => ("returned loans", "issue_id"),
        Table::Rules => ("circulation rules", "id"),
        Table::OverdueRules => ("overdue notice rules", "overduerules_id"),
        Table::RepeatableHolidays => ("weekly and annual closings", "repeatable_holidays id"),
        Table::SpecialHolidays => ("dated closings and exceptions", "special_holidays id"),
        Table::LibraryHours => ("opening hours", "library_id and weekday"),
        Table::AttributeTypes => ("patron attribute types", "code"),
        Table::StatusNames => ("item status names", "category and number"),
        Table::StatusDates => ("item status dates", "itemnumber"),
        Table::Suggestions => ("purchase suggestions", "suggestionid"),
        Table::Currencies => ("currencies", "currency"),
        Table::Budgets => ("budgets", "budget_period_id"),
        Table::Funds => ("funds", "budget_id"),
        Table::Vendors => ("vendors", "id"),
        Table::Contracts => ("vendor contracts", "contractnumber"),
        Table::BasketGroups => ("basket groups", "id"),
        Table::Baskets => ("baskets", "basketno"),
        Table::OrderLines => ("order lines", "ordernumber"),
        Table::Invoices => ("invoices", "invoiceid"),
        Table::InvoiceAdjustments => ("invoice adjustments", "adjustment_id"),
        Table::Receipts => ("order line receipts", "ordernumber"),
        Table::Frequencies => ("serial frequencies", "id"),
        Table::Patterns => ("numbering patterns", "id"),
        Table::Subscriptions => ("serial subscriptions", "subscriptionid"),
        Table::Issues => ("serial issues", "serialid"),
        Table::IssueItems => ("Items of serial issues", "itemnumber"),
        Table::Histories => ("serial histories", "subscriptionid"),
        Table::Alerts => ("new-issue alerts", "alertid"),
        Table::SerialPermissions => ("serials permissions of staff", "borrowernumber"),
        Table::RoutingLists => ("routing lists", "routingid"),
        Table::OrderClaims => ("order line claims", "ordernumber"),
        Table::NoticeTexts => ("notice texts from letters", "letter id"),
        Table::AcquisitionPermissions => ("acquisitions permissions of staff", "borrowernumber"),
        Table::FundAmounts => ("fund amounts", "budget_id"),
    }
}

fn cause(cause: &Cause) -> String {
    match cause {
        Cause::Patron(why) => leftover(*why).to_owned(),
        Cause::UnknownBranch(code) => format!("a branch the Elzevir lacks ({code})"),
        Cause::RecordLeftOut => "its record did not come".to_owned(),
        Cause::UnreadableRecord => "MARCXML the Elzevir cannot read".to_owned(),
        Cause::RepeatedBarcode => "barcode repeated in the dump".to_owned(),
        Cause::ItemIncomplete(why) => crate::switch_cli::item_leftover(*why).to_owned(),
        Cause::Anonymized => "anonymized after the migration (counted as arrived)".to_owned(),
        Cause::Circulation(why) => circulation_leftover(*why).to_owned(),
        Cause::PatronLeftOut => "its patron did not come".to_owned(),
        Cause::ItemLeftOut => "its Item did not come".to_owned(),
        Cause::ItemOnLoan => "its Item came lent by another loan of the dump".to_owned(),
        Cause::AlreadyHeld => "the dump repeats this reserve_id".to_owned(),
        Cause::Rule(why) => crate::switch_cli::rule_leftover(*why).to_owned(),
        Cause::OverdueRule(why) => crate::koha_overdue_rules_cli::leftover(*why).to_owned(),
        Cause::UnknownCode(column) => format!("{column} not in the Elzevir"),
        Cause::Holiday(why) => crate::switch_cli::holiday_leftover(*why).to_owned(),
        Cause::Hours(why) => crate::switch_cli::hours_leftover(*why).to_owned(),
        Cause::Attribute(why) => format!(
            "a value left out: {}",
            crate::koha_attributes_cli::leftover(*why)
        ),
        Cause::StatusNameTaken => "another number of the kind has the name".to_owned(),
        Cause::Suggestion(why) => format!(
            "a suggestion {}",
            crate::koha_suggestions_cli::leftover(*why)
        ),
        Cause::Currency(why) => format!(
            "a currency left out {}",
            crate::koha_currencies_cli::leftover(*why)
        ),
        Cause::Budget(why) => format!(
            "a budget left out {}",
            crate::koha_budgets_cli::budget_leftover(*why)
        ),
        Cause::Fund(why) => format!(
            "a fund left out {}",
            crate::koha_budgets_cli::fund_leftover(*why)
        ),
        Cause::VendorNameless => "a vendor without a name, left out".to_owned(),
        Cause::ContactsKept => {
            "contacts of a vendor brought before, kept without acquisitions fields".to_owned()
        }
        Cause::ContractWithoutDays => "a contract without a start or end day".to_owned(),
        Cause::VendorLeftOut => "its vendor did not come".to_owned(),
        Cause::Order(why) => order_cause(*why),
        Cause::OrderLineLeftOut => "the order line did not come".to_owned(),
        Cause::Invoice(why) => crate::koha_invoices_cli::leftover(*why).to_owned(),
        Cause::LineLeftOut => "its order line did not come".to_owned(),
        Cause::Letter(why) => format!(
            "a letter left out: {}",
            crate::koha_letters_cli::leftover(why)
        ),
        Cause::NoticeKept => "the notice keeps the library's own text".to_owned(),
        Cause::Serial(why) => serial_cause(why),
    }
}

/// Why a basket group, basket or order line is not in the Elzevir (orders.md, item 27).
fn order_cause(why: OrderCause) -> String {
    match why {
        OrderCause::Basket(why) => format!(
            "a basket left out {}",
            crate::koha_baskets_cli::basket_leftover(why)
        ),
        OrderCause::GroupUnkept => {
            "a basket group naming no vendor or that cannot be kept, left out".to_owned()
        }
        OrderCause::Line(why) => format!(
            "an order line left out {}",
            crate::koha_order_lines_cli::read_leftover(why)
        ),
        OrderCause::Missing(part) => match part {
            OrderPart::Vendor => "its vendor did not come",
            OrderPart::Basket => "its basket did not come",
            OrderPart::Record => "its record did not come as one Instance",
            OrderPart::Fund => "its fund did not come",
            OrderPart::Currency => "its currency did not come",
        }
        .to_owned(),
    }
}

/// Why a serials row is not in the Elzevir (items 20 to 22).
fn serial_cause(why: &SerialCause) -> String {
    match why {
        SerialCause::Rule(why) => format!(
            "a frequency left out with {}",
            crate::koha_serials_cli::refusal(*why)
        ),
        SerialCause::Subscription(why) => format!(
            "a subscription left out: {}",
            crate::koha_serials_cli::left_out(why)
        ),
        SerialCause::Missing(part) => match part {
            SerialPart::Record => "its record did not come as one Instance",
            SerialPart::Branch => "its branch is not in the Elzevir",
            SerialPart::Frequency => "its frequency did not come",
            SerialPart::Pattern => "its numbering pattern did not come",
            SerialPart::Subscription => "its subscription did not come",
            SerialPart::Issue => "its issue did not come",
            SerialPart::Item => "its Item did not come as one Item",
            SerialPart::Patron => "its patron did not come",
        }
        .to_owned(),
        SerialCause::Issue(why) => format!(
            "an issue left out: {}",
            crate::koha_issues_cli::left_out(*why)
        ),
        SerialCause::LinkedBefore => "an earlier row linked the same Item".to_owned(),
        SerialCause::EmptyHistory => "a history without lists, dates or notes".to_owned(),
        SerialCause::AlertType => "a request of another type".to_owned(),
        SerialCause::AlertWithoutPatron => "a request without a patron".to_owned(),
        SerialCause::RepeatedAlert => {
            "an earlier request of the patron for the same subscription".to_owned()
        }
        SerialCause::PatronAnonymized => "its patron was anonymized since".to_owned(),
        SerialCause::PlaceWithoutPatron => "a place without a patron".to_owned(),
        SerialCause::PastListLimit => "past the 500 places a list holds".to_owned(),
    }
}

/// An amount in millionths as a decimal with at least two places.
fn decimal(millionths: i128) -> String {
    let sign = if millionths < 0 { "-" } else { "" };
    let whole = millionths.unsigned_abs() / 1_000_000;
    let fraction = format!("{:06}", millionths.unsigned_abs() % 1_000_000);
    let fraction = fraction.trim_end_matches('0');
    format!("{sign}{whole}.{fraction:0<2}")
}

fn difference(what: &Unexplained) -> String {
    match what {
        Unexplained::Missing => "not in the Elzevir".to_owned(),
        Unexplained::Repeated => "more than once".to_owned(),
        Unexplained::Extra | Unexplained::ExtraBy(_) => {
            "in the Elzevir, not among what the dump brings".to_owned()
        }
        Unexplained::Field(column) => format!("{column} differs"),
        Unexplained::Amount(figure, koha, elzevir) => format!(
            "{figure} is {} in Koha and {} in the Elzevir",
            decimal(*koha),
            decimal(*elzevir)
        ),
        Unexplained::NoNumber => "no 999 $c".to_owned(),
    }
}

/// Counts, causes and differences by Koha's numbers and column names only (items 11 and 12).
fn report(checks: &[TableCheck]) -> String {
    let mut text = String::new();
    for check in checks {
        let (table, key) = names(check.table);
        // Writing to a String cannot fail.
        let _written = writeln!(
            text,
            "{table}: {} in the dump, {} in the Elzevir, {} left out with a cause, {} differences without a cause",
            check.in_dump,
            check.arrived,
            check.left_out(),
            check.unexplained.len()
        );
        for (why, numbers) in &check.explained {
            let _written = writeln!(
                text,
                "  {}: {} ({key} {})",
                cause(why),
                numbers.len(),
                numbers.join(", ")
            );
        }
        for (number, what) in &check.unexplained {
            let key = match what {
                Unexplained::ExtraBy(other) => other,
                _ => key,
            };
            let _written = writeln!(
                text,
                "  WITHOUT A CAUSE {key} {number}: {}",
                difference(what)
            );
        }
    }
    text
}
