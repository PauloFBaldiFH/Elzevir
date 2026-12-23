// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices of a renewal and of a hold placed, through the real store
//! (docs/specs/circulation/renewal-and-hold-placed-notices.md).

use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::notice_center::ResendRefusal;
use elzevir_app::notices::{NoticeFailure, NoticeId, PendingNotice, PlacedHoldAbout};

use super::*;

mod failed;
mod loan_notes;

const DAY: &str = "2026-12-02";
const ANA: Option<&str> = Some("ana@example.org");

/// The checkout message by e-mail, and no other.
const CHECKOUTS: DueNotices = DueNotices {
    checkin: None,
    ..BOTH
};

impl Library {
    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn turn_on(&self, columns: &[&str]) {
        for column in columns {
            let sql = format!("UPDATE circulation_settings SET {column} = 1");
            assert_eq!(self.sql().execute(&sql, []).unwrap(), 1);
        }
    }

    fn branch_email(&self, branch: BranchId, email: Option<&str>) {
        self.sql()
            .execute(
                "UPDATE branches SET email = ?2 WHERE id = ?1",
                rusqlite::params![branch.0, email],
            )
            .unwrap();
    }

    fn circulate(
        &self,
        command: CirculationCommand,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(&self.store, WriteCommand::Circulation(command))
    }

    fn renew(&self, barcode: &str, desk: Option<BranchId>, by_patron: Option<PatronId>) -> bool {
        self.circulate(CirculationCommand::Renew(RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: false,
            exception: None,
            desk,
            at: at(DAY),
            by_patron,
        }))
        .is_ok()
    }

    /// Places a hold on the record of `barcode`, to pick up at the annex.
    fn hold(&self, patron: PatronId, barcode: &str) -> bool {
        self.circulate(CirculationCommand::PlaceHold(HoldRequest {
            patron,
            barcode: barcode.to_owned(),
            level: HoldLevel::Record,
            pickup: self.annex,
            at: at(DAY),
            by_patron: true,
            from: None,
            until: None,
            from: None,
            until: None,
            note: None,
            from: None,
            until: None,
            note: None,
            from: None,
            until: None,
            note: None,
            exception: None,
            from: None,
            until: None,
            note: None,
            exception: None,
            from: None,
            until: None,
            note: None,
            exception: None,
        }))
        .is_ok()
    }

    /// Lets a patron hold a record, one hold each.
    fn set_hold_rules(&self) {
        let rule = |name: &str, value: &str| (name.to_owned(), Some(value.to_owned()));
        self.circulate(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                rule("reservesallowed", "5"),
                rule("holds_per_record", "1"),
                rule("holds_per_day", "5"),
                rule("onshelfholds", "1"),
            ],
        }))
        .unwrap();
    }

    fn mark(&self, notice: NoticeId, outcome: NoticeOutcome) -> WriteOutput {
        self.circulate(CirculationCommand::MarkNotice {
            notice,
            outcome,
            at: at(DAY),
        })
        .unwrap()
    }

    fn emails(&self) -> Vec<PendingNotice> {
        self.store.pending_emails(10).unwrap()
    }

    fn titles_kept(&self) -> i64 {
        self.sql()
            .query_row("SELECT count(*) FROM notice_placed_holds", [], |row| {
                row.get(0)
            })
            .unwrap()
    }
}

