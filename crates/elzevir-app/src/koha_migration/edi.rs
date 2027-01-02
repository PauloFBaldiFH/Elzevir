// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's EDIFACT accounts, read for the migration (docs/specs/acquisitions/edifact.md,
//! items 100 to 107).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, date, number, text};
use crate::edi::{
    CopyPlace, EdiKind, FindsBy, GivenBy, MAX_CONNECTIONS, MAX_DESCRIPTION, OrderNumber, OrderRule,
    OrdersBy, OrdersGo, ReceivedFile, SecretKind, ServerDetails, ServerKind, stored_code,
};
use crate::order_file::Place;

/// An account with a vendor (`vendor_edi_accounts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaEdiConnection {
    /// `vendor_id`.
    pub vendor: u64,
    /// `description`; empty for the name of the vendor.
    pub description: String,
    /// `san`.
    pub code: String,
    /// `id_code_qualifier`.
    pub given_by: GivenBy,
    /// `quotes_enabled`, `responses_enabled` and `invoices_enabled`.
    pub kinds: Vec<EdiKind>,
    /// `orders_enabled`, `po_is_basketname`, `standard` and the preferences of the places.
    pub orders: OrdersBy,
    /// `shipment_budget`.
    pub delivery_fund: Option<u64>,
    /// `file_transport_id`, with no secret and no key.
    pub server: Option<ServerDetails>,
}

/// A code of the library (`edifact_ean`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOwnCode {
    /// `branchcode`; none for the whole library.
    pub branch: Option<String>,
    /// `ean`.
    pub code: String,
    /// `id_code_qualifier`.
    pub given_by: GivenBy,
}

/// Most messages in one write command.
pub const MESSAGES_PER_COMMAND: usize = 50;

/// A file that Koha received (`edifact_messages`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaEdiFile {
    /// `filename` and `raw_msg`, read.
    pub file: ReceivedFile,
    /// `transfer_date`.
    pub day: Option<Date>,
    /// The code of its account, for a message whose sender has no connection.
    pub account_code: Option<String>,
    /// How its messages stand.
    pub stands: KohaMessageStands,
    /// `basketno`: the basket Koha made of the first message of a quote.
    pub basket: Option<u64>,
}

/// How a message of Koha stands (`edifact_messages.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaMessageStands {
    /// Koha did nothing with it yet (`new`).
    Waits,
    /// Koha did what it says (`received`).
    Applied,
    /// Koha stopped in the middle of it, or somebody deleted it before its turn.
    Over,
}

/// An account of MARC files of orders (`marc_order_accounts`; order-files.md, item 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOrderRule {
    /// `id`.
    pub account: u32,
    /// `vendor_id`.
    pub vendor: u64,
    /// `budget_id`.
    pub fund: Option<u64>,
    /// `description`, `match_field`, `match_value`, `basket_name_field` and `matcher_id`,
    /// with no fund.
    pub rule: OrderRule,
}

impl KohaOrderRule {
    /// The code of the connection made for it, when its vendor has none.
    #[must_use]
    pub fn code(&self) -> String {
        format!("KOHA-MARC-{}", self.account)
    }
}

/// What is written of the accounts and the codes, at once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaEdiBatch {
    /// The accounts.
    pub connections: Vec<KohaEdiConnection>,
    /// The codes of the library.
    pub codes: Vec<KohaOwnCode>,
    /// The accounts of MARC files of orders.
    #[serde(default)]
    pub rules: Vec<KohaOrderRule>,
}

