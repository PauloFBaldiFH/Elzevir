// SPDX-License-Identifier: GPL-3.0-or-later
//! The statuses of the Items of a list, changed by the circulation rules, and their
//! loans marked returned (docs/specs/catalog/item-batches.md, items 15 to 18), with the
//! proof against Koha's recording (item 39, part a2).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::item_list::{ItemListChange, ItemResult, ListColumn, ListLoans, ListSet};
use elzevir_app::item_status::{ItemStatusChanged, LostFound};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn moment(at: &str) -> Zoned {
    format!("{at}[America/Sao_Paulo]").parse().unwrap()
}

/// A library with one branch, one policy, one patron and one record.
struct Library {
    store: ElzevirStore,
    branch: BranchId,
    patron: PatronId,
    instance: InstanceId,
}

fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    Library {
        store,
        branch,
        patron,
        instance,
    }
}

impl Library {
    /// A new Item with this barcode and replacement price.
    fn item(&self, barcode: &str, replacement_price: Option<Money>) -> ItemId {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "B1".to_owned(),
                    holding_branch: "B1".to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
        ItemId(self.read(&format!("SELECT id FROM items WHERE barcode = '{barcode}'")))
    }

    fn rules(&self, values: &[(&str, &str)]) {
        let values = values
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect();
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values,
            })),
        )
        .unwrap();
    }

    fn lend(&self, barcode: &str, at: &str) {
        let Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_))) = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: self.patron,
                barcode: barcode.to_owned(),
                desk: self.branch,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: moment(at),
            })),
        ) else {
            panic!("not lent");
        };
    }

    /// The outcome of each Item of a list change made at `at`.
    fn batch(&self, items: &[ItemId], set: Vec<ListSet>, at: &str) -> Vec<ItemResult> {
        self.run(ItemListChange::new(items.to_vec(), set, moment(at)).unwrap())
    }

    /// The outcome of each Item of a list change that also marks the loans returned.
    fn returns(&self, items: &[ItemId], set: Vec<ListSet>, at: &str) -> Vec<ItemResult> {
        let change =
            ItemListChange::with_loans(items.to_vec(), set, ListLoans::MarkedReturned, moment(at))
                .unwrap();
        self.run(change)
    }

    fn run(&self, change: ItemListChange) -> Vec<ItemResult> {
        let Ok(WriteOutput::Catalog(CatalogOutput::ItemListChanged(outcomes))) = submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::ChangeItemList(Box::new(change))),
        ) else {
            panic!("not a list change");
        };
        outcomes.into_iter().map(|outcome| outcome.result).collect()
    }

    fn read<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }
}

fn changed(columns: &[ListColumn], circulation: ItemStatusChanged) -> ItemResult {
    ItemResult::Changed {
        columns: columns.to_vec(),
        circulation,
        returned: false,
    }
}

