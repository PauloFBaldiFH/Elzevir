// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told to who sent a work (docs/specs/repository/academic-output.md, item 21).

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::notices::{NoticeAbout, NoticeOutcome, NoticeQueue as _, WorkAbout};
use elzevir_app::patrons::PatronDesk as _;
use elzevir_app::repository::{Edit, RepositoryAction, RepositoryCommand};
use elzevir_domain::work_notices::WorkNotice;

use super::*;

impl Library {
    /// A patron with an address, who chose no message at all.
    fn with_address(&self) -> PatronId {
        let patron = self.patron("100", None);
        self.connection()
            .execute_batch(&format!(
                "UPDATE patrons SET email = 'ana@example.org' WHERE id = {0};
                 DELETE FROM due_notice_preferences WHERE patron_id = {0};",
                patron.0
            ))
            .unwrap();
        patron
    }

    /// What waits to go by e-mail, which goes now.
    #[track_caller]
    fn goes(&self) -> WorkAbout {
        let mut waiting = self.store.pending_emails(10).unwrap();
        assert_eq!(waiting.len(), 1);
        let one = waiting.pop().unwrap();
        assert_eq!(one.to.as_deref(), Some("ana@example.org"));
        let sent = CirculationCommand::MarkNotice {
            notice: one.id,
            outcome: NoticeOutcome::Sent,
            at: DAY.to_zoned(jiff::tz::TimeZone::UTC).unwrap(),
        };
        submit(&self.store, WriteCommand::Circulation(sent));
        let NoticeAbout::Work(about) = one.about else {
            panic!("{:?}", one.about);
        };
        about
    }

    fn told(&self) -> i64 {
        self.read("SELECT count(*) FROM notices")
    }
}

#[test]
fn each_answer_goes_once_with_the_words_and_is_forgotten() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.with_address();
    let of = (ana, library.waits(ana));
    let received = library.goes();
    assert_eq!(received.notice, WorkNotice::Received);
    assert_eq!((&*received.said, received.opens), ("", None));

    let correct = library.asks(actor, of, ReviewAction::Correct("The year.".to_owned()));
    library.store.decide(correct).unwrap();
    let export = library.store.export(ana).unwrap().unwrap();
    assert_eq!(export["notice_works"][0]["said"], "The year.");
    let asked = library.goes();
    assert_eq!(asked.notice, WorkNotice::ToCorrect);
    assert_eq!(
        (&*asked.said, &*asked.title),
        ("The year.", &*whole().title)
    );
    // Once it went, nothing of it stays.
    assert_eq!(library.read("SELECT count(*) FROM notice_works"), 0);

    library.does(ana, library.send(ana, of.1));
    assert_eq!(library.goes().notice, WorkNotice::Received);
    let refuse = library.asks(actor, of, ReviewAction::Refuse("Not ours.".to_owned()));
    library.store.decide(refuse).unwrap();
    let refused = library.goes();
    assert_eq!(
        (refused.notice, &*refused.said),
        (WorkNotice::Refused, "Not ours.")
    );
}

#[test]
fn an_embargo_is_told_when_approved_and_when_it_ends() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.with_address();
    let of = (ana, library.waits(ana));
    library.goes();
    let mut approval = library.approval(of, 10);
    let last_day = date(2027, 6, 30);
    approval.work.embargo = Some(AskedEmbargo::new(last_day, &EmbargoReason::Publisher(None)));
    let approve = library.asks(actor, of, ReviewAction::Approve(approval));
    library.store.decide(approve).unwrap();
    let approved = library.goes();
    assert_eq!(approved.notice, WorkNotice::Approved);
    assert_eq!(approved.opens, last_day.tomorrow().ok());

    let (deposit, _) = library
        .store
        .readers()
        .repository_snapshot(DepositId(10))
        .unwrap();
    let primary = deposit.primary().ok().map(|file| file.version);
    let ends = RepositoryCommand {
        actor,
        at: 0,
        action: RepositoryAction::Edit(DepositId(10), Edit::EndEmbargo { last_day, primary }),
    };
    submit(&library.store, WriteCommand::Repository(Box::new(ends)));
    assert_eq!(library.goes().notice, WorkNotice::Opened);
    assert_eq!(library.told(), 3);
}

#[test]
fn an_open_work_is_told_once_and_nobody_without_an_address() {
    let library = Library::open();
    let actor = reviewer(&library);
    let ana = library.with_address();
    let of = (ana, library.waits(ana));
    library.goes();
    let approve = library.asks(actor, of, ReviewAction::Approve(library.approval(of, 10)));
    library.store.decide(approve).unwrap();
    let approved = library.goes();
    assert_eq!(
        (approved.notice, approved.opens),
        (WorkNotice::Approved, None)
    );

    let bia = library.patron("200", None);
    library.waits(bia);
    assert_eq!(library.told(), 2);
}
