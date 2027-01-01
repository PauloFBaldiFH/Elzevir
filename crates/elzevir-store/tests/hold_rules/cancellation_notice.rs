// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice of a hold the library cancels with a reason (docs/specs/circulation/holds.md,
//! item 24), against the recording of `tools/koha-parity/hold_cancellation_notice.pl`.

use elzevir_app::hold_reasons::{CancellationReasonId, ReasonChange};
use elzevir_app::holds::HoldCancellation;
use elzevir_app::loans::LoanDesk;
use elzevir_app::notice_center::ResendRefusal;
use elzevir_app::notices::{
    CancelledHoldAbout, NoticeAbout, NoticeFailure, NoticeId, NoticeOutcome, NoticeQueue,
    PendingNotice,
};
use elzevir_app::waiting_holds::{WaitingAction, WaitingHoldsChange};
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use rusqlite::Connection;

use super::*;

const ORACLE: &str = include_str!("koha-hold-cancellation-notice.tsv");
const ITEM: &str = "000A";
const REASON: &str = "Exemplar extraviado";

/// How staff cancel: on the patron record, or on the ticked rows of the waiting list.
#[derive(Clone, Copy, PartialEq)]
enum From {
    Record,
    WaitingList,
}

struct Case {
    library: Library,
    patron: PatronId,
    hold: HoldId,
}

impl Case {
    /// A hold in the state `found`, of a patron with the address `email`, in a library
    /// that has saved the notice's text or not.
    fn new(own_text: bool, email: Option<&str>, found: Option<&str>) -> Self {
        let library = library(Some("1"));
        library.item(ITEM, ItemStatus::default());
        let patron = library.patron("000901");
        assert_eq!(library.hold(patron, ITEM, HoldLevel::Record, false), Ok(1));
        let hold = library
            .store
            .holds(patron, date(2026, 11, 20))
            .unwrap()
            .first()
            .unwrap()
            .id;
        let case = Self {
            library,
            patron,
            hold,
        };
        case.db()
            .execute("UPDATE patrons SET email = ?1", [email])
            .unwrap();
        case.db()
            .execute(
                "UPDATE holds SET found = ?1, priority = ?1 IS NULL,
                        item_id = CASE WHEN ?1 IS NOT NULL THEN (SELECT id FROM items) END",
                [found],
            )
            .unwrap();
        case.circulate(CirculationCommand::ChangeCancellationReason(
            ReasonChange::Add {
                name: REASON.to_owned(),
            },
        ));
        if own_text {
            case.circulate(CirculationCommand::SetNoticeText {
                kind: NoticeTextKind::HoldCancelled,
                branch: None,
                language: None,
                text: Some(NoticeText {
                    subject: "Cancelada".to_owned(),
                    body: "{name}: {title}, {reason}".to_owned(),
                }),
                read: None,
            });
        }
        case
    }

    fn db(&self) -> Connection {
        Connection::open(self.library.dir.path().join("elzevir.db")).unwrap()
    }

    fn circulate(&self, command: CirculationCommand) {
        submit(&self.library.store, WriteCommand::Circulation(command)).unwrap();
    }

    fn cancel(&self, from: From, with_reason: bool) {
        let reason = with_reason.then(|| {
            self.db()
                .query_row("SELECT id FROM hold_cancellation_reasons", [], |row| {
                    row.get(0).map(CancellationReasonId)
                })
                .unwrap()
        });
        let at = AT.parse().unwrap();
        self.circulate(match from {
            From::Record => CirculationCommand::CancelHold(HoldCancellation {
                patron: self.patron,
                hold: self.hold,
                at,
                by_patron: false,
                reason,
            }),
            From::WaitingList => CirculationCommand::ActOnWaitingHolds(WaitingHoldsChange {
                holds: vec![self.hold],
                action: WaitingAction::Cancel(reason),
                at,
            }),
        });
        assert_eq!(self.count("holds"), 0);
    }

    fn mark(&self, notice: NoticeId, outcome: NoticeOutcome) {
        self.circulate(CirculationCommand::MarkNotice {
            notice,
            outcome,
            at: AT.parse().unwrap(),
        });
    }