#[test]
fn a_batch_loses_an_item_on_loan_once_and_finds_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let on_loan = library.item("0001", Some(Money(4500)));
    let shelved = library.item("0002", Some(Money(3000)));
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("lost_item_processing_fee", "3.00"),
    ]);
    library.lend("0001", "2026-11-19T10:00:00-03:00");
    let items = [on_loan, shelved];
    let debits = "SELECT count(*) FROM account_lines WHERE debit_type IS NOT NULL";

    // Item 16: the Item on loan charges its patron and its loan ends; the one on the
    // shelf only changes its status.
    let lost = library.batch(&items, vec![ListSet::Lost(1)], "2026-11-30T10:00:00-03:00");
    assert_eq!(
        lost,
        [
            changed(
                &[ListColumn::Lost],
                ItemStatusChanged {
                    // In the order the desk charges them.
                    charged: vec![
                        (DebitType::Processing, Money(300)),
                        (DebitType::Lost, Money(4500))
                    ],
                    loan_ended: true,
                    ..ItemStatusChanged::default()
                }
            ),
            changed(&[ListColumn::Lost], ItemStatusChanged::default()),
        ]
    );
    assert_eq!(library.read::<i64>("SELECT count(*) FROM loans"), 0);
    assert_eq!(library.read::<i64>(debits), 2);
    let lost_on = format!("SELECT lost_on FROM items WHERE id = {}", on_loan.0);
    let since: String = library.read(&lost_on);
    assert!(since.starts_with("2026-11-30T10:00:00"), "{since}");

    // Edge case 7: the same batch again changes nothing and charges nothing.
    let again = library.batch(&items, vec![ListSet::Lost(1)], "2026-12-01T10:00:00-03:00");
    assert_eq!(again, [ItemResult::Unchanged, ItemResult::Unchanged]);
    // Another lost number: Koha's batch calls `LostItem` only from 0, so nothing more
    // happens and the moment of the loss stays.
    let other = library.batch(&items, vec![ListSet::Lost(2)], "2026-12-02T10:00:00-03:00");
    assert_eq!(
        other,
        [
            changed(&[ListColumn::Lost], ItemStatusChanged::default()),
            changed(&[ListColumn::Lost], ItemStatusChanged::default()),
        ]
    );
    assert_eq!(library.read::<i64>(debits), 2);
    assert_eq!(library.read::<String>(&lost_on), since);

    // Back to 0: found by the rules of the Item's branch (lost-items.md, items 9 to 15).
    let found = library.batch(&items, vec![ListSet::Lost(0)], "2026-12-03T10:00:00-03:00");
    let ItemResult::Changed { circulation, .. } = &found[0] else {
        panic!("not changed: {found:?}");
    };
    assert_eq!(
        circulation.found,
        LostFound {
            lost_refunded: Some(Money(4500)),
            processing_refunded: Some(Money(300)),
            ..LostFound::default()
        }
    );
    assert_eq!(
        found[1],
        changed(&[ListColumn::Lost], ItemStatusChanged::default())
    );
    assert_eq!(library.read::<Option<String>>(&lost_on), None);
}

#[test]
fn the_other_statuses_keep_their_moment_and_lose_it_at_0() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let item = library.item("0001", None);
    let set = vec![
        ListSet::Damaged(1),
        ListSet::Withdrawn(2),
        ListSet::NotForLoan(3),
        ListSet::Restricted(1),
    ];
    assert_eq!(
        library.batch(&[item], set, "2026-11-30T10:00:00-03:00"),
        [changed(
            &[
                ListColumn::Damaged,
                ListColumn::Withdrawn,
                ListColumn::NotForLoan,
                ListColumn::Restricted
            ],
            ItemStatusChanged::default()
        )]
    );
    let row = format!(
        "SELECT damaged || withdrawn || not_for_loan || restricted || ' '
                || substr(damaged_on, 1, 10) || ' ' || substr(withdrawn_on, 1, 10)
         FROM items WHERE id = {}",
        item.0
    );
    assert_eq!(library.read::<String>(&row), "1231 2026-11-30 2026-11-30");
    let version = format!("SELECT row_version FROM items WHERE id = {}", item.0);
    let before: i64 = library.read(&version);
    // A later damage number keeps the first moment; withdrawn back to 0 clears its own.
    library.batch(
        &[item],
        vec![ListSet::Damaged(2), ListSet::Withdrawn(0)],
        "2026-12-05T10:00:00-03:00",
    );
    let row = format!(
        "SELECT substr(damaged_on, 1, 10) || ' ' || coalesce(withdrawn_on, 'none')
         FROM items WHERE id = {}",
        item.0
    );
    assert_eq!(library.read::<String>(&row), "2026-11-30 none");
    assert_eq!(library.read::<i64>(&version), before + 1);
}

fn charge_overdues(library: &Library, at: &str) {
    let Ok(WriteOutput::Circulation(CirculationOutput::OverduesCharged(_))) = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChargeOverdues { at: moment(at) }),
    ) else {
        panic!("overdues not charged");
    };
}

