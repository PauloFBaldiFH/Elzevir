// SPDX-License-Identifier: GPL-3.0-or-later
//! A hold that asks for a loan to be returned sooner (docs/specs/circulation/recall.md). The
//! rules themselves are compared with the oracle in `elzevir_domain::recall`.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::hold_queue::HoldMove;
use elzevir_app::holds::{HoldCancellation, HoldSuspensionRequest, Suspension, SuspensionChange};
use elzevir_app::loans::{LoanDesk as _, RenewRefusal, RenewRequest};
use elzevir_app::modules::{
    Module, ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings as _,
};
use elzevir_app::notices::{NoticeAbout, NoticeQueue as _};
use elzevir_app::patrons::Retention;
use elzevir_app::recalls::{
    AskRecall, LoanId, RecallCommand, RecallDone, RecallOfHold, RecallPreview, RecallRefused,
    RowRecall,
};
use elzevir_app::staff::StaffId;
use elzevir_app::trail::{TrailReader as _, What, describe};
use elzevir_app::undo_checkout::UndoCheckout;
use elzevir_domain::catalog::Money;
use elzevir_domain::recall::RecallRefusal;
use elzevir_domain::renewal::RenewalRefusal;
use jiff::{ToSpan as _, Zoned};

use super::*;

fn now() -> Zoned {
    AT.parse().unwrap()
}

/// Two copies on loan, the first for 14 days and the second for 14 too, and the recalls on.
struct Recalls {
    library: Library,
    borrower: PatronId,
}

impl Recalls {
    fn new(values: &[(&str, &str)]) -> Self {
        let library = library(Some("1"));
        for barcode in ["0001", "0002"] {
            library.item(barcode, ItemStatus::default());
        }
        let borrower = library.patron("0");
        library.lend(borrower, "0001");
        library.lend(borrower, "0002");
        let recalls = Self { library, borrower };
        recalls.switch(true).unwrap();
        recalls.rules(&[("renewalsallowed", "3"), ("renewalperiod", "14")]);
        recalls.rules(values);
        recalls
    }

    /// The usual rules: three recalls in all, and one of each title.
    fn usual() -> Self {
        Self::new(&[("recalls_allowed", "3"), ("recalls_per_record", "1")])
    }

    fn switch(&self, on: bool) -> Result<(), ModuleError> {
        let store = &self.library.store;
        let states = store.modules().unwrap();
        let kept = states.iter().find(|one| one.module == Module::Recalls);
        let row_version = kept.unwrap().row_version;
        store.change_module(
            StaffId(1),
            ModuleCommand::Switch {
                module: Module::Recalls,
                on,
                row_version,
            },
        )
    }

