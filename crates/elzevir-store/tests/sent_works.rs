// SPDX-License-Identifier: GPL-3.0-or-later
//! The works authors send, through the real store: who may, what each state allows, the
//! limits, the daily run and the copy of the data (docs/specs/repository/academic-output.md,
//! sections 4 and 5).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod received_works;

use elzevir_app::catalog::{CatalogCommand, CatalogReader as _};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::modules::{Module, ModuleCommand, ModuleSettings as _};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory, Retention,
};
use elzevir_app::repository::{ObjectHash, ObjectInfo};
use elzevir_app::staff::StaffId;
use elzevir_app::submissions::{
    DRAFT_DAYS, MAX_DRAFTS, MAX_SUPPLEMENTS, NewSentFile, SendBar, SentRole, SentWork,
    SubmissionAction as Action, SubmissionCommand, SubmissionError, SubmissionId,
    SubmissionRefusal as Refusal, SubmissionRegister as _, SubmissionState,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::{Date, date};
use rusqlite::Connection;

const DAY: Date = date(2027, 1, 4);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn patrons(store: &ElzevirStore, command: PatronCommand) -> PatronOutput {
    let WriteOutput::Patrons(output) = submit(store, WriteCommand::Patrons(command)) else {
        panic!("not of patrons");
    };
    output
}

fn work(title: &str) -> Box<SentWork> {
    let mut work = SentWork::default();
    title.clone_into(&mut work.title);
    Box::new(work)
}

fn file(role: SentRole, seed: u8) -> NewSentFile {
    NewSentFile {
        role,
        name: format!("file-{seed}.pdf"),
        media_type: "application/pdf",
        object: ObjectInfo {
            hash: ObjectHash([seed; 32]),
            bytes: 9,
        },
    }
}

impl Library {
    /// With a category whose patrons send works.
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let on = ModuleCommand::Switch {
            module: Module::AcademicDeposits,
            on: true,
            row_version: 0,
        };
        store.change_module(StaffId(0), on).unwrap();
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                code: "B1".to_owned(),
                name: "Central".to_owned(),
            }])),
        );
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let made = PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Mestrado".to_owned(),
            enrolment: Enrolment::Months(24),
        });
        let PatronOutput::CategoryChanged(Some(category)) = patrons(&store, made) else {
            panic!("no category");
        };
        let library = Self {
            dir,
            store,
            branch,
            category,
        };
        library.sends(true);
        library
    }

    fn sends(&self, allowed: bool) {
        let category = self.category;
        let change = CategoryChange::SetSends { category, allowed };
        patrons(&self.store, PatronCommand::ChangeCategory(change));
    }

    fn patron(&self, card: &str, expires: Option<Date>) -> PatronId {
        let fields = PatronFields {
            cardnumber: card.to_owned(),
            surname: "Ávila".to_owned(),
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
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 31),
            expires,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        let added = patrons(&self.store, PatronCommand::Add(Box::new(fields)));
        let PatronOutput::Added(patron) = added else {
            panic!("no patron");
        };
        patron
    }

    fn tries_on(
        &self,
        (patron, day): (PatronId, Date),
        action: Action,
    ) -> Result<SubmissionId, SubmissionError> {
        self.store.change_works(SubmissionCommand {
            patron,
            action,
            at: day.to_zoned(jiff::tz::TimeZone::UTC).unwrap().timestamp(),
            today: day,
        })
    }

    #[track_caller]
    fn does(&self, patron: PatronId, action: Action) -> SubmissionId {
        self.tries_on((patron, DAY), action).unwrap()
    }

    #[track_caller]
    fn is_refused(&self, patron: PatronId, action: Action, why: Refusal) {
        let answer = self.tries_on((patron, DAY), action);
        assert_eq!(answer, Err(SubmissionError::Refused(why)));
    }

    fn send(&self, patron: PatronId, id: SubmissionId) -> Action {
        let version = self.store.own_work(patron, id).unwrap().unwrap().version;
        Action::Send {
            id,
            version,
            declaration: "I am the author.".to_owned(),
            on: DAY,
        }
    }
}

#[test]
fn only_who_the_library_lets_sends_and_each_reaches_only_their_own() {
    let library = Library::open();
    let ana = library.patron("100", None);
    let past = library.patron("200", Some(date(2027, 1, 1)));
    let begin = || Action::Begin(work("A thesis"));
    let expired = SendBar::Expired(date(2027, 1, 1));
    library.is_refused(past, begin(), Refusal::MayNotSend(expired));
    let id = library.does(ana, begin());

    for action in [
        Action::Attach {
            id,
            file: file(SentRole::Main, 1),
        },
        Action::Withdraw(id),
        Action::Discard(id),
    ] {
        library.is_refused(past, action, Refusal::Unknown);
    }
    assert_eq!(library.store.own_work(past, id).unwrap(), None);
    assert_eq!(library.store.own_works(past).unwrap(), []);

    // Unticked meanwhile, what was begun is still read and changed, and is not sent.
    library.does(
        ana,
        Action::Attach {
            id,
            file: file(SentRole::Main, 1),
        },
    );
    library.sends(false);
    let barred = Refusal::MayNotSend(SendBar::Category);
    library.is_refused(ana, begin(), barred.clone());
    library.is_refused(ana, library.send(ana, id), barred);
    library.does(ana, Action::Discard(id));
    assert_eq!(library.store.own_works(ana).unwrap(), []);
}