    fn resend(&self, notice: NoticeId) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::ResendNotice { notice }),
        )
    }

    fn count(&self, table: &str) -> i64 {
        self.db()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    /// The transport and the status of each notice queued.
    fn queued(&self) -> Vec<(String, String)> {
        self.db()
            .prepare("SELECT transport, status FROM notices WHERE kind = 'HOLD_CANCELLATION'")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn pending(&self) -> Vec<PendingNotice> {
        self.library.store.pending_emails(10).unwrap()
    }
}

/// Koha keeps a letter for each branch; Elzevir one for the library, so the recorded case
/// of a letter only for the pickup branch, which Koha does not use, has no counterpart.
#[test]
fn the_notice_goes_when_koha_queues_its_letter() {
    let mut seen = 0;
    for line in ORACLE.lines().filter(|line| line.starts_with("notice\t")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [_, name, messages, transport, status, _, content] = fields[..] else {
            panic!("{line}");
        };
        if name == "letter of the pickup branch" {
            continue;
        }
        seen += 1;
        let found = [("waiting", "W"), ("in transit", "T")]
            .into_iter()
            .find(|(state, _)| name.ends_with(state))
            .map(|(_, found)| found);
        let email = (!name.ends_with("no address")).then_some("ana@example.org");
        let case = Case::new(!name.starts_with("no letter"), email, found);
        case.cancel(From::Record, !name.ends_with("no reason"));

        let queued = case.queued();
        assert_eq!(queued.len().to_string(), messages, "{name}");
        if queued.is_empty() {
            assert_eq!(content, "-", "{name}");
            continue;
        }
        // Koha looks for the address when it sends, and fails a message without one then.
        let expected = if email.is_some() { status } else { "failed" };
        assert_eq!(queued, [(transport.to_owned(), expected.to_owned())]);
        assert!(content.starts_with("Ana Ficticio|"), "{content}");
        assert_eq!(case.pending().len(), usize::from(email.is_some()), "{name}");
    }
    assert_eq!(seen, 7);
}

#[test]
fn both_ways_of_cancelling_say_the_title_and_the_reason() {
    for from in [From::Record, From::WaitingList] {
        let case = Case::new(true, Some(" ana@example.org "), Some("W"));
        case.cancel(from, true);
        let pending = case.pending();
        let [notice] = &pending[..] else {
            panic!("{pending:?}");
        };
        assert_eq!(notice.to.as_deref(), Some("ana@example.org"));
        assert_eq!(notice.name, "Ana Leitora");
        assert_eq!(notice.library, "Central");
        assert_eq!(
            notice.about,
            NoticeAbout::HoldCancelled(CancelledHoldAbout {
                title: "Dom Casmurro".to_owned(),
                reason: REASON.to_owned(),
            })
        );
        assert!(notice.text.is_some());
    }
}

/// The hold is over: once the notice has gone, nothing keeps the title, and it cannot go
/// again (notices.md, item 46).
#[test]
fn the_title_and_the_reason_go_when_the_notice_is_sent() {
    let case = Case::new(true, Some("ana@example.org"), None);
    case.cancel(From::Record, true);
    assert_eq!(case.count("notice_cancelled_holds"), 1);
    let notice = case.pending().first().unwrap().id;
    case.mark(notice, NoticeOutcome::Sent);
    assert_eq!(case.count("notice_cancelled_holds"), 0);
    assert_eq!(case.queued().len(), 1);
    assert!(matches!(
        case.resend(notice),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Resend(ResendRefusal::Forgotten)
        )))
    ));
    assert!(case.pending().is_empty());
}

/// One that failed, on the way or for want of an address, goes again with what it said.
#[test]
fn a_failed_notice_goes_again_with_its_title_and_reason() {
    for email in [Some("ana@example.org"), None] {
        let case = Case::new(true, email, None);
        case.cancel(From::Record, true);
        let notice = NoticeId(
            case.db()
                .query_row("SELECT id FROM notices", [], |row| row.get(0))
                .unwrap(),
        );
        if email.is_some() {
            case.mark(
                notice,
                NoticeOutcome::NotDelivered(NoticeFailure::BadAddress),
            );
        }
        assert!(case.pending().is_empty());
        case.db()
            .execute("UPDATE patrons SET email = 'nova@example.org'", [])
            .unwrap();
        case.resend(notice).unwrap();
        let pending = case.pending();
        let [again] = &pending[..] else {
            panic!("{pending:?}");
        };
        assert_eq!(again.to.as_deref(), Some("nova@example.org"));
        let NoticeAbout::HoldCancelled(about) = &again.about else {
            panic!("{again:?}");
        };
        assert_eq!(about.title, "Dom Casmurro");
        assert_eq!(about.reason, REASON);
    }
}

#[test]
fn anonymizing_the_patron_takes_what_the_pending_notice_says() {
    let case = Case::new(true, Some("ana@example.org"), None);
    case.cancel(From::Record, true);
    submit(
        &case.library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(case.patron)),
    )
    .unwrap();
    assert_eq!(case.count("notice_cancelled_holds"), 0);
    assert!(case.pending().is_empty());
}