/// Item 2 and edge cases 1 and 3: whoever renews, one notice until the sender runs, from the
/// desk's branch or, without a desk, from the one that holds the Item.
#[test]
fn a_renewal_tells_whoever_wants_the_checkout_message() {
    let library = library();
    let ana = library.patron("1", ANA, CHECKOUTS);
    let bia = library.patron("2", Some("bia@example.org"), DueNotices::default());
    for (barcode, patron) in [("0001", ana), ("0002", ana), ("0003", bia)] {
        library.item(barcode);
        library.lend(barcode, patron, "2026-12-01");
    }
    let lent = library.emails();
    library.mark(lent[0].id, NoticeOutcome::Sent);
    assert!(library.renew("0001", None, Some(ana)));
    assert!(library.emails().is_empty(), "the choice is off");

    library.turn_on(&["renewal_notice"]);
    assert!(library.renew("0001", None, Some(ana)));
    assert!(library.renew("0002", Some(library.central), None));
    assert!(library.renew("0003", None, Some(bia)));
    let told = library.emails();
    assert_eq!(told.len(), 1, "one notice, and none for who did not ask");
    assert_eq!(told[0].about, NoticeAbout::Renewed);
    assert_eq!(told[0].library, "Anexo", "the Item is where it was lent");
    let due = |barcode: &str| {
        let text: String = library
            .sql()
            .query_row(
                "SELECT l.due FROM loans l JOIN items i ON i.id = l.item_id WHERE i.barcode = ?1",
                [barcode],
                |row| row.get(0),
            )
            .unwrap();
        text.parse::<Zoned>().unwrap()
    };
    let mut items: Vec<_> = told[0]
        .items
        .iter()
        .map(|item| (item.barcode.clone(), item.due.clone().unwrap()))
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        items,
        [
            ("0001".to_owned(), due("0001")),
            ("0002".to_owned(), due("0002"))
        ]
    );

    // Edge case 2: the third renewal is over the limit of the rules.
    library.mark(told[0].id, NoticeOutcome::Sent);
    assert!(library.renew("0001", Some(library.central), None));
    assert_eq!(library.emails()[0].library, "Central");
    library.mark(library.emails()[0].id, NoticeOutcome::Sent);
    assert!(!library.renew("0001", None, Some(ana)));
    assert!(library.emails().is_empty());
}

/// Item 2 and edge case 5: the automatic renewals tell as any other renewal does.
#[test]
fn an_automatic_renewal_tells_too() {
    let library = library();
    library.turn_on(&["renewal_notice"]);
    let ana = library.patron("1", ANA, CHECKOUTS);
    library.item("0001");
    library.lend("0001", ana, "2026-12-01");
    library.mark(library.emails()[0].id, NoticeOutcome::Sent);
    library
        .sql()
        .execute_batch("UPDATE loans SET auto_renew = 1; UPDATE patrons SET auto_renew = 1;")
        .unwrap();
    library
        .circulate(CirculationCommand::AutoRenew {
            at: at("2026-12-16"),
        })
        .unwrap();
    let told = library.emails();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].about, NoticeAbout::Renewed);
}

/// Edge case 4: the renewals of a day without an address fail in one notice.
#[test]
fn a_renewal_without_an_address_fails_once_a_day() {
    let library = library();
    library.turn_on(&["renewal_notice"]);
    let ana = library.patron("1", None, CHECKOUTS);
    for barcode in ["0001", "0002"] {
        library.item(barcode);
        library.lend(barcode, ana, "2026-12-01");
        assert!(library.renew(barcode, None, None));
    }
    let failed: Vec<_> = library
        .queued()
        .into_iter()
        .filter(|(kind, ..)| kind == "RENEWED")
        .collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].2, "failed");
}

