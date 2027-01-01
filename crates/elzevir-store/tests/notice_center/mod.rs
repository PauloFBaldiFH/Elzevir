// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice center over the real store (docs/specs/circulation/notices.md, items 41 to
//! 50): declared from `notices.rs`, whose library it uses.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::notice_center::{
    DailyRun, FailedBecause, NoticeAsk, NoticeState, NoticesPage, ResendRefusal, RunName,
};
use elzevir_app::notices::{NoticeFailure, NoticeId, NoticeOutcome, NoticeQueue};
use elzevir_app::patrons::PatronUpdate;
use elzevir_app::tasks::{Task, TaskCommand, TaskEnd, TaskOutput};
use elzevir_app::trail::TrailReader;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;

use super::*;

const ASK: NoticeAsk = NoticeAsk {
    state: None,
    channel: None,
    patron: None,
    page: 1,
    per_page: 50,
};

impl Library {
    fn center(&self, ask: NoticeAsk) -> NoticesPage {
        self.store.center(StaffId(0), &ask).unwrap()
    }

    fn mark(&self, notice: NoticeId, outcome: NoticeOutcome) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice,
                outcome,
                at: at("2026-11-19"),
            }),
        )
        .unwrap();
    }

    fn resend(&self, notice: NoticeId) -> Result<PatronId, ResendRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ResendNotice { notice }),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::NoticeResent { patron })) => Ok(patron),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Resend(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn set_email(&self, patron: PatronId, email: Option<&str>) {
        use elzevir_app::patrons::PatronDesk;
        let found = self.store.patron(patron).unwrap().unwrap();
        let mut fields = found.fields;
        fields.email = email.map(str::to_owned);
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Update(Box::new(PatronUpdate {
                sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
                patron,
                row_version: found.row_version,
                category_notices: false,
                checked_on: None,
                erase: Vec::new(),
                fields,
            }))),
        )
        .unwrap();
    }

    /// The kinds logged in the patron's History, the newest first.
    fn history(&self, patron: PatronId) -> Vec<String> {
        self.store
            .trail(AuditEntity::Patron, patron.0, 0, 50)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.kind)
            .collect()
    }
}

/// Ana's overdue notice by e-mail and Bia's on paper, queued on 2026-11-19.
fn queued(dir: &tempfile::TempDir) -> (Library, PatronId, PatronId) {
    let library = library(dir);
    let ana = library.patron("1", library.adults, Some("ana@exmaple.org"));
    let bia = library.patron("2", library.adults, None);
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend("0002", bia, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    assert_eq!(library.run("2026-11-19"), 2);
    (library, ana, bia)
}

#[test]
fn a_failed_notice_says_why_and_goes_out_again_to_the_corrected_address() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana, _) = queued(&dir);
    let notice = library.store.pending_emails(10).unwrap()[0].id;
    let because = NoticeFailure::Refused { code: Some(550) };
    library.mark(notice, NoticeOutcome::NotDelivered(because));

    let failed = library.center(NoticeAsk {
        state: Some(NoticeState::Failed),
        ..ASK
    });
    assert_eq!(failed.counts, [0, 1, 0, 1, 0]);
    let [line] = failed.lines.as_slice() else {
        panic!("{failed:?}");
    };
    assert_eq!((line.id, line.patron), (notice, ana));
    assert_eq!(line.kind, NoticeTextKind::Overdue(NoticeLevel::First));
    assert_eq!(line.because, Some(FailedBecause::Said(because)));
    assert_eq!(line.to.as_deref(), Some("ana@exmaple.org"));
    assert_eq!(line.done, Some(date(2026, 11, 19)));

    library.set_email(ana, Some("ana@example.org"));
    assert_eq!(library.store.times_sent_again(notice).unwrap(), 0);
    assert_eq!(library.resend(notice), Ok(ana));
    assert_eq!(library.store.times_sent_again(notice).unwrap(), 1);
    let waiting = library.store.pending_emails(10).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, notice);
    assert_eq!(waiting[0].to.as_deref(), Some("ana@example.org"));
    assert_eq!(waiting[0].items.len(), 1, "it still lists its Items");
    // Both the failure and the new try are in the patron's History.
    let history = library.history(ana);
    assert_eq!(
        history
            .iter()
            .filter(|kind| kind.contains("notice"))
            .collect::<Vec<_>>(),
        ["circ.resend_notice", "circ.mark_notice"]
    );

    // It waits: sending it again changes nothing.
    assert_eq!(library.resend(notice), Err(ResendRefusal::StillPending));
    // Gone out, it keeps no address on the list and no line in the History.
    library.mark(notice, NoticeOutcome::Sent);
    let sent = library.center(NoticeAsk {
        state: Some(NoticeState::Sent),
        ..ASK
    });
    assert_eq!((sent.lines[0].because, &sent.lines[0].to), (None, &None));
    assert_eq!(library.history(ana).len(), history.len());
}

