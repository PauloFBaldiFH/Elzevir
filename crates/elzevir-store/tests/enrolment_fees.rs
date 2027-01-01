// SPDX-License-Identifier: GPL-3.0-or-later
//! The enrolment fee through the real store (docs/specs/circulation/enrolment-fee.md;
//! evolution roadmap item W2-24): the cases recorded on Koha, and what each way into the
//! patrons posts, with fictitious patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_batches::{
    BatchId, NewCategory, PatronBatchCommand, PatronBatches, PatronChange,
};
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronUpdate,
    ReadingHistory,
};
use elzevir_app::self_registration::SelfRegistration;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, EnrolmentRenewalBase, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::Connection;

/// Koha's answers, by `tools/koha-parity/enrolment_fees.pl`.
const ORACLE: &str = include_str!("data/koha-enrolment-fees-oracle.tsv");
const TODAY: Date = date(2026, 12, 24);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    from: PatronCategoryId,
    to: PatronCategoryId,
    patrons: u32,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = StoreConfig {
            time_zone: TimeZone::get("America/Sao_Paulo").unwrap(),
            ..StoreConfig::default()
        };
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &config, ElzevirHandler).unwrap();
        let mut library = Self {
            dir,
            store,
            branch: BranchId(0),
            from: PatronCategoryId(0),
            to: PatronCategoryId(0),
            patrons: 0,
        };
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) =
            library.submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }))
        else {
            panic!("no branch");
        };
        library.branch = branch;
        library.from = library.category("Aluno");
        library.to = library.category("Professor");
        library
    }

    fn submit(&self, command: WriteCommand) -> WriteOutput {
        self.store.submit(command).unwrap().wait().unwrap()
    }

    fn run(&self, command: PatronCommand) -> PatronOutput {
        match self.submit(WriteCommand::Patrons(command)) {
            WriteOutput::Patrons(output) => output,
            other => panic!("{other:?}"),
        }
    }

    fn category(&self, name: &str) -> PatronCategoryId {
        let create = CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(12),
        };
        match self.run(PatronCommand::ChangeCategory(create)) {
            PatronOutput::CategoryChanged(Some(category)) => category,
            other => panic!("{other:?}"),
        }
    }

    /// Sets the fee of a category, or of any; none takes the rule away.
    fn fee(&self, category: Option<PatronCategoryId>, fee: Option<&str>) {
        self.submit(WriteCommand::Circulation(CirculationCommand::SetRules(
            RuleChange {
                scope: RuleScopeKey {
                    category,
                    ..RuleScopeKey::default()
                },
                values: [("enrolment_fee".to_owned(), fee.map(str::to_owned))]
                    .into_iter()
                    .collect(),
            },
        )));
    }

    fn database(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// The choice of item 6, as the writer reads it.
    fn charges_changes(&self, on: bool) {
        self.database()
            .execute(
                "UPDATE circulation_settings SET fee_on_category_change = ?1",
                [on],
            )
            .unwrap();
    }

    fn fields(&mut self, category: PatronCategoryId) -> PatronFields {
        self.patrons += 1;
        PatronFields {
            cardnumber: format!("F{}", self.patrons),
            surname: "Fictício".to_owned(),
            first_name: Some("Leitor".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category,
            enrolled: TODAY,
            expires: Some(date(2027, 1, 24)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn enrol(&mut self, category: PatronCategoryId) -> PatronId {
        let fields = self.fields(category);
        match self.run(PatronCommand::Add(Box::new(fields))) {
            PatronOutput::Added(patron) => patron,
            other => panic!("{other:?}"),
        }
    }

    fn renew(&self, patron: PatronId) -> Option<Money> {
        let renew = EnrolmentCommand::Renew {
            patron,
            today: TODAY,
            base: EnrolmentRenewalBase::Now,
        };
        match self.run(PatronCommand::Enrolment(renew)) {
            PatronOutput::Enrolment(EnrolmentOutput::Renewed { fee, .. }) => fee,
            other => panic!("{other:?}"),
        }
    }

    /// Saves the record of a patron in `category`.
    fn save(&self, patron: PatronId, category: PatronCategoryId) {
        let found = self.store.patron(patron).unwrap().unwrap();
        self.run(PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            patron,
            row_version: found.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: PatronFields {
                category,
                ..found.fields
            },
        })));
    }

    /// The lines of the account after `line`, as `type=amount`, or `none`.
    fn lines(&self, patron: PatronId, after: i64) -> String {
        self.database()
            .query_row(
                "SELECT coalesce(group_concat(coalesce(debit_type, credit_type) || '='
                                 || printf('%.2f', amount / 100.0), ' '), 'none')
                 FROM (SELECT * FROM account_lines WHERE patron_id = ?1 AND id > ?2 ORDER BY id)",
                [patron.0, after],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn last_line(&self) -> i64 {
        self.database()
            .query_row("SELECT coalesce(max(id), 0) FROM account_lines", [], |r| {
                r.get(0)
            })
            .unwrap()
    }

    fn open_batch(&self, patrons: &[PatronId], category: PatronCategoryId) -> BatchId {
        let change = PatronChange::Category(NewCategory {
            category,
            expires: None,
            notices: false,
            waiting: None,
        });
        let open = PatronBatchCommand::Open {
            asked: u32::try_from(patrons.len()).unwrap(),
            change: change.clone(),
            at: Timestamp::UNIX_EPOCH,
        };
        let PatronOutput::Batch(opened) = self.run(PatronCommand::Batch(open)) else {
            panic!("no batch");
        };
        self.run(PatronCommand::Batch(PatronBatchCommand::Change {
            batch: opened.batch,
            patrons: patrons.to_vec(),
            last: true,
            at: Timestamp::UNIX_EPOCH,
        }));
        opened.batch
    }

    fn undo(&self, batch: BatchId) -> usize {
        let undo = PatronBatchCommand::Undo {
            batch,
            at: Timestamp::UNIX_EPOCH,
        };
        match self.run(PatronCommand::Batch(undo)) {
            PatronOutput::Batch(slice) => slice.changed.len(),
            other => panic!("{other:?}"),
        }
    }
}

/// Every case recorded on Koha posts the same debits here.
#[test]
fn the_fees_are_those_koha_charges() {
    let mut library = Library::new();
    let mut cases = 0;
    let rows = ORACLE.lines().filter(|line| !line.starts_with('#'));
    for row in rows.filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = row.split('\t').collect();
        let &[operation, on_change, fee, new_fee, debits] = fields.as_slice() else {
            panic!("a row with other columns: {row}");
        };
        // A preference left empty counts as off in Koha.
        library.charges_changes(on_change == "1");
        let (from, to) = (library.from, library.to);
        let value = |text: &'static str| (!matches!(text, "NULL" | "")).then_some(text);
        library.fee(Some(to), value(new_fee));
        if operation == "enrol" {
            library.fee(Some(from), value(fee));
            let patron = library.enrol(from);
            assert_eq!(library.lines(patron, 0), debits, "{row}");
        } else {
            library.fee(Some(from), value(fee));
            let patron = library.enrol(from);
            let before = library.last_line();
            match operation {
                "renew" => drop(library.renew(patron)),
                "save" => library.save(patron, from),
                "change" => library.save(patron, to),
                other => panic!("operation {other}"),
            }
            assert_eq!(library.lines(patron, before), debits, "{row}");
        }
        cases += 1;
    }
    assert_eq!(cases, 120);
}

