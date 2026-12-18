// SPDX-License-Identifier: GPL-3.0-or-later
//! Late orders and claims against Koha's own code (docs/specs/acquisitions/late-orders.md,
//! item 16): `tools/koha-parity/late_orders.pl` made fictional vendors, baskets and lines
//! on the oracle and recorded in `data/koha-late-orders-oracle.tsv` the lines
//! `filter_by_lates` returns for some delays and windows, the vendors `lateorders.pl`
//! offers, the addresses of each `SendAlerts('claimacquisition')` e-mail, its refusals, and
//! the `aqorders_claims` rows after claiming. Days are offsets from the day of the run, so
//! Elzevir replays it on a fixed day: it makes the same vendors, baskets and lines and must
//! list the same lines with the same expected dates, offer the same vendors, send to the
//! same contacts, refuse the same claims and record the same claims. The sender is not
//! compared here: it is configuration (`[acquisitions] orders_from`), checked by the claims
//! page's own test.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions and lookups fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::late_orders::{
    LateOrderCommand, LateOrderOutput, LateOrderRefusal, LateOrders, LateQuery, OrderClaim,
    WaitingLine, prepare_claim,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors};
use elzevir_domain::acquisitions::late_order::{Delay, Window};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan;
use jiff::civil::{Date, date};
use rusqlite::Connection;

const RECORDING: &str = include_str!("data/koha-late-orders-oracle.tsv");
const TODAY: Date = date(2027, 3, 10);

/// The day `offset` days from the replayed run.
fn day(offset: i64) -> Date {
    TODAY.checked_add(offset.days()).unwrap()
}

/// An offset as the recording writes it, `None` when empty.
fn offset(field: &str) -> Option<i64> {
    (!field.is_empty()).then(|| field.parse().unwrap())
}

/// The offset of `day` from the replayed run.
fn offset_of(day: Date) -> i64 {
    i64::from((day - TODAY).get_days())
}

/// A vendor as the script made it.
struct KohaVendor {
    key: String,
    name: String,
    active: bool,
    delivery_days: Option<u16>,
    contacts: Vec<Contact>,
}

/// A line of a list as Koha's page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    closed: Option<i64>,
    expected: Option<i64>,
    ordered: u32,
    received: u32,
    claims: usize,
    last_claim: Option<i64>,
}

/// One claim the script tried, in order: its stage, vendor key and line keys.
struct KohaClaim {
    stage: String,
    vendor: String,
    lines: Vec<String>,
    refused: Option<String>,
}

#[derive(Default)]
struct Recording {
    vendors: Vec<KohaVendor>,
    /// Key, vendor key, closed days ago, standing.
    baskets: Vec<(String, String, Option<i64>, bool)>,
    /// Key, basket key, status, ordered, received, own expected day.
    lines: Vec<(String, String, String, u32, u32, Option<i64>)>,
    /// Name, delay, first day, last day.
    lists: Vec<(String, u16, Option<i64>, Option<i64>)>,
    offered: BTreeMap<(String, String), BTreeSet<String>>,
    listed: BTreeMap<(String, String), BTreeMap<String, Listed>>,
    /// Stage: To, Cc.
    mails: BTreeMap<String, (String, String)>,
    claims: Vec<KohaClaim>,
    /// Line key: the offset of each claim.
    claimed: BTreeMap<String, Vec<i64>>,
}