    fn rules(&self, values: &[(&str, &str)]) {
        self.send(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        }))
        .unwrap();
    }

    fn send(&self, command: CirculationCommand) -> Result<CirculationOutput, CirculationRefusal> {
        match submit(&self.library.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// A new patron with a hold of the title, or of the Item with `barcode` alone.
    fn waits(&self, card: &str, barcode: Option<&str>) -> (PatronId, HoldId) {
        let patron = self.library.patron(card);
        let level = match barcode {
            Some(_) => HoldLevel::Item,
            None => HoldLevel::Record,
        };
        self.library
            .hold(patron, barcode.unwrap_or("0002"), level, false)
            .unwrap();
        let holds = self.library.store.holds(patron, now().date()).unwrap();
        (patron, holds.first().unwrap().id)
    }

    fn page(&self, hold: HoldId) -> RecallOfHold {
        self.library.store.recall_of(hold, &now()).unwrap().unwrap()
    }

    fn may(&self, hold: HoldId) -> RecallPreview {
        match self.page(hold) {
            RecallOfHold::Possible(may) => may,
            other => panic!("{other:?}"),
        }
    }

    fn why_not(&self, hold: HoldId) -> RecallRefusal {
        match self.page(hold) {
            RecallOfHold::Refused { refusal, .. } => refusal,
            other => panic!("{other:?}"),
        }
    }

    fn recall(&self, command: RecallCommand) -> Result<RecallDone, RecallRefused> {
        match self.send(CirculationCommand::Recall(command)) {
            Ok(CirculationOutput::Recalled(done)) => Ok(*done),
            Err(CirculationRefusal::Recall(refusal)) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// Asks for what the page of the hold shows.
    fn ask(&self, hold: HoldId) -> RecallDone {
        let may = self.may(hold);
        self.recall(RecallCommand::Ask(AskRecall {
            hold,
            loan: may.loan,
            due: may.due,
            at: now(),
            patron: None,
        }))
        .unwrap()
    }

    /// The due date of the loan with this barcode, and the one it had before a recall.
    fn due(&self, barcode: &str) -> (Zoned, Option<Zoned>) {
        let loans = self
            .library
            .store
            .loans(self.borrower, None, now().date())
            .unwrap();
        let loan = loans.into_iter().find(|loan| loan.barcode == barcode);
        let loan = loan.unwrap();
        (loan.due, loan.recalled_from)
    }

    fn renew(&self, barcode: &str) -> Result<(), RenewRefusal> {
        let renewed = self.send(CirculationCommand::Renew(RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: false,
            exception: None,
            chosen_due: None,
            desk: Some(self.library.central),
            at: now(),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
        }));
        match renewed {
            Ok(_) => Ok(()),
            Err(CirculationRefusal::Renew(refusal)) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn check_in(&self, barcode: &str) {
        self.check_in_at(barcode, now());
    }

    /// The fine the return charged.
    fn check_in_at(&self, barcode: &str, at: Zoned) -> Option<Money> {
        let returned = self.send(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk: self.library.central,
            at,
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }));
        match returned {
            Ok(CirculationOutput::CheckedIn(done)) => done.fine,
            other => panic!("{other:?}"),
        }
    }

    /// The daily run at `at`, and then the fine of each late loan, in cents, by its barcode.
    fn fines(&self, at: Zoned) -> Vec<(String, i64)> {
        self.send(CirculationCommand::ChargeOverdues { at })
            .unwrap();
        self.library
            .store
            .readers()
            .read(|c| {
                c.prepare(
                    "SELECT i.barcode, a.amount
                     FROM account_lines a JOIN items i ON i.id = a.item_id
                     WHERE a.debit_type = 'OVERDUE' ORDER BY i.barcode",
                )?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
            })
            .unwrap()
    }
}

#[test]
fn a_recall_shortens_one_loan_and_stops_only_its_renewal() {
    let recalls = Recalls::usual();
    let (reader, hold) = recalls.waits("1", None);
    let (due, _) = recalls.due("0001");
    let done = recalls.ask(hold);
    let sooner = now()
        .date()
        .checked_add(5.days())
        .unwrap()
        .to_datetime(due.time())
        .to_zoned(due.time_zone().clone())
        .unwrap();
    assert_eq!(
        (done.patron, done.borrower, &done.before, &done.due),
        (reader, recalls.borrower, &due, &sooner)
    );
    assert_eq!(done.passed, []);
    assert_eq!(recalls.due("0001"), (sooner.clone(), Some(due.clone())));
    assert_eq!(recalls.due("0002"), (due.clone(), None));
    let RecallOfHold::Open(open) = recalls.page(hold) else {
        panic!("not open");
    };
    assert_eq!((open.barcode.as_str(), &open.due), ("0001", &sooner));
    assert_eq!(recalls.library.store.open_recalls().unwrap(), [open]);
    assert_eq!(
        recalls.renew("0001"),
        Err(RenewRefusal::Refused(RenewalRefusal::Recalled))
    );
    // The hold alone stops the other copy, as it did before.
    assert_eq!(
        recalls.renew("0002"),
        Err(RenewRefusal::Refused(RenewalRefusal::OnHold))
    );
    // The patron asks for no other loan, and the same hold not twice.
    let again = RecallCommand::Ask(AskRecall {
        hold,
        loan: LoanId(1),
        due: sooner,
        at: now(),
        patron: None,
    });
    assert!(matches!(
        recalls.recall(again),
        Err(RecallRefused::Rules(RecallRefusal::TooManyOnRecord {
            open: 1,
            ..
        }))
    ));
}

#[test]
fn a_recall_withdrawn_gives_no_day_back_and_the_loan_renews_again() {
    let recalls = Recalls::usual();
    let (patron, hold) = recalls.waits("1", None);
    let done = recalls.ask(hold);
    let withdrawn = recalls.recall(RecallCommand::Withdraw(hold)).unwrap();
    assert_eq!(
        (withdrawn.before, withdrawn.due),
        (done.before, done.due.clone())
    );
    assert_eq!(recalls.due("0001"), (done.due, None));
    assert_eq!(
        recalls.recall(RecallCommand::Withdraw(hold)),
        Err(RecallRefused::NoRecall)
    );
    assert_eq!(
        recalls.renew("0001"),
        Err(RenewRefusal::Refused(RenewalRefusal::OnHold))
    );
    recalls
        .send(CirculationCommand::CancelHold(HoldCancellation {
            patron,
            hold,
            at: now(),
            by_patron: false,
            reason: None,
        }))
        .unwrap();
    assert_eq!(recalls.renew("0001"), Ok(()));
}

#[test]
fn the_return_and_the_end_of_the_hold_end_the_recall() {
    let recalls = Recalls::usual();
    let (_, hold) = recalls.waits("1", None);
    recalls.ask(hold);
    assert_eq!(
        recalls.switch(false),
        Err(ModuleError::Refused(ModuleRefusal::OpenRecalls(1)))
    );
    recalls.check_in("0001");
    assert_eq!(recalls.library.store.open_recalls().unwrap(), []);
    assert_eq!(recalls.switch(false), Ok(()));
}

/// Neither patron keeps a reading history, so each leaves the line of the recall once the
/// loan or the hold that put them there has ended (lgpd.md, item 35b).
#[test]
fn each_patron_leaves_the_line_when_their_own_part_has_ended() {
    let recalls = Recalls::usual();
    let (patron, hold) = recalls.waits("1", None);
    recalls.ask(hold);
    let named = |of: PatronId| {
        let trail = recalls
            .library
            .store
            .trail(AuditEntity::Patron, of.0, 0, 50);
        let line = What::Recalled { hold: hold.0 };
        let entries = trail.unwrap().entries;
        entries.iter().any(|entry| describe(entry, None) == line)
    };
    let daily = |days: i64| {
        let command = PatronCommand::ApplyRetention {
            today: now().date() + days.days(),
            retention: Retention::default(),
        };
        submit(&recalls.library.store, WriteCommand::Patrons(command)).unwrap();
    };
    daily(1);
    assert!(named(recalls.borrower) && named(patron));
    recalls.check_in("0001");
    daily(2);
    assert!(!named(recalls.borrower) && named(patron));
    recalls
        .send(CirculationCommand::CancelHold(HoldCancellation {
            patron,
            hold,
            at: now(),
            by_patron: false,
            reason: None,
        }))
        .unwrap();
    daily(3);
    assert!(!named(patron));
}

/// recall.md, edge case 7.
#[test]
fn a_checkout_undone_gives_the_hold_back_with_its_recall() {
    let recalls = Recalls::usual();
    let (patron, hold) = recalls.waits("1", None);
    recalls.ask(hold);
    recalls.library.item("0003", ItemStatus::default());
    let lent = recalls.send(CirculationCommand::Checkout(CheckoutRequest {
        patron,
        barcode: "0003".to_owned(),
        desk: recalls.library.central,
        on_site: false,
        confirmed: true,
        exception: None,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: None,
        automatic_renewal: false,
        at: now(),
    }));
    let Ok(CirculationOutput::CheckedOut(lent)) = lent else {
        panic!("{lent:?}");
    };
    let open = || recalls.library.store.open_recalls().unwrap();
    assert_eq!(open(), []);
    recalls
        .send(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron,
            desk: recalls.library.central,
            barcode: "0003".to_owned(),
            loan: lent.loan,
            before: lent.before.clone(),
            reason: DeskException {
                reason: None,
                note: "Wrong book".to_owned(),
                authorized_by: None,
            },
            at: now(),
        })))
        .unwrap();
    assert_eq!(
        open().iter().map(|one| one.hold).collect::<Vec<_>>(),
        [hold]
    );
}

