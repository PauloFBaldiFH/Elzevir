// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of the enrolments about to end, through the real store
//! (docs/specs/circulation/expiry-notices.md, items 17 to 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::enrolments_ending::{ENDING_PAGE, EndingFilter, EndingOrder, EndingReader};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::{Date, date};

/// The day the lists open on.
const TODAY: Date = date(2026, 12, 23);

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    branches: Vec<BranchId>,
    /// "Adulto", then the one registrations wait in.
    categories: Vec<PatronCategoryId>,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let named = |code: &str, name: &str| NamedCode {
        table: CodeTable::Branch,
        code: code.to_owned(),
        name: name.to_owned(),
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            named("B1", "Anexo"),
            named("B2", "Central"),
        ])),
    );
    let branches = store.codes().unwrap().branches;
    let categories = ["Adulto", "Autocadastro"]
        .map(|name| {
            let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
                &store,
                WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                    name: name.to_owned(),
                    enrolment: Enrolment::Months(12),
                })),
            ) else {
                panic!("no category");
            };
            category
        })
        .to_vec();
    Library {
        _dir: dir,
        store,
        branches: branches.into_iter().map(|branch| branch.id).collect(),
        categories,
    }
}

impl Library {
    /// A fictitious patron of a branch and a category, by their places in the lists.
    fn patron(
        &self,
        (surname, preferred_name): (&str, Option<&str>),
        expires: Date,
        (branch, category): (usize, usize),
    ) -> PatronId {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: format!("C-{surname}"),
                surname: surname.to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: preferred_name.map(str::to_owned),
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.branches[branch],
                category: self.categories[category],
                enrolled: date(2026, 1, 31),
                expires: Some(expires),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patron
    }

    /// The surnames on `page`; the count for the hub must be the list's total.
    fn listed(&self, filter: EndingFilter, order: EndingOrder, page: usize) -> Vec<String> {
        let read = self.store.enrolments_ending(filter, order, page).unwrap();
        assert_eq!(
            read.total,
            self.store.enrolments_ending_count(filter).unwrap()
        );
        read.rows.into_iter().map(|row| row.surname).collect()
    }
}

fn warned() -> EndingFilter {
    EndingFilter::warned(TODAY, 30).unwrap()
}

/// Edge case 13 and item 17.
#[test]
fn the_list_goes_from_today_to_the_last_day_warned_about() {
    let library = library();
    for (surname, days) in [
        ("Ontem", -1),
        ("Trinta", 30),
        ("Hoje", 0),
        ("Depois", 31),
        ("Amanha", 1),
    ] {
        library.patron((surname, None), TODAY + days.days(), (0, 0));
    }
    let gone = library.patron(("Anonimo", None), TODAY + 2.days(), (0, 0));
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(gone)),
    );
    assert_eq!(
        library.listed(warned(), EndingOrder::Day, 1),
        ["Hoje", "Amanha", "Trinta"]
    );
    assert_eq!(
        library.listed(warned(), EndingOrder::Name, 1),
        ["Amanha", "Hoje", "Trinta"]
    );
}

/// Items 17 and 18: the active branch only, and not the registrations that wait.
#[test]
fn a_branch_sees_its_patrons_and_registrations_have_their_own_list() {
    let library = library();
    let soon = TODAY + 5.days();
    library.patron(("Anexo", None), soon, (0, 0));
    library.patron(("Central", None), soon, (1, 0));
    library.patron(("Espera", None), soon, (1, 1));
    assert_eq!(
        library.listed(warned(), EndingOrder::Day, 1),
        ["Anexo", "Central", "Espera"],
        "a library that takes no registration has no category that waits"
    );
    let without = EndingFilter {
        waiting: Some(library.categories[1]),
        ..warned()
    };
    assert_eq!(
        library.listed(without, EndingOrder::Day, 1),
        ["Anexo", "Central"]
    );
    let central = EndingFilter {
        branch: Some(library.branches[1]),
        ..without
    };
    assert_eq!(library.listed(central, EndingOrder::Day, 1), ["Central"]);
}

/// Item 19: what a row says, fifty to a page, and nobody twice or left out.
#[test]
fn the_pages_hold_everyone_once() {
    let library = library();
    library.patron(("Aaa", Some("Bia")), TODAY + 3.days(), (0, 0));
    for number in 0..ENDING_PAGE {
        library.patron(
            (&format!("Leitor{number:02}"), None),
            TODAY + 3.days(),
            (0, 0),
        );
    }
    let first = library
        .store
        .enrolments_ending(warned(), EndingOrder::Day, 1)
        .unwrap();
    assert_eq!((first.total, first.rows.len()), (51, 50));
    let row = &first.rows[0];
    assert_eq!(
        (row.surname.as_str(), row.first_name.as_deref()),
        ("Aaa", Some("Bia")),
        "the preferred name"
    );
    assert_eq!(
        (row.cardnumber.as_str(), row.category.as_str(), row.expires),
        ("C-Aaa", "Adulto", TODAY + 3.days())
    );
    assert_eq!(
        library.listed(warned(), EndingOrder::Day, 2),
        ["Leitor49"],
        "the one left for the second page"
    );
    assert!(library.listed(warned(), EndingOrder::Day, 3).is_empty());
}

/// Edge case 14.
#[test]
fn a_renewed_enrolment_leaves_the_list() {
    let library = library();
    let patron = library.patron(("Silva", None), TODAY + 3.days(), (0, 0));
    assert_eq!(library.store.enrolments_ending_count(warned()).unwrap(), 1);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Enrolment(
            elzevir_app::patron_enrolment::EnrolmentCommand::Renew {
                patron,
                today: TODAY,
                base: elzevir_domain::patron::EnrolmentRenewalBase::Expiry,
            },
        )),
    );
    assert_eq!(library.store.enrolments_ending_count(warned()).unwrap(), 0);
}