fn flag(field: &str) -> bool {
    field == "1"
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for row in RECORDING.lines().filter(|row| !row.starts_with('#')) {
        let fields: Vec<&str> = row.split('\t').collect();
        let field = |index: usize| fields.get(index).copied().unwrap_or("");
        match field(0) {
            "list" => recording.lists.push((
                field(1).to_owned(),
                field(2).parse().unwrap(),
                offset(field(3)),
                offset(field(4)),
            )),
            "vendor" => recording.vendors.push(KohaVendor {
                key: field(1).to_owned(),
                name: field(2).to_owned(),
                active: flag(field(3)),
                delivery_days: (!field(4).is_empty()).then(|| field(4).parse().unwrap()),
                contacts: Vec::new(),
            }),
            "contact" => {
                let vendor = recording
                    .vendors
                    .iter_mut()
                    .find(|vendor| vendor.key == field(1))
                    .unwrap();
                vendor.contacts.push(Contact {
                    name: field(2).to_owned(),
                    email: field(3).to_owned(),
                    acquisitions_claims: flag(field(4)),
                    acquisitions_primary: flag(field(5)),
                    ..Contact::default()
                });
            }
            "basket" => recording.baskets.push((
                field(1).to_owned(),
                field(2).to_owned(),
                offset(field(3)),
                flag(field(4)),
            )),
            "line" => recording.lines.push((
                field(1).to_owned(),
                field(2).to_owned(),
                field(3).to_owned(),
                field(4).parse().unwrap(),
                field(5).parse().unwrap(),
                offset(field(6)),
            )),
            "offered" => {
                recording
                    .offered
                    .entry((field(1).to_owned(), field(2).to_owned()))
                    .or_default()
                    .insert(field(3).to_owned());
            }
            "listed" => {
                let closed = offset(field(4));
                let calculated = offset(field(5));
                let own = offset(field(6));
                recording
                    .listed
                    .entry((field(1).to_owned(), field(2).to_owned()))
                    .or_default()
                    .insert(
                        field(3).to_owned(),
                        Listed {
                            closed,
                            // Koha's calculated date ignores the line's own; the page and
                            // the window take the own one first (item 3).
                            expected: own.or(calculated),
                            ordered: field(7).parse().unwrap(),
                            received: field(8).parse().unwrap(),
                            claims: field(9).parse().unwrap(),
                            last_claim: offset(field(10)),
                        },
                    );
            }
            "mail" => {
                recording.mails.insert(
                    field(1).to_owned(),
                    (field(3).to_owned(), field(4).to_owned()),
                );
            }
            "claimed" | "refused" => recording.claims.push(KohaClaim {
                stage: field(1).to_owned(),
                vendor: field(2).to_owned(),
                lines: field(3).split_whitespace().map(str::to_owned).collect(),
                refused: (field(0) == "refused").then(|| field(4).to_owned()),
            }),
            "claims" => {
                recording.claimed.insert(
                    field(2).to_owned(),
                    fields
                        .iter()
                        .skip(3)
                        .map(|day| day.parse().unwrap())
                        .collect(),
                );
            }
            _ => {}
        }
    }
    recording
}

fn account(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([permission, Permission::StaffInterface]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

/// Elzevir's library with the recording's vendors, baskets and lines.
struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    receiver: StaffId,
    vendors: BTreeMap<String, VendorId>,
    lines: BTreeMap<String, LineId>,
}

impl Library {
    fn line_key(&self, id: LineId) -> String {
        self.lines
            .iter()
            .find(|(_, line)| **line == id)
            .map(|(key, _)| key.clone())
            .unwrap()
    }

    fn vendor_key(&self, id: VendorId) -> String {
        self.vendors
            .iter()
            .find(|(_, vendor)| **vendor == id)
            .map(|(key, _)| key.clone())
            .unwrap()
    }

    fn lines_of(&self, keys: &[String]) -> Vec<LineId> {
        keys.iter().map(|key| self.lines[key]).collect()
    }
}

fn library(recording: &Recording) -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let keeper = account(&store, "fornecedores", Permission::Vendors);
    let receiver = account(&store, "recebimento", Permission::ReceiveOrders);
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO works (id, title) VALUES (1, 'Livro fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Livro fictício');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Fictício', '2020-01-01', '2099-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'FICT', 'fict', 'Fundo fictício', 0, 'anyone');",
        )
        .unwrap();
    let mut vendors = BTreeMap::new();
    for vendor in &recording.vendors {
        let added = Vendors::change(
            &store,
            keeper,
            VendorCommand::Add(Vendor {
                name: vendor.name.clone(),
                active: vendor.active,
                notes: String::new(),
                contacts: vendor.contacts.clone(),
                purchasing: Purchasing {
                    delivery_days: vendor.delivery_days,
                    ..Purchasing::new_vendor()
                },
            }),
        )
        .unwrap();
        let VendorOutput::Saved { id, .. } = added else {
            panic!("expected a vendor, got {added:?}")
        };
        vendors.insert(vendor.key.clone(), id);
    }
    let mut baskets = BTreeMap::new();
    for (id, (key, vendor, closed, standing)) in (1_i64..).zip(&recording.baskets) {
        connection
            .execute(
                "INSERT INTO baskets (id, vendor_id, name, standing, created_on, closed_on)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    id,
                    vendors[vendor].0,
                    format!("Cesta {key}"),
                    standing,
                    day(-30).to_string(),
                    closed.map(|days| day(-days).to_string())
                ],
            )
            .unwrap();
        baskets.insert(key.clone(), id);
    }
    let mut lines = BTreeMap::new();
    for (id, (key, basket, status, ordered, received, own)) in (1_i64..).zip(&recording.lines) {
        let amount = 20_000_000_i64;
        connection
            .execute(
                "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity,
                     received, rate, list_includes_tax, list_price, discount, tax_rate, retail,
                     replacement, estimated, unit, retail_tax_included, retail_tax_excluded,
                     estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                     unit_tax_excluded, tax_value, delivery_on, status, created_on)
                 VALUES (?1, ?2, 10, 1, ?3, ?4, 100000, 1, ?5, 0, 0, ?5, ?5, ?5, ?5, ?5, ?5,
                     ?5, ?5, ?5, ?5, 0, ?6, ?7, ?8)",
                rusqlite::params![
                    id,
                    baskets[basket],
                    ordered,
                    received,
                    amount,
                    own.map(|days| day(days).to_string()),
                    status,
                    day(-30).to_string()
                ],
            )
            .unwrap();
        lines.insert(key.clone(), LineId(id));
    }
    Library {
        _dir: dir,
        store,
        receiver,
        vendors,
        lines,
    }
}