#[test]
fn only_the_first_of_the_queue_asks_unless_the_library_lets_a_recall_go_first() {
    let recalls = Recalls::usual();
    let holds: Vec<HoldId> = ["1", "2", "3"]
        .map(|card| recalls.waits(card, None).1)
        .to_vec();
    let [first, second, third] = holds[..] else {
        panic!("three holds");
    };
    assert_eq!(recalls.why_not(third), RecallRefusal::NotFirst { ahead: 2 });
    let offered = |hold| {
        let store = &recalls.library.store;
        let queue = store.queue_recalls(recalls.library.instance, now().date());
        queue.unwrap().get(&hold).cloned()
    };
    assert_eq!(offered(first), Some(RowRecall::Offered));
    assert_eq!(offered(second), None);
    recalls.ask(first);
    // The first one has its book on the way: now it is the turn of the second, for the other
    // copy.
    assert!(matches!(offered(first), Some(RowRecall::Asked(_))));
    assert_eq!(offered(second), Some(RowRecall::Offered));
    assert_eq!(recalls.may(second).barcode, "0002");
    assert_eq!(recalls.why_not(third), RecallRefusal::NotFirst { ahead: 1 });

    recalls
        .library
        .choose(ChoiceKey::RecallGoesFirst, ChoiceValue::Boolean(true));
    assert_eq!(recalls.may(third).passes, 2);
    let done = recalls.ask(third);
    assert_eq!(done.passed, [first, second]);
    let queue = recalls
        .library
        .store
        .title_queue(recalls.library.instance)
        .unwrap()
        .unwrap();
    let order: Vec<_> = queue
        .queue
        .iter()
        .map(|one| (one.position, one.hold))
        .collect();
    assert_eq!(order, [(1, third), (2, first), (3, second)]);
}