impl KohaEdiBatch {
    /// How many rows it writes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.connections.len() + self.codes.len() + self.rules.len()
    }

    /// Whether it writes nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What the write did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaEdiMigrated {
    /// Connections added.
    pub connections: usize,
    /// Those whose code is of a connection here already.
    pub existing: usize,
    /// Those whose vendor did not come.
    pub without_vendor: usize,
    /// Those that lost the orders, because another connection of the vendor takes them.
    pub without_orders: usize,
    /// Those with no room for them, or with nothing left to do.
    pub left: usize,
    /// Those whose fund of the delivery did not come.
    pub without_fund: usize,
    /// Servers added.
    pub servers: usize,
    /// Codes of the library added.
    pub codes: usize,
    /// Those here already.
    pub codes_existing: usize,
    /// Those whose branch did not come, or has another code here.
    pub codes_left: usize,
    /// Accounts of MARC files that came as rules.
    pub rules: usize,
    /// Those here already.
    pub rules_existing: usize,
    /// Those whose vendor did not come, or with no room for them.
    pub rules_left: usize,
    /// Those whose fund did not come.
    pub rules_without_fund: usize,
    /// Connections made for them, of vendors that had none that brings quotes.
    pub connections_for_files: usize,
}

/// What the write of the files did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaEdiFilesMigrated {
    /// Messages kept.
    pub messages: usize,
    /// Of them, those that wait for somebody.
    pub waiting: usize,
    /// Those here already.
    pub existing: usize,
    /// Those of a sender and an account with no connection, or that are not of a kind kept.
    pub left: usize,
}

impl KohaEdiFilesMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.messages += other.messages;
        self.waiting += other.waiting;
        self.existing += other.existing;
        self.left += other.left;
    }
}

/// Why an account does not come (item 102).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdiAccountLeft {
    /// It is of no vendor.
    NoVendor,
    /// It has no code, or one that an interchange has no room for.
    NoCode,
    /// Who gives the code is none of the four.
    Qualifier,
    /// An account before it has the code.
    RepeatedCode,
    /// Nothing comes from it or goes by it.
    NothingTicked,
    /// There are more than a library keeps.
    TooMany,
}

impl EdiAccountLeft {
    /// In words, for the report of the switch.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::NoVendor => "no vendor",
            Self::NoCode => "no code of the vendor that a message can carry",
            Self::Qualifier => "nobody known gives its code",
            Self::RepeatedCode => "an account before it has the same code",
            Self::NothingTicked => "nothing would come from it or go by it",
            Self::TooMany => "there are too many",
        }
    }
}

/// What a Koha has of EDIFACT.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaEdi {
    /// The `EDIFACT` preference.
    pub used: bool,
    /// What is written.
    pub batch: KohaEdiBatch,
    /// How many accounts do not come, by why.
    pub left: BTreeMap<EdiAccountLeft, usize>,
    /// Accounts that come without the orders, because one before them takes those of the
    /// vendor.
    pub without_orders: usize,
    /// Codes of the library left out: repeated, or not one that a message can carry.
    pub codes_left: usize,
    /// Accounts whose server says too little, or what is not taken here.
    pub servers_left: usize,
    /// Accounts whose files go by a folder of the server of Koha.
    pub by_folder: usize,
    /// Accounts with a plugin.
    pub with_plugin: usize,
    /// Accounts that order the baskets of quotes by themselves (`auto_orders`).
    pub order_alone: usize,
    /// Invoices are received by themselves (`EdifactInvoiceImport`).
    pub invoices_alone: bool,
    /// Accounts of MARC files left out: of no vendor, or that look at what is no field.
    pub rules_left: usize,
    /// The folder of each of the others in the server of Koha, by its description.
    pub folders: Vec<(String, String)>,
    /// The files it received, the oldest first.
    pub files: Vec<KohaEdiFile>,
    /// Files that do not read as EDIFACT, or whose text did not come.
    pub files_unread: usize,
    /// Messages Koha stopped in the middle of.
    pub messages_halfway: usize,
    /// Orders it sent, which stay in Koha.
    pub orders_sent: usize,
}