/// What Elzevir lists and offers for one of the recording's lists.
fn listed(
    library: &Library,
    delay: u16,
    from: Option<i64>,
    to: Option<i64>,
) -> (BTreeSet<String>, BTreeMap<String, Listed>) {
    let list = library
        .store
        .late_lines(&LateQuery {
            delay: Delay::days(delay).unwrap(),
            window: Window::new(from.map(day), to.map(day)).unwrap(),
            vendor: None,
            today: TODAY,
        })
        .unwrap();
    let offered = list
        .vendors
        .iter()
        .map(|vendor| library.vendor_key(vendor.vendor))
        .collect();
    let lines = list
        .lines
        .iter()
        .map(|line| (library.line_key(line.line), shown(line)))
        .collect();
    (offered, lines)
}

fn shown(line: &WaitingLine) -> Listed {
    Listed {
        closed: line.wait.closed_on.map(offset_of),
        expected: line.expected_on().map(offset_of),
        ordered: line.wait.quantity,
        received: line.wait.received,
        claims: line.claims.len(),
        last_claim: line.claims.iter().max().copied().map(offset_of),
    }
}

fn check_lists(library: &Library, recording: &Recording, stage: &str) {
    let mut compared = 0;
    for (name, delay, from, to) in &recording.lists {
        let key = (stage.to_owned(), name.clone());
        let Some(koha_lines) = recording.listed.get(&key) else {
            continue;
        };
        let (offered, lines) = listed(library, *delay, *from, *to);
        assert_eq!(
            offered, recording.offered[&key],
            "vendors offered, {stage} {name}"
        );
        assert_eq!(&lines, koha_lines, "lines listed, {stage} {name}");
        compared += 1;
    }
    assert!(compared > 0, "the recording has lists {stage}");
}

#[test]
fn late_lists_match_koha_s_filter_by_lates() {
    let recording = recording();
    let library = library(&recording);
    assert_eq!(recording.lists.len(), 10);
    check_lists(&library, &recording, "before");
}

#[test]
fn claims_go_to_koha_s_recipients_and_are_recorded_as_koha_records_them() {
    let recording = recording();
    let library = library(&recording);
    assert_eq!(recording.claims.len(), 6);
    for claim in &recording.claims {
        let stage = claim.stage.as_str();
        let ticked = library.lines_of(&claim.lines);
        let waiting = library.store.waiting_lines().unwrap();
        let prepared = if claim.vendor.is_empty() {
            // Koha's `no_order_selected` comes before any vendor is read.
            let vendor = library.vendors.values().next().copied().unwrap();
            let stored = library.store.vendor(vendor).unwrap().unwrap();
            prepare_claim(&stored, &ticked, &waiting)
        } else {
            let stored = library
                .store
                .vendor(library.vendors[&claim.vendor])
                .unwrap()
                .unwrap();
            prepare_claim(&stored, &ticked, &waiting)
        };
        match (claim.refused.as_deref(), prepared) {
            (Some("no_order_selected"), Err(LateOrderRefusal::Empty))
            | (Some("no_email"), Err(LateOrderRefusal::NoClaimsContact)) => {
                assert!(!recording.mails.contains_key(stage), "{stage} sent nothing");
            }
            (None, Ok(prepared)) => {
                let (to, copies) = &recording.mails[stage];
                assert_eq!(&prepared.to.email, to, "{stage} To");
                let ours: Vec<&str> = prepared.copies.iter().map(|c| c.email.as_str()).collect();
                assert_eq!(&ours.join(", "), copies, "{stage} Cc");
                let recorded = library.store.change_late_orders(
                    library.receiver,
                    LateOrderCommand::Claim(OrderClaim {
                        vendor: library.vendors[&claim.vendor],
                        lines: ticked,
                        today: TODAY,
                    }),
                );
                assert!(
                    matches!(recorded, Ok(LateOrderOutput::Claimed(_))),
                    "{stage} recorded: {recorded:?}"
                );
            }
            (koha, ours) => panic!("{stage}: Koha {koha:?}, Elzevir {ours:?}"),
        }
    }
    let claimed: BTreeMap<String, Vec<i64>> = library
        .store
        .waiting_lines()
        .unwrap()
        .into_iter()
        .filter(|line| !line.claims.is_empty())
        .map(|line| {
            let days = line.claims.iter().copied().map(offset_of).collect();
            (library.line_key(line.line), days)
        })
        .collect();
    assert_eq!(claimed, recording.claimed, "claims recorded");
    check_lists(&library, &recording, "after");
}