/// Items 4 to 6 and edge cases 1, 2 and 7: the patron hears from the pickup branch, and the
/// library at the patron's own branch.
#[test]
fn a_hold_placed_tells_the_patron_and_the_library() {
    let library = library();
    library.item("0001");
    library.branch_email(library.central, Some(" balcao@example.org "));
    let ana = library.patron("1", ANA, DueNotices::default());
    let bia = library.patron("2", None, DueNotices::default());
    let caio = library.patron("3", Some("caio@example.org"), DueNotices::default());
    let dani = library.patron("4", Some("dani@example.org"), DueNotices::default());
    library.set_hold_rules();
    assert!(library.hold(ana, "0001"));
    assert!(library.emails().is_empty(), "both choices are off");

    library.turn_on(&["hold_placed_patron_email", "hold_placed_library_email"]);
    assert!(!library.hold(ana, "0001"), "one hold a record");
    assert!(library.emails().is_empty(), "a refused hold tells nobody");
    assert!(library.hold(caio, "0001"));
    let told = library.emails();
    let about = |to_library, card: &str| {
        NoticeAbout::HoldPlaced(PlacedHoldAbout {
            to_library,
            title: "Dom Casmurro".to_owned(),
            pickup: "Anexo".to_owned(),
            card: card.to_owned(),
        })
    };
    let seen: Vec<_> = told
        .iter()
        .map(|n| {
            (
                n.to.as_deref().unwrap(),
                n.library.as_str(),
                n.about.clone(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("balcao@example.org", "Central", about(true, "3")),
            ("caio@example.org", "Anexo", about(false, "3")),
        ]
    );
    // A patron without an address: only the library hears; a branch without one: only the
    // patron does.
    for notice in &told {
        library.mark(notice.id, NoticeOutcome::Sent);
    }
    assert!(library.hold(bia, "0001"));
    assert_eq!(library.emails().len(), 1);
    assert_eq!(library.emails()[0].about, about(true, "2"));
    library.mark(library.emails()[0].id, NoticeOutcome::Sent);
    library.branch_email(library.central, Some("  "));
    assert!(library.hold(dani, "0001"));
    assert_eq!(library.emails().len(), 1);
    assert_eq!(library.emails()[0].about, about(false, "4"));
}

/// Items 6 and 8: the title goes with the message, one that failed keeps it, and the message
/// to the library goes again to the branch's address of now.
#[test]
fn a_message_that_went_forgets_the_title_and_one_that_failed_goes_again() {
    let library = library();
    library.item("0001");
    library.set_hold_rules();
    library.branch_email(library.central, Some("antigo@example.org"));
    library.turn_on(&["hold_placed_patron_email", "hold_placed_library_email"]);
    let ana = library.patron("1", ANA, DueNotices::default());
    assert!(library.hold(ana, "0001"));
    let told = library.emails();
    let (to_library, to_patron) = (told[0].id, told[1].id);
    assert_eq!(library.titles_kept(), 2);
    library.mark(to_patron, NoticeOutcome::Sent);
    assert_eq!(library.titles_kept(), 1);
    let resend = |notice| library.circulate(CirculationCommand::ResendNotice { notice });
    let refused = |notice, why: ResendRefusal| {
        let answer = resend(notice);
        assert!(
            matches!(&answer, Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal)))
                if *refusal == why.into()),
            "{answer:?}"
        );
    };
    refused(to_patron, ResendRefusal::Forgotten);

    // The failure is about the branch's address, so the patron's record says nothing.
    let marked = library.mark(
        to_library,
        NoticeOutcome::NotDelivered(NoticeFailure::BadAddress),
    );
    assert!(matches!(
        marked,
        WriteOutput::Circulation(CirculationOutput::NoticeMarked { undelivered: None })
    ));
    library.branch_email(library.central, None);
    refused(to_library, ResendRefusal::NoBranchAddress);
    library.branch_email(library.central, Some("novo@example.org"));
    resend(to_library).unwrap();
    let again = library.emails();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].to.as_deref(), Some("novo@example.org"));

    // Edge case 6 and 8: the hold may end first; anonymizing forgets the title.
    library.sql().execute("DELETE FROM holds", []).unwrap();
    assert_eq!(library.emails().len(), 1);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(ana)),
    )
    .unwrap();
    assert!(library.emails().is_empty());
    assert_eq!(library.titles_kept(), 0);
}

/// Item 5: before it is saved, the choice says how many branches would receive nothing.
#[test]
fn the_preview_counts_the_branches_without_an_address() {
    let library = library();
    library.branch_email(library.annex, Some("anexo@example.org"));
    let preview = |choice, on| {
        library
            .store
            .impact(choice, ChoiceValue::Boolean(on), &at(DAY))
            .unwrap()
    };
    assert_eq!(
        preview(ChoiceKey::HoldPlacedLibraryEmail, true),
        Some(Impact::BranchesWithoutEmail {
            branches: 2,
            without: 1
        })
    );
    assert_eq!(preview(ChoiceKey::HoldPlacedLibraryEmail, false), None);
    assert_eq!(preview(ChoiceKey::HoldPlacedPatronEmail, true), None);
}
