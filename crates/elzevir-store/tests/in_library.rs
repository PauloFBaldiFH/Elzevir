// SPDX-License-Identifier: GPL-3.0-or-later
//! Loans and uses inside the library through the real store: on-site checkout
//! (docs/specs/circulation/checkout.md, items 19 to 23) and in-house use
//! (docs/specs/circulation/check-in.md, items 10 to 13).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::{
    CheckedIn, CheckedOut, CheckinRequest, CheckoutRefusal, CheckoutRequest, RenewRefusal,
    RenewRequest,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::reports::{CirculationLine, Period, ReportReader};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationFile;
use elzevir_domain::renewal::RenewalRefusal;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const AT: &str = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

struct Library {
    store: ElzevirStore,
    central: BranchId,
    category: PatronCategoryId,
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
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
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
    let library = Library {
        central: branch("Central"),
        store,
        category,
        instance,
    };
    let values = [
        ("maxissueqty", "5"),
        ("maxonsiteissueqty", "1"),
        ("renewalsallowed", "2"),
        ("issuelength", "14"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    )
    .unwrap();
    library
}

impl Library {
    fn item(&self, barcode: &str, branch: &str, call_number: &str, status: ItemStatus) {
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
                    home_branch: branch.to_owned(),
                    holding_branch: branch.to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: Some(call_number.to_owned()),
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status,
                    acquired_on: None,
                    notes: ItemNotes::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn patron(&self, cardnumber: &str, surname: &str) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: surname.to_owned(),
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
                branch: self.central,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patron
    }

    fn lend(
        &self,
        patron: PatronId,
        barcode: &str,
        on_site: bool,
    ) -> Result<CheckedOut, CheckoutRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                at: AT.parse().unwrap(),
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(done))) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkout(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// The same library, its store opened again with `circulation` as its file values.
    fn with_file(self, dir: &tempfile::TempDir, circulation: CirculationFile) -> Self {
        self.store.shutdown().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig {
                circulation,
                ..StoreConfig::default()
            },
            ElzevirHandler,
        )
        .unwrap();
        Self { store, ..self }
    }

    fn give_back(&self, barcode: &str) -> CheckedIn {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.central,
                at: "2026-11-20T16:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
                returned: None,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => done,
            other => panic!("{other:?}"),
        }
    }

    fn renew(&self, barcode: &str) -> Result<(), RenewRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
                barcode: barcode.to_owned(),
                override_limit: false,
                exception: None,
                desk: None,
                at: "2026-11-20T15:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
                by_patron: None,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::Renewed(_))) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_on_site_loan_is_due_at_the_end_of_the_day_and_not_renewed() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode, "B1", "869.3 A474d", ItemStatus::default());
    }
    let patron = library.patron("000123", "Silva");

    let on_site = library.lend(patron, "0001", true).unwrap();
    assert_eq!(
        on_site.due.to_string(),
        "2026-11-20T23:59:00-03:00[America/Sao_Paulo]"
    );
    let regular = library.lend(patron, "0002", false).unwrap();
    assert_eq!(regular.due.date(), date(2026, 12, 4));

    assert_eq!(
        library.renew("0001"),
        Err(RenewRefusal::Refused(RenewalRefusal::OnSite))
    );
    assert_eq!(library.renew("0002"), Ok(()));
}

#[test]
fn on_site_loans_count_against_their_own_limit() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode, "B1", "869.3 A474d", ItemStatus::default());
    }
    let patron = library.patron("000123", "Silva");
    library.lend(patron, "0001", true).unwrap();

    let refusal = library.lend(patron, "0002", true).unwrap_err();
    assert!(
        format!("{refusal:?}").contains("OnSiteCheckouts"),
        "{refusal:?}"
    );
    library.lend(patron, "0002", false).unwrap();
}

#[test]
fn a_checkin_of_an_item_not_on_loan_records_an_in_house_use() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for barcode in ["0001", "0002"] {
        library.item(barcode, "B1", "869.3 A474d", ItemStatus::default());
    }
    let patron = library.patron("000123", "Silva");
    library.lend(patron, "0002", false).unwrap();

    assert!(!library.give_back("0001").local_use);
    let library = library.with_file(
        &dir,
        CirculationFile {
            record_local_use: Some(true),
            ..CirculationFile::default()
        },
    );
    assert!(library.give_back("0001").local_use);
    // Ending a loan is a return, not a use, even with the setting on.
    let back = library.give_back("0002");
    assert!(!back.local_use);
    assert_eq!(back.patron, Some(patron));

    let day = Period::new(date(2026, 11, 20), date(2026, 11, 20)).unwrap();
    assert_eq!(
        library.store.circulation(day).unwrap(),
        [
            CirculationLine {
                branch_id: library.central,
                branch: "Central".to_owned(),
                category: Some("Adulto".to_owned()),
                checkouts: 1,
                returns: 1,
                local_uses: 0,
            },
            CirculationLine {
                branch_id: library.central,
                branch: "Central".to_owned(),
                category: None,
                checkouts: 0,
                returns: 0,
                local_uses: 1,
            },
        ]
    );
    let next = Period::new(date(2026, 11, 21), date(2026, 11, 30)).unwrap();
    assert_eq!(library.store.circulation(next).unwrap(), []);
}