#[test]
fn marking_items_returned_ends_their_loans_with_no_checkin() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let late = library.item("0001", Some(Money(4500)));
    let other = library.item("0002", Some(Money(3000)));
    let shelved = library.item("0003", None);
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
    ]);
    library.lend("0001", "2026-11-19T10:00:00-03:00");
    library.lend("0002", "2026-11-19T10:00:00-03:00");
    charge_overdues(&library, "2026-11-28T10:00:00-03:00");
    let fine = format!(
        "SELECT status || ' ' || amount FROM account_lines WHERE item_id = {}",
        late.0
    );
    assert_eq!(library.read::<String>(&fine), "UNRETURNED 100");

    // Item 18: only the loan changes; the Item on the shelf has nothing to return.
    let returned = library.returns(&[late, shelved], vec![], "2026-11-30T10:00:00-03:00");
    assert_eq!(
        returned,
        [
            ItemResult::Changed {
                columns: Vec::new(),
                circulation: ItemStatusChanged::default(),
                returned: true,
            },
            ItemResult::Unchanged,
        ]
    );
    let loans = "SELECT group_concat(item_id) FROM loans";
    assert_eq!(library.read::<String>(loans), other.0.to_string());
    let row = format!(
        "SELECT substr(returned_at, 1, 16) || ' ' || (return_branch_id = {})
         FROM returned_loans WHERE item_id = {}",
        library.branch.0, late.0
    );
    assert_eq!(library.read::<String>(&row), "2026-11-30T10:00 1");
    // Koha's `MarkIssueReturned` neither calculates nor closes the fine, and the daily
    // run no longer sees a loan to grow it from.
    charge_overdues(&library, "2026-12-02T10:00:00-03:00");
    assert_eq!(library.read::<String>(&fine), "UNRETURNED 100");

    // A loss in the same change ends the loan first, so there is nothing left to return.
    let lost = library.returns(
        &[other],
        vec![ListSet::Lost(1)],
        "2026-12-03T10:00:00-03:00",
    );
    let [
        ItemResult::Changed {
            columns,
            circulation,
            returned,
        },
    ] = lost.as_slice()
    else {
        panic!("not changed: {lost:?}");
    };
    assert_eq!(columns, &[ListColumn::Lost]);
    assert!(circulation.loan_ended);
    assert!(!returned);
    assert_eq!(library.read::<i64>("SELECT count(*) FROM loans"), 0);
}

/// One step of the recording of Koha's batch (`tools/koha-parity/item_batch_status.pl`).
#[derive(Default)]
struct RecordedStep {
    name: String,
    barcodes: Vec<String>,
    set: Vec<ListSet>,
    returned: bool,
    /// Barcode, modified, itemlost, damaged, on loan, ended loans.
    items: Vec<(String, bool, i64, i64, i64, i64)>,
    /// Barcode, type, amount, outstanding, status: every account line after the step.
    lines: Vec<String>,
    modified_fields: usize,
}

fn recorded_steps() -> Vec<RecordedStep> {
    let text = include_str!("data/koha-item-batch-status-oracle.tsv");
    let mut steps: Vec<RecordedStep> = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["step", name, barcodes, change, returned] => steps.push(RecordedStep {
                name: (*name).to_owned(),
                barcodes: barcodes.split(' ').map(str::to_owned).collect(),
                set: change
                    .split(';')
                    .filter(|pair| !pair.is_empty())
                    .map(|pair| match pair.split_once('=').unwrap() {
                        ("itemlost", number) => ListSet::Lost(number.parse().unwrap()),
                        ("damaged", number) => ListSet::Damaged(number.parse().unwrap()),
                        other => panic!("not recorded: {other:?}"),
                    })
                    .collect(),
                returned: *returned == "1",
                ..RecordedStep::default()
            }),
            ["item", _, barcode, modified, lost, damaged, on_loan, ended] => {
                steps.last_mut().unwrap().items.push((
                    (*barcode).to_owned(),
                    *modified == "1",
                    lost.parse().unwrap(),
                    damaged.parse().unwrap(),
                    on_loan.parse().unwrap(),
                    ended.parse().unwrap(),
                ));
            }
            ["line", _, rest @ ..] => steps.last_mut().unwrap().lines.push(rest.join("\t")),
            ["done", _, modified, errors] => {
                assert_eq!(*errors, "0", "Koha's batch had errors");
                steps.last_mut().unwrap().modified_fields = modified.parse().unwrap();
            }
            other => panic!("not a recorded line: {other:?}"),
        }
    }
    steps
}