#[test]
fn a_suspended_hold_waits_its_turn_and_blocks_nobody() {
    let recalls = Recalls::usual();
    let (patron, first) = recalls.waits("1", None);
    let (_, second) = recalls.waits("2", None);
    recalls
        .send(CirculationCommand::SuspendHold(HoldSuspensionRequest {
            patron,
            hold: first,
            change: SuspensionChange::Suspend(Suspension::Indefinite),
        }))
        .unwrap();
    assert_eq!(recalls.why_not(first), RecallRefusal::NotNow);
    recalls.ask(second);
}

#[test]
fn the_rules_the_shelf_and_an_old_screen_refuse() {
    let recalls = Recalls::new(&[]);
    let (_, hold) = recalls.waits("1", Some("0002"));
    assert_eq!(
        recalls.why_not(hold),
        RecallRefusal::NotAllowed { rule: None }
    );
    recalls.rules(&[("recalls_allowed", "1"), ("recalls_per_record", "1")]);
    let may = recalls.may(hold);
    assert_eq!(may.barcode, "0002", "the hold wants that Item alone");
    let old = |loan, due| {
        recalls.recall(RecallCommand::Ask(AskRecall {
            hold,
            loan,
            due,
            at: now(),
            patron: None,
        }))
    };
    assert_eq!(
        old(may.loan, may.due.checked_add(1.hours()).unwrap()),
        Err(RecallRefused::Changed)
    );
    assert_eq!(old(LoanId(99), may.due), Err(RecallRefused::Changed));
    assert_eq!(recalls.due("0002").1, None, "nothing was written");
    // With "all", a copy on the shelf that serves the hold is given in place of the recall.
    let (_, any) = recalls.waits("2", None);
    recalls
        .send(CirculationCommand::MoveHold(HoldMove {
            hold: any,
            from: 2,
            to: 1,
            reason: "Aula amanhã".to_owned(),
        }))
        .unwrap();
    recalls.library.item("0003", ItemStatus::default());
    recalls.rules(&[("on_shelf_recalls", "all")]);
    assert!(matches!(
        recalls.why_not(any),
        RecallRefusal::OnShelf { .. }
    ));
    recalls.rules(&[("on_shelf_recalls", "any")]);
    recalls.ask(any);
    recalls.check_in("0002");
    assert_eq!(recalls.why_not(hold), RecallRefusal::NothingOnLoan);
}

#[test]
fn the_history_of_both_patrons_and_of_the_holds_passed_says_so() {
    let recalls = Recalls::usual();
    let (first_patron, first) = recalls.waits("1", None);
    let (patron, second) = recalls.waits("2", None);
    recalls
        .library
        .choose(ChoiceKey::RecallGoesFirst, ChoiceValue::Boolean(true));
    let done = recalls.ask(second);
    let store = &recalls.library.store;
    let last = |entity, id| {
        let trail = store.trail(entity, id, 0, 5).unwrap();
        describe(trail.entries.first().unwrap(), None)
    };
    let line = What::Recalled { hold: second.0 };
    for (entity, id) in [
        (AuditEntity::Patron, patron.0),
        (AuditEntity::Patron, recalls.borrower.0),
        (AuditEntity::Item, done.item.0),
        (AuditEntity::Hold, second.0),
        (AuditEntity::Hold, first.0),
    ] {
        assert_eq!(last(entity, id), line, "{entity:?} {id}");
    }
    assert_ne!(last(AuditEntity::Patron, first_patron.0), line);
    // The hold it passed is not one of the patron who asked.
    let shares = |hold: HoldId, patron: PatronId| {
        store
            .shares((AuditEntity::Hold, hold.0), (AuditEntity::Patron, patron.0))
            .unwrap()
    };
    assert!(shares(second, patron));
    assert!(!shares(first, patron));
}

