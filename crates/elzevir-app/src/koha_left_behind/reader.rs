// SPDX-License-Identifier: GPL-3.0-or-later
//! Counts the rows the switch leaves in Koha while the dump goes by, keeping only names of
//! settings (docs/specs/migration/koha-left-behind.md, items 7 to 14).

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::tables::{Place, Table, place};
use super::{LeftBehind, LeftLine, NoticeCounterpart, SavedReport, Topic, columns, saved_sql};
use crate::import::koha_sql::{DumpError, DumpProblem, MAX_DATABASE_DUMP_BYTES, Target};
use crate::koha_migration::koha_field_place;
use crate::koha_migration::policy_answers::PRIVACY_POLICY;

/// Most names kept of each kind; Koha installations have tens or hundreds.
const MAX_NAMES: usize = 100_000;
/// Most reports kept with their texts.
const MAX_REPORTS: usize = 10_000;
/// Most characters kept of one name.
const MAX_NAME_CHARS: usize = 255;

/// The categories of authorised values a step of the switch reads by name (item 12).
const READ_CATEGORIES: [&str; 17] = [
    "ADJ_REASON",
    "CCODE",
    "DAMAGED",
    "HOLD_CANCELLATION",
    "BOOKING_CANCELLATION",
    "LOC",
    "LOST",
    "NOT_LOAN",
    "OPAC_SUG",
    "PAYMENT_TYPE",
    "REPORT_GROUP",
    "REPORT_SUBGROUP",
    "RESTRICTED",
    "SUGGEST",
    "VENDOR_PAYMENT_METHOD",
    "VENDOR_TYPE",
    "WITHDRAWN",
];

/// What a patron category of Koha may answer about passwords in the place of the preferences.
const PASSWORD_COLUMNS: [&str; 5] = [
    "reset_password",
    "change_password",
    "min_password_length",
    "require_strong_password",
    "force_password_reset_when_set_by_staff",
];

/// Koha's notices the library writes in Elzevir (notices.md, item 34).
const EDITABLE_NOTICES: [&str; 14] = [
    "AUTO_RENEWALS",
    "AUTO_RENEWALS_DGST",
    "CHECKIN",
    "CHECKOUT",
    "CLAIMISSUES",
    "DUE",
    "DUEDGST",
    "HOLD",
    "ODUE",
    "ODUE2",
    "ODUE3",
    "PREDUE",
    "PREDUEDGST",
    "SERIAL_ALERT",
];

/// Koha's notices Elzevir sends or prints with a text of its own.
const WRITTEN_NOTICES: [&str; 5] = [
    "ACCOUNT_CREDIT",
    "ISSUEQSLIP",
    "ISSUESLIP",
    "OPAC_REG_VERIFY",
    "PASSWORD_RESET",
];

/// A framework's name and required fields.
#[derive(Default)]
struct Framework {
    name: String,
    required: BTreeSet<String>,
}

/// What the reader keeps of the dump.
#[derive(Default)]
pub(super) struct LeftTables {
    counted: BTreeMap<Topic, u64>,
    other_tables: BTreeMap<String, u64>,
    /// The saved reports, each as its line.
    reports: Vec<LeftLine>,
    /// Texts by module and code.
    notices: BTreeMap<(String, String), u64>,
    /// Values by category, those the switch reads included.
    categories: BTreeMap<String, u64>,
    /// The categories patron attributes and the fields of purchases choose from, which the
    /// switch reads.
    attribute_categories: BTreeSet<String>,
    /// Table and name by `additional_fields.id`.
    fields: BTreeMap<String, (String, String)>,
    /// Values by `additional_field_values.field_id`.
    field_values: BTreeMap<String, u64>,
    frameworks: BTreeMap<String, Framework>,
    plugins: BTreeSet<String>,
    /// Koha did not offer "claims returned".
    return_claims_off: bool,
    /// Rows by table and column, of the columns that stay in Koha (item 5b).
    columns: BTreeMap<(&'static str, &'static str), u64>,
}