/// Item 39, part a2: the steps Koha's `batch_update` took on the oracle's copy, replayed
/// on the same fictional Items, end with the same statuses, loans and account lines.
#[test]
fn the_status_batches_match_the_oracle() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    // As the recorder makes them: barcode, replacement price, lent.
    let mut items = std::collections::HashMap::new();
    for (barcode, price, lent) in [
        ("FICT-L01", 4500, true),
        ("FICT-L02", 3000, false),
        ("FICT-R01", 2000, true),
        ("FICT-R02", 2000, false),
        ("FICT-R03", 2500, true),
        ("FICT-R04", 2500, true),
    ] {
        items.insert(barcode, (library.item(barcode, Some(Money(price))), lent));
    }
    library.rules(&[
        ("maxissueqty", "10"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
        ("lost_item_processing_fee", "3.00"),
    ]);
    // Due on the 26th; two days late at 0.50 a day, as the recorder's fines.
    for barcode in ["FICT-L01", "FICT-R01", "FICT-R03", "FICT-R04"] {
        library.lend(barcode, "2026-11-19T10:00:00-03:00");
    }
    charge_overdues(&library, "2026-11-28T10:00:00-03:00");
    let lines_sql = format!(
        "SELECT coalesce(i.barcode, '') || char(9) || coalesce(a.debit_type, a.credit_type)
                || char(9) || printf('%.2f', a.amount / 100.0)
                || char(9) || printf('%.2f', a.outstanding / 100.0)
                || char(9) || coalesce(a.status, '')
         FROM account_lines a LEFT JOIN items i ON i.id = a.item_id
         WHERE a.patron_id = {} ORDER BY a.id",
        library.patron.0
    );
    let steps = recorded_steps();
    assert_eq!(steps.len(), 7);
    for (hour, step) in (10..).zip(&steps) {
        let listed: Vec<ItemId> = step.barcodes.iter().map(|b| items[b.as_str()].0).collect();
        let loans = if step.returned {
            ListLoans::MarkedReturned
        } else {
            ListLoans::Kept
        };
        let at = moment(&format!("2026-11-30T{hour}:00:00-03:00"));
        let results = library
            .run(ItemListChange::with_loans(listed.clone(), step.set.clone(), loans, at).unwrap());
        let mut modified_fields = 0;
        for ((barcode, modified, lost, damaged, on_loan, ended), (item, result)) in
            step.items.iter().zip(listed.iter().zip(&results))
        {
            let changed = match result {
                ItemResult::Changed {
                    columns, returned, ..
                } => {
                    modified_fields += columns.len() + usize::from(*returned);
                    true
                }
                ItemResult::Unchanged => false,
                other => panic!("{}: {barcode} {other:?}", step.name),
            };
            assert_eq!(changed, *modified, "{}: {barcode} modified", step.name);
            let state = format!(
                "SELECT lost, damaged,
                        (SELECT count(*) FROM loans WHERE item_id = items.id),
                        (SELECT count(*) FROM returned_loans WHERE item_id = items.id)
                 FROM items WHERE id = {}",
                item.0
            );
            let read: (i64, i64, i64, i64) = library
                .store
                .readers()
                .read(|c| {
                    c.query_row(&state, [], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })
                })
                .unwrap();
            assert_eq!(
                read,
                (*lost, *damaged, *on_loan, *ended),
                "{}: {barcode} lost, damaged, on loan, ended loans",
                step.name
            );
        }
        assert_eq!(modified_fields, step.modified_fields, "{}", step.name);
        let lines: Vec<String> = library
            .store
            .readers()
            .read(|c| {
                let mut statement = c.prepare(&lines_sql)?;
                let rows = statement.query_map([], |row| row.get(0))?;
                rows.collect()
            })
            .unwrap();
        assert_eq!(lines, step.lines, "{}: account lines", step.name);
    }
}