#[test]
fn the_last_failure_is_the_one_shown_and_an_old_one_has_no_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana, _) = queued(&dir);
    let notice = library.store.pending_emails(10).unwrap()[0].id;
    let because = || {
        library
            .center(NoticeAsk {
                patron: Some(ana),
                ..ASK
            })
            .lines[0]
            .because
    };
    library.mark(notice, NoticeOutcome::Failed);
    assert_eq!(because(), Some(FailedBecause::NotRecorded));
    library.resend(notice).unwrap();
    assert_eq!(because(), None);
    library.mark(
        notice,
        NoticeOutcome::NotDelivered(NoticeFailure::BadAddress),
    );
    assert_eq!(
        because(),
        Some(FailedBecause::Said(NoticeFailure::BadAddress))
    );
    // What the earlier version logged is still read.
    assert_eq!(
        serde_json::from_str::<NoticeOutcome>(r#""Failed""#).unwrap(),
        NoticeOutcome::Failed
    );
}

/// notices.md, items 21b and 21c.
#[test]
fn a_notice_refused_for_now_waits_apart_with_the_day_it_was_first_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana, _) = queued(&dir);
    let notice = library.store.pending_emails(10).unwrap()[0].id;
    let waits = |postponed: bool| -> Vec<NoticeId> {
        let (store, by) = (&library.store, Transport::Email);
        if postponed {
            let found = store.postponed(by, NoticeId(0), 10).unwrap();
            found.into_iter().map(|one| one.notice.id).collect()
        } else {
            let found = store.fresh(by, NoticeId(0), 10).unwrap();
            found.into_iter().map(|one| one.id).collect()
        }
    };
    assert_eq!((waits(false), waits(true)), (vec![notice], vec![]));

    let logged = library.history(ana);
    library.mark(notice, NoticeOutcome::Postponed { code: Some(450) });
    assert_eq!((waits(false), waits(true)), (vec![], vec![notice]));
    let postponed = &library.store.postponed(Transport::Email, NoticeId(0), 10);
    let postponed = &postponed.as_ref().unwrap()[0];
    assert_eq!(postponed.since, at("2026-11-19"));
    assert!(!postponed.others_went);
    assert!(
        library
            .store
            .postponed(Transport::Email, notice, 10)
            .unwrap()
            .is_empty(),
        "none after it"
    );
    // It waits as the others do, with the day, and nothing of it is in the patron's History.
    let page = library.center(ASK);
    assert_eq!(page.counts, [1, 1, 0, 0, 0]);
    let line = page.lines.iter().find(|line| line.id == notice).unwrap();
    assert_eq!((line.state, line.because), (NoticeState::ToSend, None));
    assert_eq!(line.done, Some(date(2026, 11, 19)));
    assert_eq!(library.history(ana), logged);
    assert_eq!(library.resend(notice), Err(ResendRefusal::StillPending));

    // Given up, it says so, and sent again it is tried as a new one.
    let gave_up = NoticeFailure::GaveUp { code: Some(450) };
    library.mark(notice, NoticeOutcome::NotDelivered(gave_up));
    let line = &library.center(NoticeAsk {
        state: Some(NoticeState::Failed),
        ..ASK
    });
    assert_eq!(line.lines[0].because, Some(FailedBecause::Said(gave_up)));
    library.resend(notice).unwrap();
    assert_eq!((waits(false), waits(true)), (vec![notice], vec![]));
}

/// notices.md, item 45a.
#[test]
fn only_what_may_be_the_librarys_own_fault_is_sent_again_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana, _) = queued(&dir);
    let notice = library.store.pending_emails(10).unwrap()[0].id;
    let of = |ask: NoticeAsk, since| {
        library
            .store
            .failed_by_the_library(StaffId(0), &ask, since)
            .unwrap()
    };
    let day = date(2026, 11, 19);
    for (why, wanted) in [
        (NoticeFailure::NotAccepted { code: 554 }, true),
        (NoticeFailure::NotTaken, true),
        (NoticeFailure::NoChannel, true),
        (NoticeFailure::BadAddress, false),
        (NoticeFailure::Refused { code: Some(550) }, false),
        (NoticeFailure::GaveUp { code: None }, false),
    ] {
        library.mark(notice, NoticeOutcome::NotDelivered(why));
        let expected = if wanted { vec![notice] } else { vec![] };
        assert_eq!(of(ASK, day), expected, "{why:?}");
        assert_eq!(of(ASK, date(2026, 11, 20)), [], "of before the days asked");
        library.resend(notice).unwrap();
    }
    library.mark(notice, NoticeOutcome::NotDelivered(NoticeFailure::NotTaken));
    let of_ana = NoticeAsk {
        patron: Some(ana),
        ..ASK
    };
    assert_eq!(of(of_ana, day), [notice]);
    let by_phone = NoticeAsk {
        channel: Some(Transport::Mobile),
        ..ASK
    };
    assert_eq!(of(by_phone, day), []);
}