/// Items 1 to 3 and edge cases 2 and 3: the rule of the category wins over the one for any,
/// a zero is no fee, and a new library has none.
#[test]
fn the_rule_of_the_category_wins_over_the_one_for_any() {
    let mut library = Library::new();
    let (from, to) = (library.from, library.to);
    let free = library.enrol(from);
    assert_eq!(library.lines(free, 0), "none");
    library.fee(None, Some("3.50"));
    library.fee(Some(to), Some("0"));
    let any = library.enrol(from);
    assert_eq!(library.lines(any, 0), "ACCOUNT=3.50");
    assert_eq!(library.renew(any), Some(Money(350)));
    let exempt = library.enrol(to);
    assert_eq!(library.lines(exempt, 0), "none");
    assert_eq!(library.renew(exempt), None);
    let shown: Vec<_> = library.store.categories().unwrap();
    assert_eq!(
        shown.iter().map(|c| c.fee).collect::<Vec<_>>(),
        [Some(Money(350)), None]
    );
}

/// The debit is the patron's branch's, owed whole, on the day of the write in the library's
/// time zone.
#[test]
fn the_debit_says_where_and_when() {
    let mut library = Library::new();
    library.fee(None, Some("5"));
    let patron = library.enrol(library.from);
    let (branch, owed, at): (i64, i64, String) = library
        .database()
        .query_row(
            "SELECT branch_id, outstanding, created_at FROM account_lines WHERE patron_id = ?1",
            [patron.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((branch, owed), (library.branch.0, 500));
    assert!(at.contains("-03:00[America/Sao_Paulo]"), "{at}");
}

/// Item 9: a batch charges each patron and the undoing takes the fee back, except from who
/// paid any of it, who stays as they are.
#[test]
fn undoing_a_batch_takes_the_fees_back() {
    let mut library = Library::new();
    let (from, to) = (library.from, library.to);
    let patrons = [library.enrol(from), library.enrol(from)];
    let [owes, paid] = patrons;
    library.fee(Some(to), Some("12.34"));
    let batch = library.open_batch(&patrons, to);
    for patron in patrons {
        assert_eq!(library.lines(patron, 0), "ACCOUNT_RENEW=12.34");
    }
    library
        .database()
        .execute(
            "UPDATE account_lines SET outstanding = 200 WHERE patron_id = ?1",
            [paid.0],
        )
        .unwrap();
    let page = library.store.batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.changed_since), (1, 1));
    // Going back to a category with a fee posts none.
    library.fee(Some(from), Some("1"));
    assert_eq!(library.undo(batch), 1);
    assert_eq!(
        library.lines(owes, 0),
        "ACCOUNT_RENEW=12.34 CANCELLATION=-12.34"
    );
    assert_eq!(library.lines(paid, 0), "ACCOUNT_RENEW=12.34");
    let category = |patron| {
        library
            .store
            .patron(patron)
            .unwrap()
            .unwrap()
            .fields
            .category
    };
    assert_eq!((category(owes), category(paid)), (from, to));
    let left: i64 = library
        .database()
        .query_row(
            "SELECT sum(outstanding) FROM account_lines WHERE patron_id = ?1",
            [owes.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}

/// Item 6: with the choice off a batch charges nothing, and is undone whole.
#[test]
fn a_batch_charges_nothing_while_the_choice_is_off() {
    let mut library = Library::new();
    let (from, to) = (library.from, library.to);
    let patron = library.enrol(from);
    library.fee(Some(to), Some("5"));
    library.charges_changes(false);
    let batch = library.open_batch(&[patron], to);
    assert_eq!(library.lines(patron, 0), "none");
    assert_eq!(library.undo(batch), 1);
}

/// Items 4 and 6: who registers on the portal pays the enrolment, and being accepted into
/// another category is a change.
#[test]
fn a_registration_on_the_portal_pays_and_being_accepted_is_a_change() {
    let library = Library::new();
    let (waiting, to) = (library.from, library.to);
    library.fee(Some(waiting), Some("2"));
    library.fee(Some(to), Some("5"));
    let registered = library.run(PatronCommand::SelfRegister(Box::new(SelfRegistration {
        surname: "Fictício".to_owned(),
        first_name: "Leitor".to_owned(),
        preferred_name: None,
        date_of_birth: None,
        email: None,
        phone: None,
        address: None,
        branch: library.branch,
        category: waiting,
        enrolled: TODAY,
        password_hash: "$argon2id$synthetic".to_owned(),
        accepted_policy: None,
    })));
    let PatronOutput::SelfRegistered(done) = registered else {
        panic!("{registered:?}");
    };
    let patron = done.patron;
    assert_eq!(library.lines(patron, 0), "ACCOUNT=2.00");
    library.run(PatronCommand::Enrolment(
        EnrolmentCommand::AcceptRegistration {
            patron,
            waiting,
            category: to,
        },
    ));
    assert_eq!(library.lines(patron, 0), "ACCOUNT=2.00 ACCOUNT_RENEW=5.00");
}