/// Reads them into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let accounts = sorted(tables, Table::EdiAccounts);
    let mut read = KohaEdi {
        used: preference(tables, "EDIFACT").as_deref() == Some("1"),
        // Koha's default is `automatic`.
        invoices_alone: preference(tables, "EdifactInvoiceImport").as_deref() != Some("manual"),
        ..KohaEdi::default()
    };
    let places = [
        place(tables, "EdifactLSQ", CopyPlace::Sublocation),
        place(tables, "EdifactLSL", CopyPlace::Collection),
    ];
    let servers: BTreeMap<u64, &Row> = sorted(tables, Table::FileServers)
        .into_iter()
        .filter_map(|row| Some((numbered(row, "file_transport_id")?, row)))
        .collect();
    let mut codes = BTreeSet::new();
    let mut ordering = BTreeSet::new();
    for row in accounts {
        let mut account = match account(row, places) {
            Ok(account) => account,
            Err(why) => {
                *read.left.entry(why).or_default() += 1;
                continue;
            }
        };
        // Koha takes the first account of a vendor for its orders (item 102).
        let taken = account.orders.go != OrdersGo::No && ordering.contains(&account.vendor);
        if taken {
            account.orders.go = OrdersGo::No;
        }
        let why = if account.kinds.is_empty() && account.orders.go == OrdersGo::No {
            Some(EdiAccountLeft::NothingTicked)
        } else if codes.contains(&account.code.to_ascii_lowercase()) {
            Some(EdiAccountLeft::RepeatedCode)
        } else if read.batch.connections.len() >= MAX_CONNECTIONS {
            Some(EdiAccountLeft::TooMany)
        } else {
            None
        };
        if let Some(why) = why {
            *read.left.entry(why).or_default() += 1;
            continue;
        }
        read.without_orders += usize::from(taken);
        codes.insert(account.code.to_ascii_lowercase());
        if account.orders.go != OrdersGo::No {
            ordering.insert(account.vendor);
        }
        if let Some(server) =
            numbered(row, "file_transport_id").and_then(|id| servers.get(&id).copied())
        {
            if text(server, "transport").as_deref() == Some("local") {
                read.by_folder += 1;
            } else {
                account.server = details(server);
                read.servers_left += usize::from(account.server.is_none());
            }
        }
        read.with_plugin += usize::from(text(row, "plugin").is_some());
        read.order_alone += usize::from(ticked(row, "auto_orders"));
        read.batch.connections.push(account);
    }
    own_codes(tables, &mut read);
    order_rules(tables, &mut read);
    files(tables, &mut read);
    plan.edi = read;
}

/// The rows of `table` in the order they were made, which is the one Koha takes them in.
fn sorted(tables: &BTreeMap<Table, Vec<Row>>, table: Table) -> Vec<&Row> {
    let mut rows: Vec<&Row> = tables.get(&table).into_iter().flatten().collect();
    rows.sort_by_key(|row| {
        ["id", "ee_id", "file_transport_id"]
            .iter()
            .find_map(|key| numbered(row, key))
    });
    rows
}

fn numbered(row: &Row, column: &str) -> Option<u64> {
    number(text(row, column).as_deref())
}