#[test]
fn a_notice_is_not_sent_again_without_an_address_or_a_patron() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana, bia) = queued(&dir);
    let mail = library.store.pending_emails(10).unwrap()[0].id;
    let paper = library.store.pending_prints(StaffId(0), 10).unwrap()[0].id;
    library.mark(mail, NoticeOutcome::NotDelivered(NoticeFailure::BadAddress));
    library.set_email(ana, None);
    assert_eq!(
        library.resend(mail),
        Err(ResendRefusal::NoAddress {
            patron: ana,
            channel: Transport::Email,
        })
    );
    assert_eq!(library.center(ASK).counts, [0, 1, 0, 1, 0], "still failed");
    assert_eq!(library.resend(NoticeId(99)), Err(ResendRefusal::Gone));

    // A printed one needs no address.
    library.mark(paper, NoticeOutcome::Sent);
    assert_eq!(library.resend(paper), Ok(bia));
    assert_eq!(
        library.store.pending_prints(StaffId(0), 10).unwrap().len(),
        1
    );

    // An anonymized patron's notices leave the list and never go out again.
    library.mark(paper, NoticeOutcome::Sent);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "UPDATE patrons SET anonymized_at = '2026-11-20T10:00:00Z' WHERE id = ?1",
            [bia.0],
        )
        .unwrap();
    assert_eq!(library.center(ASK).counts, [0, 0, 0, 1, 0]);
    let of_bia = library.center(NoticeAsk {
        patron: Some(bia),
        ..ASK
    });
    assert_eq!(of_bia, NoticesPage::default());
    assert_eq!(library.resend(paper), Err(ResendRefusal::Gone));
}

#[test]
fn the_list_filters_counts_and_pages() {
    let dir = tempfile::tempdir().unwrap();
    let (library, ana, bia) = queued(&dir);
    let all = library.center(ASK);
    assert_eq!(all.counts, [1, 1, 0, 0, 0]);
    assert_eq!(all.total(None), 2);
    assert_eq!(all.patrons(), [ana, bia]);
    // The newest first, one a page.
    let page = |page| {
        library
            .center(NoticeAsk {
                page,
                per_page: 1,
                ..ASK
            })
            .lines
            .into_iter()
            .map(|line| line.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(page(1), [all.lines[0].id]);
    assert_eq!(page(2), [all.lines[1].id]);
    assert!(all.lines[0].id.0 > all.lines[1].id.0);
    assert!(page(3).is_empty());

    let only = |state, channel| {
        library
            .center(NoticeAsk {
                state,
                channel,
                ..ASK
            })
            .lines
            .into_iter()
            .map(|line| line.patron)
            .collect::<Vec<_>>()
    };
    assert_eq!(only(Some(NoticeState::ToPrint), None), [bia]);
    assert_eq!(only(Some(NoticeState::ToSend), None), [ana]);
    assert_eq!(only(None, Some(Transport::Print)), [bia]);
    assert!(only(None, Some(Transport::Mobile)).is_empty());
    // The counts follow the channel, not the state.
    let printed = library.center(NoticeAsk {
        state: Some(NoticeState::Sent),
        channel: Some(Transport::Print),
        ..ASK
    });
    assert_eq!((printed.counts, printed.lines.len()), ([0, 1, 0, 0, 0], 0));
}

#[test]
fn each_run_says_when_it_last_went_through_and_what_it_queued() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    assert_eq!(
        library.store.runs().unwrap(),
        RunName::ALL.map(|name| DailyRun {
            name,
            day: None,
            queued: None,
        })
    );
    drop(library);

    let dir = tempfile::tempdir().unwrap();
    let (library, ..) = queued(&dir);
    // The fines go every hour: the history of the tasks has their day.
    let tasks = |command| submit(&library.store, WriteCommand::Tasks(command));
    let moment = at("2026-11-19").timestamp();
    let begun = tasks(TaskCommand::Begin {
        task: Task::Fines,
        day: date(2026, 11, 19),
        at: moment,
    });
    let Ok(WriteOutput::Tasks(TaskOutput::Begun(run))) = begun else {
        panic!("{begun:?}");
    };
    let end = TaskEnd::done(3);
    tasks(TaskCommand::Finish {
        run,
        at: moment,
        end,
    })
    .unwrap();
    let runs = library.store.runs().unwrap();
    assert_eq!(
        runs[0],
        DailyRun {
            name: RunName::OverdueNotices,
            day: Some(date(2026, 11, 19)),
            queued: Some(2),
        }
    );
    assert_eq!(runs[1].day, None, "the due date notices never ran");
    let fines = runs.iter().find(|run| run.name == RunName::Fines).unwrap();
    assert_eq!((fines.day, fines.queued), (Some(date(2026, 11, 19)), None));

    // The next day without a loan three days late queues none, and says so.
    assert_eq!(library.run("2026-11-20"), 0);
    assert_eq!(
        library
            .store
            .runs()
            .unwrap()
            .into_iter()
            .next()
            .map(|run| (run.day, run.queued)),
        Some((Some(date(2026, 11, 20)), Some(0)))
    );
}
