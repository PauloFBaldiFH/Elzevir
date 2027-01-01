// SPDX-License-Identifier: GPL-3.0-or-later
//! A notice about something already settled does not go out
//! (docs/specs/circulation/notices.md, item 21a): declared from `notices.rs`, whose library it
//! uses. These are the audit's probes of finding RES-4 with their assertions inverted.

use elzevir_app::holds::{HoldAside, HoldCancellation, HoldLevel, HoldRequest};
use elzevir_app::loans::CheckinRequest;
use elzevir_app::notice_center::{NoticeAsk, NoticeState, ResendRefusal};
use elzevir_app::notices::NoticeId;
use elzevir_domain::due_notice::{DueNotice, DueNotices};

use super::*;

/// Ana's overdue notice of two loans by e-mail and Bia's of one on paper, queued on
/// 2026-11-19.
fn queued(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    let bia = library.patron("2", library.adults, None);
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend("0002", ana, library.central, "2026-11-02");
    library.lend("0003", bia, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    assert_eq!(library.run("2026-11-19"), 2);
    library
}

impl Library {
    fn returns(&self, barcode: &str) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.central,
                at: at("2026-11-20"),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        )
        .unwrap();
    }

    /// The barcodes of each e-mail to send, and of each notice to print.
    fn going_out(&self) -> (Vec<String>, Vec<String>) {
        let barcodes = |notices: Vec<elzevir_app::notices::PendingNotice>| -> Vec<String> {
            notices
                .iter()
                .map(|notice| {
                    let items: Vec<&str> = notice
                        .items
                        .iter()
                        .map(|item| item.barcode.as_str())
                        .collect();
                    items.join(" ")
                })
                .collect()
        };
        (
            barcodes(self.store.pending_emails(10).unwrap()),
            barcodes(self.store.pending_prints(StaffId(0), 10).unwrap()),
        )
    }

    fn settled(&self) -> Vec<NoticeId> {
        let page = self
            .store
            .center(
                StaffId(0),
                &NoticeAsk {
                    state: Some(NoticeState::Settled),
                    channel: None,
                    patron: None,
                    page: 1,
                    per_page: 50,
                },
            )
            .unwrap();
        page.lines.iter().map(|line| line.id).collect()
    }
}

#[test]
fn a_notice_of_loans_returned_since_is_neither_sent_nor_printed() {
    let dir = tempfile::tempdir().unwrap();
    let library = queued(&dir);
    let all = (vec!["0001 0002".to_owned()], vec!["0003".to_owned()]);
    assert_eq!(library.going_out(), all);
    assert_eq!(library.settled(), []);

    // One of Ana's two is back: hers goes out with the other. Bia's has nothing left to say.
    library.returns("0001");
    library.returns("0003");
    assert_eq!(library.going_out(), (vec!["0002".to_owned()], Vec::new()));
    let settled = library.settled();
    assert_eq!(settled.len(), 1);
    let work = library
        .store
        .circulation_work(StaffId(0), &at("2026-11-20"), None)
        .unwrap();
    assert_eq!(work.notices_to_print, 0);
    library.returns("0002");
    assert_eq!(library.going_out(), (Vec::new(), Vec::new()));
    assert_eq!(library.settled().len(), 2);

    // Asking for it by hand is refused, and the row stays, for the desk to see.
    let again = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ResendNotice { notice: settled[0] }),
    );
    assert!(
        matches!(
            again,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Resend(
                    ResendRefusal::StillPending | ResendRefusal::NoLongerWaiting
                )
            )))
        ),
        "{again:?}"
    );
}

#[test]
fn a_notice_already_sent_is_not_sent_again_once_the_book_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = queued(&dir);
    let notice = library.store.pending_emails(10).unwrap()[0].id;
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::MarkNotice {
            notice,
            outcome: NoticeOutcome::Failed,
            at: at("2026-11-19"),
        }),
    )
    .unwrap();
    library.returns("0001");
    library.returns("0002");
    let again = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ResendNotice { notice }),
    );
    assert!(
        matches!(
            again,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Resend(ResendRefusal::NoLongerWaiting)
            )))
        ),
        "{again:?}"
    );
}

#[test]
fn a_hold_cancelled_since_calls_nobody_to_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    let bia = library.patron("2", library.adults, Some("bia@example.org"));
    library.lend("0001", ana, library.central, "2026-11-02");
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron: bia,
            notices: DueNotices {
                hold: Some(DueNotice::email(false)),
                ..DueNotices::default()
            },
            read: None,
        }),
    )
    .unwrap();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("5".to_owned()))],
        })),
    )
    .unwrap();
    let Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: bia,
            barcode: "0001".to_owned(),
            level: HoldLevel::Record,
            pickup: library.central,
            from: None,
            until: None,
            note: None,
            at: at("2026-11-10"),
            send: None,
            by_patron: false,
        })),
    ) else {
        panic!("no hold");
    };
    library.returns("0001");
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold: placed.hold,
            barcode: "0001".to_owned(),
            desk: library.central,
            branch_desk: None,
            at: at("2026-11-20"),
        })),
    )
    .unwrap();
    assert_eq!(library.going_out().0, ["0001"]);
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::CancelHold(HoldCancellation {
            patron: bia,
            hold: placed.hold,
            reason: None,
            by_patron: false,
            at: at("2026-11-21"),
        })),
    )
    .unwrap();
    assert_eq!(library.going_out().0, Vec::<String>::new());
    assert_eq!(library.settled().len(), 1);
}