/// A table the reader keeps something of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Kept {
    /// What its rows say (items 7 to 14).
    read: Option<Table>,
    /// Its name and its columns that stay in Koha.
    left: Option<(&'static str, &'static [&'static str])>,
}

/// The kept columns of a row, by name.
struct Cells(Vec<(&'static str, Option<Vec<u8>>)>);

impl Cells {
    /// The text of `column`, trimmed and cut, empty when it is `NULL` or missing.
    fn text(&self, column: &str) -> String {
        self.0
            .iter()
            .find(|(name, _)| *name == column)
            .and_then(|(_, value)| value.as_deref())
            .map(|value| {
                String::from_utf8_lossy(value)
                    .trim()
                    .chars()
                    .take(MAX_NAME_CHARS)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The whole text of `column`, empty when it is `NULL` or missing.
    fn whole(&self, column: &str) -> String {
        self.0
            .iter()
            .find(|(name, _)| *name == column)
            .and_then(|(_, value)| value.as_deref())
            .map(|value| String::from_utf8_lossy(value).into_owned())
            .unwrap_or_default()
    }

    /// The line of a saved report. Its text only says where it goes.
    fn report(&self) -> LeftLine {
        let last_run = self
            .text("last_run")
            .get(..10)
            .and_then(|day| day.parse::<Date>().ok());
        LeftLine::Report {
            name: self.text("report_name"),
            last_run,
            number: self.text("id").parse().unwrap_or_default(),
            destination: Some(saved_sql::destination(&self.whole("savedsql"))),
        }
    }

    /// Whether `column` is on, as Perl reads it.
    fn is_on(&self, column: &str) -> bool {
        !matches!(self.text(column).as_str(), "" | "0")
    }
}

/// Adds one to `key`, refusing a dump with more names than [`MAX_NAMES`].
fn add<K: Ord>(counts: &mut BTreeMap<K, u64>, key: K) -> Result<(), DumpProblem> {
    if counts.len() >= MAX_NAMES && !counts.contains_key(&key) {
        return Err(DumpProblem::Limit("names of settings"));
    }
    *counts.entry(key).or_default() += 1;
    Ok(())
}

impl LeftTables {
    fn count(&mut self, topic: Topic, rows: u64) {
        let count = self.counted.entry(topic).or_default();
        *count = count.saturating_add(rows);
    }

    fn row(&mut self, table: Table, cells: &Cells) -> Result<(), DumpProblem> {
        match table {
            Table::Reports => {
                if self.reports.len() == MAX_NAMES {
                    return Err(DumpProblem::Limit("names of settings"));
                }
                self.reports.push(cells.report());
            }
            Table::AuthorisedValues => add(&mut self.categories, cells.text("category"))?,
            Table::AttributeTypes => {
                self.attribute_categories
                    .insert(cells.text("authorised_value_category"));
            }
            Table::AdditionalFields => {
                let table = cells.text("tablename");
                // Those of baskets and invoices come (purchase-fields.md, item 16).
                if koha_field_place(&table).is_some() {
                    self.attribute_categories
                        .insert(cells.text("authorised_value_category"));
                } else {
                    self.fields
                        .insert(cells.text("id"), (table, cells.text("name")));
                }
            }
            Table::AdditionalFieldValues => add(&mut self.field_values, cells.text("field_id"))?,
            Table::Letters => {
                let (module, code) = (cells.text("module"), cells.text("code"));
                if !crate::koha_migration::reads_letters_of(module.as_bytes(), code.as_bytes()) {
                    add(&mut self.notices, (module, code))?;
                }
            }
            Table::PluginData | Table::PluginMethods => {
                self.plugins.insert(cells.text("plugin_class"));
            }
            Table::Frameworks => {
                self.frameworks
                    .entry(cells.text("frameworkcode"))
                    .or_default()
                    .name = cells.text("frameworktext");
            }
            Table::FrameworkFields | Table::FrameworkSubfields => {
                let framework = self
                    .frameworks
                    .entry(cells.text("frameworkcode"))
                    .or_default();
                if cells.is_on("mandatory") {
                    let field = cells.text("tagfield");
                    framework
                        .required
                        .insert(if table == Table::FrameworkFields {
                            field
                        } else {
                            format!("{field}${}", cells.text("tagsubfield"))
                        });
                }
            }
            Table::Branches
            | Table::Categories
            | Table::ItemTypes
            | Table::Loans
            | Table::AccountLines
            | Table::Holds => {
                for topic in options_of(table, cells) {
                    self.count(topic, 1);
                }
            }
            Table::Preferences => {
                // Koha: `[% IF Koha.Preference('ClaimReturnedLostValue') %]` in `circulation.tt`.
                if cells
                    .text("variable")
                    .eq_ignore_ascii_case("ClaimReturnedLostValue")
                {
                    self.return_claims_off = !cells.is_on("value");
                }
            }
            Table::CreditTypes
            | Table::DebitTypes
            | Table::RecordSources
            | Table::OverlayRules
            | Table::MessageQueue
            | Table::ReturnClaims
            | Table::Consents
            | Table::Statistics
            | Table::Transfers => {
                if let Some(topic) = topic_of(table, cells) {
                    self.count(topic, 1);
                }
            }
        }
        Ok(())
    }

    /// The lines, by group and, inside each, counted subjects first and then names.
    pub(super) fn into_report(self) -> LeftBehind {
        let mut lines: Vec<LeftLine> = self
            .counted
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(topic, count)| LeftLine::Counted { topic, count })
            .collect();
        if self.return_claims_off {
            lines.push(LeftLine::ReturnClaimsOn);
        }
        // The reports in use first: the last to run, then those that never ran.
        let mut reports = self.reports;
        reports.sort_by(in_use_first);
        lines.extend(reports);
        lines.extend(
            self.notices
                .into_iter()
                .map(|((module, code), texts)| LeftLine::Notice {
                    counterpart: counterpart(&code),
                    module,
                    code,
                    texts,
                }),
        );
        lines.extend(
            self.categories
                .into_iter()
                .filter(|(category, _)| {
                    !READ_CATEGORIES.contains(&category.as_str())
                        && !self.attribute_categories.contains(category)
                })
                .map(|(category, values)| LeftLine::ValueList { category, values }),
        );
        let mut values = self.field_values;
        let mut fields: Vec<LeftLine> = self
            .fields
            .into_iter()
            .map(|(id, (table, name))| LeftLine::AdditionalField {
                table,
                name,
                values: values.remove(&id).unwrap_or_default(),
            })
            .collect();
        fields.sort();
        lines.extend(fields);
        lines.extend(
            self.frameworks
                .into_iter()
                .map(|(code, framework)| LeftLine::Framework {
                    code,
                    name: framework.name,
                    required: framework.required.into_iter().collect(),
                }),
        );
        lines.extend(
            self.plugins
                .into_iter()
                .map(|class| LeftLine::Plugin { class }),
        );
        lines.extend(
            self.other_tables
                .into_iter()
                .map(|(table, rows)| LeftLine::OtherTable { table, rows }),
        );
        lines.extend(
            self.columns
                .into_iter()
                .map(|((table, column), rows)| LeftLine::Column {
                    table: table.to_owned(),
                    column: column.to_owned(),
                    rows,
                }),
        );
        // Stable, so the order given above stays inside each group.
        lines.sort_by_key(LeftLine::group);
        LeftBehind { lines }
    }
}

/// The order of the saved reports: the last to run first, then those that never ran, each
/// by name and by number (item 10).
fn in_use_first(one: &LeftLine, other: &LeftLine) -> Ordering {
    let key = |line: &LeftLine| match line {
        LeftLine::Report {
            name,
            last_run,
            number,
            ..
        } => (Reverse(*last_run), name.clone(), *number),
        _ => (Reverse(None), String::new(), 0),
    };
    key(one).cmp(&key(other))
}

/// Keeps the saved reports with their texts, and nothing else of the dump.
#[derive(Default)]
pub(super) struct SavedTexts(Vec<SavedReport>);

impl SavedTexts {
    /// The reports, in the order of the list.
    pub(super) fn into_reports(self) -> Vec<SavedReport> {
        let mut reports = self.0;
        reports.sort_by(|one, other| in_use_first(&one.line, &other.line));
        reports
    }
}

impl Target for SavedTexts {
    type Table = Table;
    type Column = &'static str;
    const WHOLE_DATABASE: bool = true;
    const MAX_BYTES: u64 = MAX_DATABASE_DUMP_BYTES;

    fn table(&mut self, name: &str, _declared: bool) -> Result<Option<Table>, DumpProblem> {
        Ok((name == "saved_sql").then_some(Table::Reports))
    }

    fn column(&self, table: Table, name: &str) -> Option<&'static str> {
        kept(table, name)
    }

    fn has_keys(&self, _table: Table, _layout: &[Option<&'static str>]) -> bool {
        true
    }

    fn push(
        &mut self,
        _table: Table,
        offset: u64,
        cells: Vec<(&'static str, Option<Vec<u8>>)>,
    ) -> Result<(), DumpError> {
        if self.0.len() == MAX_REPORTS {
            return Err(DumpError {
                offset,
                problem: DumpProblem::Limit("saved reports"),
            });
        }
        let cells = Cells(cells);
        self.0.push(SavedReport {
            line: cells.report(),
            sql: cells.whole("savedsql"),
        });
        Ok(())
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        Ok(())
    }
}

/// The subject a row counts to, by what its columns say, or `None` for a row the switch
/// brings or Koha made (item 9).
fn topic_of(table: Table, cells: &Cells) -> Option<Topic> {
    let the_library_made = !cells.is_on("is_system");
    match table {
        Table::CreditTypes => the_library_made.then_some(Topic::ChargeTypes),
        // One that is only for sale comes as an article (sales.md, item 23).
        Table::DebitTypes => (the_library_made
            && (!cells.is_on("can_be_sold") || cells.is_on("can_be_invoiced")))
        .then_some(Topic::ChargeTypes),
        Table::RecordSources => the_library_made.then_some(Topic::RecordSources),
        // Those of an import come (record-matching.md, item 25).
        Table::OverlayRules => {
            let [module, filter, tag] = ["module", "filter", "tag"].map(|name| cells.text(name));
            (!crate::koha_migration::overlay_rule_comes(&module, &filter, &tag))
                .then_some(Topic::OverlayRules)
        }
        Table::MessageQueue => Some(if cells.text("status") == "pending" {
            Topic::UnsentNotices
        } else {
            Topic::SentNotices
        }),
        // The open claims come (return-claims.md, item 30).
        Table::ReturnClaims => {
            (!cells.text("resolution").is_empty()).then_some(Topic::ResolvedReturnClaims)
        }
        // The answers to the privacy policy come (privacy-policy-consent.md, item 13).
        Table::Consents => (cells.text("type") != PRIVACY_POLICY).then_some(Topic::PatronConsents),
        // The local uses come (koha-circulation.md, item 22).
        Table::Statistics => (cells.text("type") != "localuse").then_some(Topic::Statistics),
        // The open transfers come (transfers.md, item 17).
        Table::Transfers => {
            let ended = ["datearrived", "datecancelled"]
                .iter()
                .any(|column| !cells.text(column).is_empty());
            ended.then_some(Topic::EndedTransfers)
        }
        _ => None,
    }
}

/// The options of a row that Koha had different from its default and the switch does not
/// bring (item 6a). A column an older Koha lacks counts as at its default.
fn options_of(table: Table, cells: &Cells) -> Vec<Topic> {
    let chosen = |column: &str, default: &str| {
        let value = cells.text(column);
        !value.is_empty() && value != default
    };
    let options = match table {
        Table::Branches => vec![(Topic::BranchesReplyTo, chosen("branchreplyto", ""))],
        Table::Categories => vec![
            (
                Topic::CategoriesExpired,
                chosen(
                    "blockexpiredpatronopacactions",
                    "follow_syspref_BlockExpiredPatronOpacActions",
                ),
            ),
            (
                Topic::CategoriesPreviousLoan,
                chosen("checkprevcheckout", "inherit"),
            ),
            (
                Topic::CategoriesHistory,
                // The other two answers start without a history, as here.
                cells.text("default_privacy") == "forever",
            ),
            (
                Topic::CategoriesPasswords,
                // `NULL` follows the preference; any number is the category's own answer.
                PASSWORD_COLUMNS.iter().any(|column| chosen(column, "")),
            ),
        ],
        Table::ItemTypes => vec![
            (
                Topic::ItemTypesPreviousLoan,
                chosen("checkprevcheckout", "inherit"),
            ),
            (Topic::ItemTypesCheckinMessage, chosen("checkinmsg", "")),
            (
                Topic::ItemTypesReturnedAlone,
                cells.is_on("automatic_checkin"),
            ),
        ],
        Table::Loans => vec![(Topic::LoanNotes, chosen("note", ""))],
        // Those of a sale to nobody come with it (sales.md, item 24).
        Table::AccountLines => vec![(
            Topic::AccountNotes,
            chosen("borrowernumber", "") && (chosen("note", "") || chosen("manager_id", "")),
        )],
        Table::Holds => vec![(Topic::HoldsKeptLast, cells.is_on("lowestpriority"))],
        _ => Vec::new(),
    };
    options
        .into_iter()
        .filter_map(|(topic, differs)| differs.then_some(topic))
        .collect()
}

/// What Elzevir has in the place of the notice `code` (item 11).
fn counterpart(code: &str) -> NoticeCounterpart {
    if EDITABLE_NOTICES.contains(&code) {
        NoticeCounterpart::Editable
    } else if WRITTEN_NOTICES.contains(&code) {
        NoticeCounterpart::Written
    } else {
        NoticeCounterpart::None
    }
}

impl Target for LeftTables {
    type Table = Kept;
    type Column = &'static str;
    const WHOLE_DATABASE: bool = true;
    const MAX_BYTES: u64 = MAX_DATABASE_DUMP_BYTES;

    fn table(&mut self, name: &str, _declared: bool) -> Result<Option<Kept>, DumpProblem> {
        let table = Kept {
            read: match place(name) {
                Some(Place::Read(table)) => Some(table),
                _ => None,
            },
            left: columns::counted(name),
        };
        Ok((table.read.is_some() || table.left.is_some()).then_some(table))
    }

    fn column(&self, table: Kept, name: &str) -> Option<&'static str> {
        let left = table.left.map_or(&[][..], |(_, columns)| columns);
        table
            .read
            .and_then(|table| kept(table, name))
            .or_else(|| left.iter().find(|column| **column == name).copied())
    }

    /// An older Koha may lack a column, which then reads as empty (item 8).
    fn has_keys(&self, _table: Kept, _layout: &[Option<&'static str>]) -> bool {
        true
    }

    fn push(
        &mut self,
        table: Kept,
        offset: u64,
        cells: Vec<(&'static str, Option<Vec<u8>>)>,
    ) -> Result<(), DumpError> {
        if let Some((name, left)) = table.left {
            // A column its own subject tells of is not listed again as one that stays (item 5b).
            let told = |column: &str| table.read.is_some_and(|read| kept(read, column).is_some());
            for (column, value) in &cells {
                if left.contains(column)
                    && !told(column)
                    && columns::says_something(name, column, value.as_deref())
                {
                    *self.columns.entry((name, column)).or_default() += 1;
                }
            }
        }
        table.read.map_or(Ok(()), |read| {
            self.row(read, &Cells(cells))
                .map_err(|problem| DumpError { offset, problem })
        })
    }

    fn skipped_insert(&mut self, table: &str, rows: u64) {
        match place(table) {
            Some(Place::Counted(topic)) => self.count(topic, rows),
            Some(_) => {}
            None => {
                let count = self.other_tables.entry(table.to_owned()).or_default();
                *count = count.saturating_add(rows);
            }
        }
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        Ok(())
    }
}

/// The kept column `name` of `table`.
fn kept(table: Table, name: &str) -> Option<&'static str> {
    columns(table)
        .iter()
        .find(|column| **column == name)
        .copied()
}

/// The columns read of each table: names of settings and flags. Of the texts a person
/// wrote, that of a saved report is read, to say where it goes, and those of a loan's note, a
/// check-in message and a preference, to say whether there is one (item 7).
const fn columns(table: Table) -> &'static [&'static str] {
    match table {
        Table::Reports => &["id", "report_name", "savedsql", "last_run"],
        Table::AuthorisedValues => &["category"],
        Table::AttributeTypes => &["authorised_value_category"],
        Table::AdditionalFields => &["id", "tablename", "name", "authorised_value_category"],
        Table::AdditionalFieldValues => &["field_id"],
        Table::Letters => &["module", "code"],
        Table::PluginData | Table::PluginMethods => &["plugin_class"],
        Table::Frameworks => &["frameworkcode", "frameworktext"],
        Table::FrameworkFields => &["tagfield", "mandatory", "frameworkcode"],
        Table::FrameworkSubfields => &["tagfield", "tagsubfield", "mandatory", "frameworkcode"],
        Table::CreditTypes | Table::RecordSources => &["is_system"],
        Table::DebitTypes => &["is_system", "can_be_sold", "can_be_invoiced"],
        Table::OverlayRules => &["module", "filter", "tag"],
        Table::MessageQueue => &["status"],
        Table::ReturnClaims => &["resolution"],
        Table::Consents | Table::Statistics => &["type"],
        Table::Transfers => &["datearrived", "datecancelled"],
        Table::Branches => &["branchreplyto"],
        Table::Categories => &[
            "blockexpiredpatronopacactions",
            "checkprevcheckout",
            "default_privacy",
            "reset_password",
            "change_password",
            "min_password_length",
            "require_strong_password",
            "force_password_reset_when_set_by_staff",
        ],
        Table::ItemTypes => &["checkprevcheckout", "checkinmsg", "automatic_checkin"],
        Table::Loans => &["note"],
        Table::AccountLines => &["borrowernumber", "note", "manager_id"],
        Table::Holds => &["lowestpriority"],
        Table::Preferences => &["variable", "value"],
    }
}
