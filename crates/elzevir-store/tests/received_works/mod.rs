// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library decides about a work that was sent
//! (docs/specs/repository/academic-output.md, section 6).

use elzevir_app::commands::StaffCommand;
use elzevir_app::repository::{
    DepositId, DepositState, EmbargoReason, FileId, OperationId, Operator,
};
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_app::submissions::review::{
    Approval, FileKeys, ReviewAction, ReviewCommand, ReviewError, ReviewRefusal,
    SubmissionReview as _,
};
use elzevir_app::submissions::{AskedEmbargo, WorkForm};
use elzevir_domain::catalog::InstanceId;

use super::*;

mod notices;

/// The account that decides.
fn reviewer(library: &Library) -> Operator {
    let permissions = [Permission::StaffInterface, Permission::RepositoryReview];
    let create = StaffCommand::Create {
        login: "reviewer".to_owned(),
        password_hash: elzevir_app::staff::hash_password("synthetic-password").unwrap(),
        permissions: permissions.into(),
    };
    submit(&library.store, WriteCommand::Staff(create));
    let id = StaffId(library.read("SELECT id FROM staff_accounts WHERE login = 'reviewer'"));
    Operator::reviewer(&StaffIdentity {
        id,
        login: "reviewer".to_owned(),
        permissions: permissions.into(),
    })
    .unwrap()
}

fn whole() -> SentWork {
    WorkForm {
        kind: "doctoral-thesis".to_owned(),
        title: "Winds of nowhere".to_owned(),
        authors: "Silva, Ana".to_owned(),
        summary: "About winds.".to_owned(),
        keywords: "winds".to_owned(),
        language: "por".to_owned(),
        year: "2026".to_owned(),
        licence: "CC BY 4.0".to_owned(),
        ..WorkForm::default()
    }
    .read()
    .unwrap()
}

impl Library {
    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn read(&self, sql: &str) -> i64 {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    /// A whole work of `patron` that waits.
    fn waits(&self, patron: PatronId) -> SubmissionId {
        let id = self.does(patron, Action::Begin(Box::new(whole())));
        let main = file(SentRole::Main, 1);
        self.does(patron, Action::Attach { id, file: main });
        self.does(patron, self.send(patron, id))
    }

    fn asks(
        &self,
        actor: Operator,
        of: (PatronId, SubmissionId),
        what: ReviewAction,
    ) -> ReviewCommand {
        let read = self.store.own_work(of.0, of.1).unwrap().unwrap();
        ReviewCommand {
            actor,
            id: of.1,
            author: of.0,
            version: read.version,
            action: what,
            at: DAY.to_zoned(jiff::tz::TimeZone::UTC).unwrap().timestamp(),
            today: DAY,
        }
    }

    /// The approval of the work as it is, with new keys that start at `seed`.
    fn approval(&self, of: (PatronId, SubmissionId), seed: u128) -> Box<Approval> {
        let read = self.store.own_work(of.0, of.1).unwrap().unwrap();
        let mut files = Vec::new();
        for (number, file) in (seed..).zip(&read.files) {
            files.push(FileKeys {
                of: file.id,
                file: FileId(number),
                operation: OperationId(number),
            });
        }
        Box::new(Approval {
            work: read.work,
            kind: "Doctoral thesis".to_owned(),
            record: None,
            shows_record: false,
            words: String::new(),
            deposit: DepositId(seed),
            files,
        })
    }

    #[track_caller]
    fn not_decided(&self, command: ReviewCommand, why: ReviewRefusal) {
        assert_eq!(self.store.decide(command), Err(ReviewError::Refused(why)));
    }

    fn records(&self) -> i64 {
        self.read("SELECT count(*) FROM instances")
    }
}

#[test]
fn an_approval_makes_everything_at_once_and_only_once() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.patron("100", None);
    let of = (ana, library.waits(ana));

    let mut approval = library.approval(of, 10);
    approval.work.title = "Winds of everywhere".to_owned();
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    let record = library.store.decide(approve.clone()).unwrap().unwrap();
    let title = format!(
        "SELECT title = 'Winds of everywhere' FROM instances WHERE id = {}",
        record.0
    );
    assert_eq!(library.read(&title), 1);
    let (deposit, _) = library
        .store
        .readers()
        .repository_snapshot(DepositId(10))
        .unwrap();
    assert_eq!(deposit.state, DepositState::Published);

    // Who had the page open is told what was decided, and nothing is made again.
    let decided = ReviewRefusal::Decided(SubmissionState::Approved);
    library.not_decided(approve, decided);
    assert_eq!(library.records(), 1);