fn ticked(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

/// What the preference `name` says goes: with no row of it, Koha's default.
fn place(tables: &BTreeMap<Table, Vec<Row>>, name: &str, default: CopyPlace) -> Option<CopyPlace> {
    let said = (tables.get(&Table::Preferences).into_iter().flatten())
        .any(|row| text(row, "variable").as_deref() == Some(name));
    if !said {
        return Some(default);
    }
    match preference(tables, name)?.as_str() {
        "location" => Some(CopyPlace::Sublocation),
        "ccode" => Some(CopyPlace::Collection),
        _ => None,
    }
}

/// An account, with no server yet.
fn account(
    row: &Row,
    [sequence, sublocation]: [Option<CopyPlace>; 2],
) -> Result<KohaEdiConnection, EdiAccountLeft> {
    let vendor = numbered(row, "vendor_id").ok_or(EdiAccountLeft::NoVendor)?;
    let code = text(row, "san")
        .and_then(|san| stored_code(&san).ok())
        .ok_or(EdiAccountLeft::NoCode)?;
    let given_by = given_by(row).ok_or(EdiAccountLeft::Qualifier)?;
    let description: String = (text(row, "description").unwrap_or_default().chars())
        .map(|one| if one.is_control() { ' ' } else { one })
        .take(MAX_DESCRIPTION)
        .collect();
    let columns = [
        (EdiKind::Quote, "quotes_enabled"),
        (EdiKind::Response, "responses_enabled"),
        (EdiKind::Invoice, "invoices_enabled"),
    ];
    Ok(KohaEdiConnection {
        vendor,
        description: description.trim().to_owned(),
        code,
        given_by,
        kinds: (columns.into_iter())
            .filter(|(_, column)| ticked(row, column))
            .map(|(kind, _)| kind)
            .collect(),
        orders: OrdersBy {
            go: if ticked(row, "orders_enabled") {
                OrdersGo::ForReal
            } else {
                OrdersGo::No
            },
            number: if ticked(row, "po_is_basketname") {
                OrderNumber::Name
            } else {
                OrderNumber::Basket
            },
            sequence,
            sublocation,
            marks_answers: text(row, "standard").as_deref() == Some("BIC"),
        },
        delivery_fund: numbered(row, "shipment_budget"),
        server: None,
    })
}

fn given_by(row: &Row) -> Option<GivenBy> {
    GivenBy::of(&text(row, "id_code_qualifier")?)
}

/// The server of a row, when it says enough of one.
fn details(row: &Row) -> Option<ServerDetails> {
    let kind = match text(row, "transport")?.as_str() {
        "sftp" => ServerKind::Sftp,
        "ftp" if ticked(row, "passive") => ServerKind::FtpPassive,
        "ftp" => ServerKind::FtpActive,
        _ => return None,
    };
    let by_key = text(row, "auth_mode").as_deref() == Some("key_file");
    let said = |column| text(row, column).unwrap_or_default();
    ServerDetails {
        kind,
        host: said("host"),
        port: said("port").parse().unwrap_or_default(),
        user: said("user_name"),
        by: if by_key && kind == ServerKind::Sftp {
            SecretKind::Key
        } else {
            SecretKind::Password
        },
        takes_from: said("download_directory"),
        puts_in: said("upload_directory"),
    }
    .checked()
    .ok()
}

/// The accounts of MARC files of orders. Koha looks at the field only when there is a value
/// for it too, and takes the name of the file where the field of the name is none.
///
/// Koha: `misc/cronjobs/marc_ordering_process.pl`, `Koha::MarcOrder::_check_file_for_basket_name`
fn order_rules(tables: &BTreeMap<Table, Vec<Row>>, read: &mut KohaEdi) {
    for row in sorted(tables, Table::MarcOrderAccounts) {
        let Some(rule) = order_rule(row) else {
            read.rules_left += 1;
            continue;
        };
        let folder = text(row, "download_directory").unwrap_or_default();
        if !folder.is_empty() {
            (read.folders).push((rule.rule.description.clone(), folder));
        }
        read.batch.rules.push(rule);
    }
}

fn order_rule(row: &Row) -> Option<KohaOrderRule> {
    let account = u32::try_from(numbered(row, "id")?).ok()?;
    let said = |column| {
        let said = text(row, column).unwrap_or_default();
        said.trim().to_owned()
    };
    let (mut field, mut value) = (said("match_field"), said("match_value"));
    if field.is_empty() || value.is_empty() {
        (field, value) = (String::new(), String::new());
    }
    let description: String = (said("description").chars())
        .map(|one| if one.is_control() { ' ' } else { one })
        .take(MAX_DESCRIPTION)
        .collect();
    let rule = OrderRule {
        description: if description.trim().is_empty() {
            format!("MARC {account}")
        } else {
            description
        },
        fund: None,
        field,
        value,
        name_field: (said("basket_name_field").parse::<Place>())
            .map_or_else(|_| String::new(), |place| place.to_string()),
        // A matching rule of Koha is its own: what most of them look at stands for it.
        finds: numbered(row, "matcher_id").map(|_| FindsBy::Isbn),
    };
    Some(KohaOrderRule {
        account,
        vendor: numbered(row, "vendor_id")?,
        fund: numbered(row, "budget_id"),
        rule: rule.checked().ok()?,
    })
}

/// The codes of the library: one for each branch, and no code twice (item 103).
fn own_codes(tables: &BTreeMap<Table, Vec<Row>>, read: &mut KohaEdi) {
    let (mut codes, mut branches) = (BTreeSet::new(), BTreeSet::new());
    for row in sorted(tables, Table::OwnEdiCodes) {
        let branch = text(row, "branchcode");
        let code = text(row, "ean").and_then(|ean| stored_code(&ean).ok());
        let (Some(code), Some(given_by)) = (code, given_by(row)) else {
            read.codes_left += 1;
            continue;
        };
        let known = code.to_ascii_lowercase();
        if codes.contains(&known) || branches.contains(&branch) {
            read.codes_left += 1;
            continue;
        }
        codes.insert(known);
        branches.insert(branch.clone());
        read.batch.codes.push(KohaOwnCode {
            branch,
            code,
            given_by,
        });
    }
}

/// The files that came (item 107). What Koha split a quote into has no text of its own.
fn files(tables: &BTreeMap<Table, Vec<Row>>, read: &mut KohaEdi) {
    let codes: BTreeMap<u64, String> = sorted(tables, Table::EdiAccounts)
        .into_iter()
        .filter_map(|row| Some((numbered(row, "id")?, text(row, "san")?)))
        .collect();
    for row in sorted(tables, Table::EdiMessages) {
        let status = text(row, "status").unwrap_or_default();
        if text(row, "message_type").as_deref() == Some("ORDERS") {
            read.orders_sent += 1;
            continue;
        }
        if status == "recmsg" {
            continue;
        }
        let name = text(row, "filename").unwrap_or_default();
        let Some(Ok(file)) =
            text(row, "raw_msg").map(|message| ReceivedFile::read(&name, message.into_bytes()))
        else {
            read.files_unread += 1;
            continue;
        };
        let stands = match status.as_str() {
            "received" => KohaMessageStands::Applied,
            "new" if !ticked(row, "deleted") => KohaMessageStands::Waits,
            "new" => KohaMessageStands::Over,
            _ => {
                read.messages_halfway += 1;
                KohaMessageStands::Over
            }
        };
        read.files.push(KohaEdiFile {
            file,
            day: date(text(row, "transfer_date").as_deref()),
            account_code: numbered(row, "edi_acct").and_then(|id| codes.get(&id).cloned()),
            stands,
            basket: numbered(row, "basketno"),
        });
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use jiff::tz::TimeZone;

    use super::*;

    /// What the test Koha leaves of each (`tools/koha-parity/edifact_accounts.pl`).
    const ORACLE: &str = include_str!("../../tests/data/koha-edifact-accounts-oracle.tsv");

    /// The columns of a recorded row: each name, and its value without the quotes.
    fn cells(mut columns: &str) -> Vec<(&str, &str)> {
        let mut cells = Vec::new();
        while let Some((name, rest)) = columns.split_once('=') {
            let (value, rest) = match rest.strip_prefix('\'') {
                Some(quoted) => quoted.split_once('\'').unwrap(),
                None => rest.split_once(' ').unwrap_or((rest, "")),
            };
            cells.push((name.trim_start(), value));
            columns = rest;
        }
        cells
    }

    /// The rows of a kind recorded, each with its case, as the `INSERT`s of a dump. The name of
    /// another row goes as its number.
    fn recorded(kind: &str, table: &str, key: &str) -> (Vec<&'static str>, String) {
        recorded_in(ORACLE, kind, table, key)
    }

    fn recorded_in(
        oracle: &'static str,
        kind: &str,
        table: &str,
        key: &str,
    ) -> (Vec<&'static str>, String) {
        let (mut cases, mut text) = (Vec::new(), String::new());
        for line in oracle.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let [of, case, columns] = parts.as_slice() else {
                continue;
            };
            // The first account is there twice: as its page saves it, and then with its fund.
            if *of != kind || *case == "whole" {
                continue;
            }
            cases.push(*case);
            let cells = cells(columns);
            if text.is_empty() {
                let names: Vec<String> = (cells.iter())
                    .map(|(name, _)| format!("`{name}` text"))
                    .collect();
                let names = names.join(", ");
                writeln!(text, "CREATE TABLE `{table}` (`{key}` int, {names});").unwrap();
            }
            let values: Vec<String> = (cells.into_iter())
                .map(|cell| match cell {
                    (_, "NULL") => "NULL".to_owned(),
                    ("vendor_id", "um" | "the vendor") | ("file_transport_id", "password") => {
                        "1".to_owned()
                    }
                    ("vendor_id", "dois") | ("file_transport_id", "key") => "2".to_owned(),
                    ("vendor_id", "tres") | ("file_transport_id", "passive") => "3".to_owned(),
                    ("file_transport_id", "local") => "6".to_owned(),
                    ("shipment_budget", "FICTFRETE") | ("budget_id", "LIV") => "9".to_owned(),
                    (_, value) => format!("'{value}'"),
                })
                .collect();
            let (id, values) = (cases.len(), values.join(","));
            writeln!(text, "INSERT INTO `{table}` VALUES ({id},{values});").unwrap();
        }
        (cases, text)
    }

    fn read_with(preferences: &str) -> KohaEdi {
        let mut dump = "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);\n\
             CREATE TABLE `systempreferences` (`variable` text, `value` text);\n\
             INSERT INTO `systempreferences` VALUES ('EDIFACT','1')"
            .to_owned();
        dump.push_str(preferences);
        dump.push_str(";\n");
        for (kind, table, key) in [
            ("transport", "file_transports", "file_transport_id"),
            ("account", "vendor_edi_accounts", "id"),
            ("code", "edifact_ean", "ee_id"),
        ] {
            dump.push_str(&recorded(kind, table, key).1);
        }
        let day = jiff::civil::date(2027, 1, 2);
        crate::koha_migration::plan(dump.as_bytes(), day, &TimeZone::UTC)
            .unwrap()
            .edi
    }

    #[test]
    fn the_accounts_koha_saves_become_connections() {
        let read = read_with("");
        assert!(read.used && read.invoices_alone);
        let [whole, second, folder] = read.batch.connections.as_slice() else {
            panic!("{:?}", read.batch.connections);
        };
        assert_eq!((whole.vendor, whole.code.as_str()), (1, "5012340000001"));
        assert_eq!(
            (whole.kinds.as_slice(), whole.delivery_fund),
            (&EdiKind::ALL[..], Some(9))
        );
        assert_eq!(
            whole.orders,
            OrdersBy {
                go: OrdersGo::ForReal,
                number: OrderNumber::Name,
                sequence: Some(CopyPlace::Sublocation),
                sublocation: Some(CopyPlace::Collection),
                marks_answers: true,
            }
        );
        let server = whole.server.as_ref().unwrap();
        assert_eq!((server.kind, server.port), (ServerKind::Sftp, 22));
        assert_eq!(server.by, SecretKind::Password);
        assert_eq!(
            (server.takes_from.as_str(), server.puts_in.as_str()),
            ("/saida/", "/entrada/")
        );

        // Koha takes the first account of a vendor for its orders.
        assert!(ORACLE.contains("the account of the order of a vendor with two\twhole"));
        assert_eq!(second.orders.go, OrdersGo::No);
        assert_eq!(second.kinds, [EdiKind::Invoice]);
        let server = second.server.as_ref().unwrap();
        assert_eq!((server.port, server.by), (2222, SecretKind::Key));

        assert_eq!((folder.vendor, folder.given_by), (3, GivenBy::Vendor));
        assert_eq!((folder.description.as_str(), &folder.server), ("", &None));
        assert_eq!((read.by_folder, read.without_orders), (1, 1));
    }

    /// What the test Koha leaves of the accounts of MARC files
    /// (`tools/koha-parity/orders_marc_cron.pl`), and some it was not asked for.
    #[test]
    fn an_account_of_marc_files_becomes_a_rule() {
        let oracle = include_str!("../../tests/data/koha-marc-cron-oracle.tsv");
        let (cases, dump) = recorded_in(oracle, "account", "marc_order_accounts", "id");
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n{dump}\
             INSERT INTO `marc_order_accounts` (`id`,`vendor_id`,`budget_id`,`match_field`,\
             `match_value`,`matcher_id`,`basket_name_field`) VALUES\
             (51,'2',NULL,'020$a',NULL,'7','nada'),(52,NULL,NULL,NULL,NULL,NULL,NULL),\
             (53,'2',NULL,'nada','X',NULL,NULL);\n"
        );
        let day = jiff::civil::date(2027, 1, 2);
        let read = (crate::koha_migration::plan(dump.as_bytes(), day, &TimeZone::UTC))
            .unwrap()
            .edi;
        let rules = &read.batch.rules;
        let seen: Vec<_> = (rules.iter())
            .map(|one| {
                let rule = &one.rule;
                let looks = (rule.field.as_str(), rule.value.as_str());
                (looks, rule.name_field.as_str(), rule.finds)
            })
            .collect();
        assert_eq!(
            seen,
            [
                (("", ""), "", None),
                (("", ""), "", None),
                (("245$a", "Romance fictício"), "", None),
                (("245$a", "Guia"), "", None),
                (("999$z", "X"), "", None),
                (("", ""), "947$f", None),
                (("", ""), "999$z", None),
                (("", ""), "", Some(FindsBy::Isbn)),
            ]
        );
        let first = rules.first().unwrap();
        assert_eq!((first.vendor, first.fund), (1, Some(9)));
        assert_eq!(first.rule.description, "Ficticio as the page saves it");
        assert_eq!(rules.last().unwrap().rule.description, "MARC 51");
        assert_eq!(rules.last().unwrap().code(), "KOHA-MARC-51");
        assert_eq!((read.rules_left, read.folders.len()), (2, cases.len()));
    }

    #[test]
    fn an_account_that_no_message_finds_is_left_out() {
        let read = read_with("");
        // Koha takes the first account with the code of an invoice.
        assert!(ORACLE.contains("the account of an invoice with the code of two\twhole"));
        assert_eq!(
            read.left.into_iter().collect::<Vec<_>>(),
            [
                (EdiAccountLeft::NoCode, 1),
                (EdiAccountLeft::RepeatedCode, 1),
                (EdiAccountLeft::NothingTicked, 1),
            ]
        );
    }

    #[test]
    fn a_branch_has_one_code_and_no_code_is_twice() {
        let read = read_with("");
        let codes: Vec<_> = (read.batch.codes.iter())
            .map(|one| (one.branch.as_deref(), one.code.as_str()))
            .collect();
        assert_eq!(
            codes,
            [(None, "7890000000001"), (Some("FICTEDA"), "7890000000002")]
        );
        assert_eq!(read.codes_left, 2);
    }

    #[test]
    fn the_preferences_say_which_place_goes() {
        let read = read_with(
            ",('EdifactLSQ','ccode'),('EdifactLSL',''),('EdifactInvoiceImport','manual')",
        );
        let orders = read.batch.connections.first().unwrap().orders;
        assert_eq!(
            (orders.sequence, orders.sublocation),
            (Some(CopyPlace::Collection), None)
        );
        assert!(!read.invoices_alone);
    }

    #[test]
    fn each_server_koha_saves_is_read_or_left() {
        let (cases, dump) = recorded("transport", "file_transports", "file_transport_id");
        let dump = format!("CREATE TABLE `borrowers` (`borrowernumber` int);\n{dump}");
        let tables = crate::koha_migration::koha_sql::read(
            dump.as_bytes(),
            super::super::dump::KohaTables::default(),
        )
        .unwrap();
        let read: Vec<_> = sorted(&tables.rows, Table::FileServers)
            .into_iter()
            .map(|row| details(row).map(|one| (one.kind, one.by)))
            .collect();
        let expected = [
            ("password", Some((ServerKind::Sftp, SecretKind::Password))),
            ("key", Some((ServerKind::Sftp, SecretKind::Key))),
            (
                "passive",
                Some((ServerKind::FtpPassive, SecretKind::Password)),
            ),
            (
                "active",
                Some((ServerKind::FtpActive, SecretKind::Password)),
            ),
            // No user, and a folder of the server of Koha.
            ("nobody", None),
            ("local", None),
        ];
        assert_eq!(cases.into_iter().zip(read).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn what_koha_did_with_a_message_says_how_it_stands() {
        let quote = "UNA:+.? \\'UNB+UNOC:3+5012340000001:14+7890000000001:14+270101:1200+Q1\\'\
             UNH+1+QUOTES:D:96A:UN:EAN002\\'BGM+31C::28+COTA1+9\\'UNS+S\\'UNT+4+1\\'UNZ+1+Q1\\'";
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
             CREATE TABLE `edifact_messages` (`id` int, `message_type` varchar(10),
               `transfer_date` date, `edi_acct` int, `status` mediumtext, `basketno` int,
               `raw_msg` longtext, `filename` mediumtext, `deleted` tinyint(1));
             INSERT INTO `edifact_messages` VALUES
               (1,'QUOTE','2026-12-01',NULL,'received',5,'{quote}','a.CEQ',0),
               (2,'QUOTE','2026-12-01',NULL,'recmsg',6,'','a.CEQ_2',0),
               (3,'QUOTE','2026-12-02',NULL,'new',NULL,'{quote}','b.CEQ',0),
               (4,'QUOTE','2026-12-02',NULL,'new',NULL,'{quote}','c.CEQ',1),
               (5,'QUOTE','2026-12-03',NULL,'processing',NULL,'{quote}','d.CEQ',0),
               (6,'INVOICE','2026-12-03',NULL,'new',NULL,'nada','e.CEI',0),
               (7,'ORDERS','2026-12-03',NULL,'sent',5,'UNA','f.CEP',0);"
        );
        let day = jiff::civil::date(2027, 1, 2);
        let read = crate::koha_migration::plan(dump.as_bytes(), day, &TimeZone::UTC)
            .unwrap()
            .edi;
        let stand: Vec<_> = (read.files.iter())
            .map(|one| (one.file.name.as_str(), one.stands, one.basket))
            .collect();
        assert_eq!(
            stand,
            [
                ("a.CEQ", KohaMessageStands::Applied, Some(5)),
                ("b.CEQ", KohaMessageStands::Waits, None),
                ("c.CEQ", KohaMessageStands::Over, None),
                ("d.CEQ", KohaMessageStands::Over, None),
            ]
        );
        assert_eq!(read.files[0].day, Some(jiff::civil::date(2026, 12, 1)));
        assert_eq!(read.files[0].file.messages.len(), 1);
        assert_eq!(
            (read.files_unread, read.messages_halfway, read.orders_sent),
            (1, 1, 1)
        );
    }
}