#[test]
fn a_work_goes_through_its_states_and_no_other_way() {
    let library = Library::open();
    let ana = library.patron("100", None);
    let id = library.does(ana, Action::Begin(work("A thesis")));
    library.is_refused(ana, library.send(ana, id), Refusal::NoMainFile);
    let draft = Refusal::NotNow(SubmissionState::Draft);
    library.is_refused(ana, Action::Withdraw(id), draft);

    // Another main file takes the place of the one before.
    for seed in [1, 2] {
        let file = file(SentRole::Main, seed);
        library.does(ana, Action::Attach { id, file });
    }
    let read = library.store.own_work(ana, id).unwrap().unwrap();
    let names: Vec<_> = read.files.iter().map(|file| &*file.name).collect();
    assert_eq!(names, ["file-2.pdf"]);
    let old = Action::Write {
        id,
        version: read.version - 1,
        work: work("Another"),
    };
    library.is_refused(ana, old, Refusal::Changed);

    library.does(ana, library.send(ana, id));
    let sent = library.store.own_work(ana, id).unwrap().unwrap();
    assert_eq!(sent.state, SubmissionState::Waiting);
    assert_eq!(sent.sent_on, Some(DAY));
    assert_eq!(sent.declared.unwrap().text, "I am the author.");
    let detach = |id, file| Action::Detach { id, file };
    let main = sent.files.first().unwrap().id;
    for action in [
        Action::Write {
            id,
            version: sent.version,
            work: work("Another"),
        },
        detach(id, main),
        Action::Discard(id),
        library.send(ana, id),
    ] {
        let waiting = Refusal::NotNow(SubmissionState::Waiting);
        library.is_refused(ana, action, waiting);
    }
    library.does(ana, Action::Withdraw(id));
    let back = library.store.own_work(ana, id).unwrap().unwrap();
    assert_eq!(back.state, SubmissionState::Withdrawn);
}

#[test]
fn there_are_so_many_drafts_and_supplements_and_no_more() {
    let library = Library::open();
    let ana = library.patron("100", None);
    let drafts: Vec<_> = (0..MAX_DRAFTS)
        .map(|_| library.does(ana, Action::Begin(work(""))))
        .collect();
    library.is_refused(ana, Action::Begin(work("")), Refusal::TooManyDrafts);
    let id = *drafts.first().unwrap();
    for seed in 0..u8::try_from(MAX_SUPPLEMENTS).unwrap() {
        let file = file(SentRole::Supplement, seed);
        library.does(ana, Action::Attach { id, file });
    }
    let another = |role| Action::Attach {
        id,
        file: file(role, 99),
    };
    let too_many = Refusal::TooManySupplements;
    library.is_refused(ana, another(SentRole::Supplement), too_many);
    library.does(ana, another(SentRole::Main));
}

#[test]
fn the_daily_run_forgets_only_what_nobody_touched_and_never_sent() {
    let library = Library::open();
    let ana = library.patron("100", None);
    let old = library.does(ana, Action::Begin(work("Old")));
    let sent = library.does(ana, Action::Begin(work("Sent")));
    let main = file(SentRole::Main, 1);
    library.does(
        ana,
        Action::Attach {
            id: sent,
            file: main,
        },
    );
    library.does(ana, library.send(ana, sent));
    let run = |days: i64| {
        patrons(
            &library.store,
            PatronCommand::ApplyRetention {
                today: DAY.checked_add(days.days()).unwrap(),
                retention: Retention::default(),
            },
        );
        let works = library.store.own_works(ana).unwrap();
        let mut kept: Vec<_> = works.iter().map(|work| work.id).collect();
        kept.sort_by_key(|id| id.0);
        kept
    };
    assert_eq!(run(DRAFT_DAYS), [old, sent]);
    assert_eq!(run(DRAFT_DAYS + 1), [sent]);
}

#[test]
fn the_copy_has_the_files_and_the_log_has_no_word_of_the_author() {
    let library = Library::open();
    let ana = library.patron("100", None);
    let id = library.does(ana, Action::Begin(work("Zefirologia")));
    let main = file(SentRole::Main, 7);
    let object = main.object;
    library.does(ana, Action::Attach { id, file: main });
    let database = library.dir.path().join("elzevir.db");
    library.store.shutdown().unwrap();
    let objects = elzevir_store::repository::backup::snapshot_objects(&database, 10).unwrap();
    assert_eq!(objects, [object]);
    let logged: i64 = Connection::open(&database)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log
             WHERE kind LIKE 'submissions.%' AND command NOT LIKE '%Zefirologia%'
               AND command NOT LIKE '%file-7%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 2);
}