    // The files are of the deposit now, and the author sees what the library changed.
    let read = library.store.own_work(ana, of.1).unwrap().unwrap();
    assert_eq!(
        (read.state, read.files.len()),
        (SubmissionState::Approved, 0)
    );
    let decisions = library.store.decisions(ana, of.1).unwrap();
    let last = decisions.first().unwrap();
    assert_eq!(last.changed.as_ref().unwrap().title, "Winds of everywhere");
    assert_eq!((last.record, last.shows), (Some(record), true));
}

#[test]
fn an_approval_that_cannot_end_leaves_nothing_behind() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.patron("100", None);
    let of = (ana, library.waits(ana));

    // A file the approval does not speak of: the record had been made in the transaction.
    let mut approval = library.approval(of, 10);
    approval.files.clear();
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    library.not_decided(approve, ReviewRefusal::Changed);
    assert_eq!(library.records(), 0);
    assert_eq!(library.read("SELECT count(*) FROM repo_deposits"), 0);
    assert_eq!(library.read("SELECT count(*) FROM submission_decisions"), 0);

    // A record that is not there, and one that has a deposit already.
    let mut approval = library.approval(of, 10);
    approval.record = Some(InstanceId(99));
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    assert!(matches!(
        library.store.decide(approve),
        Err(ReviewError::Refused(ReviewRefusal::Repository(_)))
    ));
    let approval = library.approval(of, 10);
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    let record = library.store.decide(approve).unwrap();
    let second = (ana, library.waits(ana));
    let mut approval = library.approval(second, 20);
    approval.record = record;
    let approve = library.asks(actor, second, ReviewAction::Approve(approval));
    assert!(matches!(
        library.store.decide(approve),
        Err(ReviewError::Refused(ReviewRefusal::Repository(_)))
    ));
    assert_eq!(library.records(), 1);
}

#[test]
fn an_approved_embargo_hides_the_record_and_the_deposit() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.patron("100", None);
    let of = (ana, library.waits(ana));
    let mut approval = library.approval(of, 10);
    let last = date(2099, 1, 31);
    approval.work.embargo = Some(AskedEmbargo::new(last, &EmbargoReason::Publisher(None)));
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    let record = library.store.decide(approve).unwrap().unwrap();
    let hidden = format!(
        "SELECT count(*) FROM opac_hidden_instances WHERE id = {}",
        record.0
    );
    assert_eq!(library.read(&hidden), 1);
    let decisions = library.store.decisions(ana, of.1).unwrap();
    assert!(!decisions.first().unwrap().shows);
}

#[test]
fn a_work_goes_back_and_comes_again_and_nobody_decides_about_their_own() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.patron("100", None);
    let of = (ana, library.waits(ana));
    let correct = |words: &str| library.asks(actor, of, ReviewAction::Correct(words.to_owned()));
    library.not_decided(correct(" "), ReviewRefusal::NoWords);
    library.store.decide(correct("The year.")).unwrap();
    assert_eq!(library.store.received(false, 0).unwrap().total, 0);
    let read = library.store.own_work(ana, of.1).unwrap().unwrap();
    assert_eq!(
        (read.state, read.files.len()),
        (SubmissionState::ToCorrect, 1)
    );
    library.does(ana, library.send(ana, of.1));
    let received = library.store.received(false, 0).unwrap();
    assert!(received.rows.first().unwrap().again);

    // The same person signs in with both by the institution's sign-in.
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO sign_in_providers (id, name, issuer, client_id, domains, own_network)
             VALUES (1, 'Fictional', 'https://sign-in.example', 'library', 'example.org', 0);
             INSERT INTO staff_sign_in_links VALUES (1, 'person', {}, '2027-01-01T00:00:00Z');
             INSERT INTO patron_sign_in_links VALUES (1, 'person', {}, '2027-01-01T00:00:00Z');",
            actor.id().0,
            ana.0
        ))
        .unwrap();
    let approval = library.approval(of, 10);
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    library.not_decided(approve, ReviewRefusal::Own);
    let opened =
        library
            .store
            .open_received(actor, of.1, &DAY.to_zoned(jiff::tz::TimeZone::UTC).unwrap());
    assert!(opened.unwrap().unwrap().own);
}

#[test]
fn the_files_of_what_was_refused_go_after_their_days() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.patron("100", None);
    let of = (ana, library.waits(ana));
    let refuse = ReviewAction::Refuse("Not of this school.".to_owned());
    library
        .store
        .decide(library.asks(actor, of, refuse))
        .unwrap();
    for (days, files) in [(30, 1), (31, 0)] {
        let run = PatronCommand::ApplyRetention {
            today: DAY.checked_add(i64::from(days).days()).unwrap(),
            retention: Retention::default(),
        };
        patrons(&library.store, run);
        let read = library.store.own_work(ana, of.1).unwrap().unwrap();
        assert_eq!(read.files.len(), files);
    }
}