/// Items 17a to 17c: three days late, at the fine of the recalls while the request is open, and
/// at the usual one for the other copy and once the request was withdrawn.
#[test]
fn a_late_loan_asked_back_pays_the_fine_of_the_recalls() {
    let recalls = Recalls::usual();
    recalls.rules(&[
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("recall_overdue_fine", "4.00"),
    ]);
    let (_, hold) = recalls.waits("1", None);
    let done = recalls.ask(hold);
    let late = |days: i64| done.due.checked_add(days.days()).unwrap();
    assert_eq!(recalls.fines(late(3)), [("0001".to_owned(), 1_200)]);
    // Both are late now: only the one asked back pays the fine of the recalls.
    let both = recalls.fines(late(12));
    let days_of_the_other = (late(12).date() - recalls.due("0002").0.date()).get_days();
    assert_eq!(
        both,
        [
            ("0001".to_owned(), 4_800),
            ("0002".to_owned(), 100 * i64::from(days_of_the_other))
        ]
    );
    // Without a value the delay is charged nothing, as in Koha.
    recalls.rules(&[("recall_overdue_fine", "")]);
    assert_eq!(recalls.check_in_at("0001", late(12)), None);
}

#[test]
fn a_request_withdrawn_brings_the_fine_back_to_the_usual_one() {
    let recalls = Recalls::usual();
    recalls.rules(&[
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("recall_overdue_fine", "4.00"),
    ]);
    let (_, hold) = recalls.waits("1", None);
    let done = recalls.ask(hold);
    let late = done.due.checked_add(3.days()).unwrap();
    assert_eq!(recalls.fines(late.clone()), [("0001".to_owned(), 1_200)]);
    recalls.recall(RecallCommand::Withdraw(hold)).unwrap();
    assert_eq!(recalls.check_in_at("0001", late), Some(Money(300)));
}

/// Item 18b: the days on the shelf of a hold that asked, and those of any other.
#[test]
fn a_hold_that_asked_waits_its_own_days_on_the_shelf() {
    for (asks, days) in [(true, 2), (false, 9)] {
        let recalls = Recalls::usual();
        recalls.rules(&[("holds_pickup_period", "9"), ("recall_shelf_time", "2")]);
        let (patron, hold) = recalls.waits("1", None);
        if asks {
            recalls.ask(hold);
        }
        recalls.library.give_back_and_set_aside("0001");
        let holds = recalls.library.store.holds(patron, now().date()).unwrap();
        assert_eq!(
            holds.first().unwrap().expires_on,
            Some(now().date().checked_add(i64::from(days).days()).unwrap())
        );
    }
}

#[test]
fn whoever_has_the_book_gets_a_message_with_the_date_and_no_name() {
    let recalls = Recalls::usual();
    let database = recalls.library.dir.path().join("elzevir.db");
    let edit = |sql: &str| {
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection.execute_batch(sql).unwrap();
    };
    let messages = || {
        let connection = rusqlite::Connection::open(&database).unwrap();
        let mut statement = connection
            .prepare(
                "SELECT n.patron_id, n.status, x.due FROM notices n
                 JOIN notice_items x ON x.notice_id = n.id
                 WHERE n.kind = 'RETURN_RECALLED_ITEM' ORDER BY n.id",
            )
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<(i64, String, String)>>>()
            .unwrap()
    };
    let borrower = recalls.borrower.0;
    let waiting = || {
        let mails = recalls.library.store.pending_emails(10).unwrap();
        mails
            .iter()
            .filter(|mail| mail.about == NoticeAbout::AskedBack)
            .count()
    };

    // Without an address the message is kept as not sent, and the desk is told.
    edit("UPDATE patrons SET email = NULL");
    let (_, first) = recalls.waits("1", None);
    let done = recalls.ask(first);
    assert!(!done.told);
    let kept = |status: &str| (borrower, status.to_owned(), done.due.to_string());
    assert_eq!(messages(), [kept("failed")]);
    recalls.recall(RecallCommand::Withdraw(first)).unwrap();

    // With one it waits to go, with the date the loan has now, though it did not change.
    edit("UPDATE patrons SET email = 'fulano@example.org'");
    let again = recalls.ask(first);
    assert!(again.told);
    assert_eq!(again.before, again.due);
    assert_eq!(messages(), [kept("failed"), kept("pending")]);
    assert_eq!(waiting(), 1);

    // Withdrawn before it goes, it goes no more.
    recalls.recall(RecallCommand::Withdraw(first)).unwrap();
    assert_eq!(waiting(), 0);

    // Who wants no such message gets none.
    edit("DELETE FROM due_notice_preferences WHERE kind = 'RECALL'");
    let before = messages().len();
    assert!(!recalls.ask(first).told);
    assert_eq!(messages().len(), before);
}
