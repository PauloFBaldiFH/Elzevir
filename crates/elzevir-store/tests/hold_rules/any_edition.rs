// SPDX-License-Identifier: GPL-3.0-or-later
//! Holding any edition of a Work (docs/specs/circulation/any-edition.md).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName,
};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::hold_requests::{
    AnyEditionHeld, AnyEditionHold, AnyEditionRefusal, EditionRemoval,
};
use elzevir_app::holds::{HoldCancellation, HoldSuspensionRequest, Suspension, SuspensionChange};
use elzevir_app::loans::LoanDesk;
use elzevir_app::undo_checkout::UndoCheckout;
use elzevir_domain::catalog::{Money, WorkId};
use elzevir_domain::hold::{Found, HoldMatch};
use elzevir_domain::hold_days::HoldDaysRefusal;
use elzevir_domain::hold_fee::HoldFeeDue;
use rusqlite::Connection;

use super::*;

/// A Work with three editions, `E1`, `E2` and `E3`, each with one Item on loan to the same
/// borrower.
struct Family {
    library: Library,
    editions: [InstanceId; 3],
    work: WorkId,
}

/// Whether the library takes requests for any edition.
pub(super) fn take_requests(store: &ElzevirStore, on: bool) {
    let row_version = store.circulation_row().unwrap().row_version;
    submit(
        store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::AnyEdition),
            value: ChoiceValue::Boolean(on),
            row_version,
            reason: None,
        }),
    )
    .unwrap();
}

fn family() -> Family {
    let mut library = library(Some("1"));
    take_requests(&library.store, true);
    let editions = [
        library.instance,
        record(&library.store, "Dom Casmurro, 2005"),
        record(&library.store, "Dom Casmurro, 2019"),
    ];
    let borrower = library.patron("0");
    let db = library.database();
    db.execute(
        "UPDATE instances SET work_id = (SELECT work_id FROM instances WHERE id = ?1)",
        [editions[0].0],
    )
    .unwrap();
    let work = db
        .query_row("SELECT DISTINCT work_id FROM instances", [], |row| {
            row.get(0)
        })
        .map(WorkId)
        .unwrap();
    for (edition, barcode) in editions.into_iter().zip(["E1", "E2", "E3"]) {
        library.instance = edition;
        library.item(barcode, ItemStatus::default());
        library.lend(borrower, barcode);
    }
    Family {
        library,
        editions,
        work,
    }
}

impl Library {
    fn database(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn circulation(&self, command: CirculationCommand) -> Result<CirculationOutput, HoldRefused> {
        match submit(&self.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// The hold a check-in of the Item finds.
    fn returned(&self, barcode: &str) -> Option<HoldMatch> {
        let Ok(CirculationOutput::CheckedIn(done)) =
            self.circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.central,
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            }))
        else {
            panic!("not checked in");
        };
        done.hold.map(|hold| hold.found)
    }

    fn set_aside(&self, hold: HoldId, barcode: &str) -> Result<CirculationOutput, HoldRefused> {
        self.circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: barcode.to_owned(),
            desk: self.central,
            branch_desk: None,
            at: AT.parse().unwrap(),
        }))
    }

    /// The ended holds: the record and how each ended.
    fn ended(&self) -> Vec<(i64, String)> {
        self.database()
            .prepare("SELECT instance_id, outcome FROM ended_holds ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn requests(&self) -> i64 {
        self.database()
            .query_row("SELECT count(*) FROM hold_requests", [], |row| row.get(0))
            .unwrap()
    }
}

impl Family {
    fn ask(&self, patron: PatronId, by_patron: bool) -> Result<AnyEditionHeld, HoldRefused> {
        self.place(self.asked(patron, by_patron))
    }

    fn asked(&self, patron: PatronId, by_patron: bool) -> AnyEditionHold {
        AnyEditionHold {
            patron,
            work: self.work,
            pickup: self.library.central,
            from: None,
            until: None,
            note: None,
            at: AT.parse().unwrap(),
            send: None,
            by_patron,
            without: Vec::new(),
        }
    }

    fn place(&self, asked: AnyEditionHold) -> Result<AnyEditionHeld, HoldRefused> {
        match self
            .library
            .circulation(CirculationCommand::HoldAnyEdition(asked))?
        {
            CirculationOutput::AnyEditionHeld(held) => Ok(held),
            other => panic!("{other:?}"),
        }
    }

    fn ask_without(
        &self,
        patron: PatronId,
        without: &[InstanceId],
    ) -> Result<AnyEditionHeld, HoldRefused> {
        self.place(AnyEditionHold {
            without: without.to_vec(),
            ..self.asked(patron, true)
        })
    }

    fn refusal(&self, patron: PatronId) -> AnyEditionRefusal {
        match self.ask(patron, false) {
            Err(HoldRefused::AnyEdition(refusal)) => refusal,
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_request_waits_in_the_queue_of_each_edition_and_passes_nobody() {
    let family = family();
    let library = &family.library;
    let first = library.patron("1");
    library.hold(first, "E2", HoldLevel::Record, false).unwrap();
    let ana = library.patron("2");
    let held = family.ask(ana, true).unwrap();
    let places: Vec<_> = held
        .holds
        .iter()
        .map(|held| (held.instance, held.priority))
        .collect();
    let [one, two, three] = family.editions;
    assert_eq!(places, [(one, 1), (two, 2), (three, 1)]);
    assert!(held.left_out.is_empty());
    // The patron has every edition held now: neither a second request nor a hold on one.
    let taken = HoldRefusal::TooManyHoldsForThisRecord { limit: 1 };
    assert_eq!(
        family.refusal(ana),
        AnyEditionRefusal::TooFew {
            serving: 0,
            refusal: Some(taken)
        }
    );
    assert_eq!(
        library.hold(ana, "E1", HoldLevel::Record, false),
        Err(taken)
    );
    // Somebody holding one edition asks for the two others.
    let others = family.ask(first, false).unwrap();
    assert_eq!(others.holds.len(), 2);
    assert_eq!(others.left_out, [(two, taken)]);
}

#[test]
fn turned_off_no_request_is_taken_and_those_made_keep_their_course() {
    let family = family();
    let library = &family.library;
    let (ana, bia) = (library.patron("1"), library.patron("2"));
    family.ask(ana, true).unwrap();
    take_requests(&library.store, false);
    assert_eq!(family.refusal(bia), AnyEditionRefusal::Off);
    let at = AT.parse().unwrap();
    let [one, ..] = family.editions;
    assert_eq!(
        library.store.any_edition_offer(bia, one, &at).unwrap(),
        Err(AnyEditionRefusal::Off)
    );
    assert_eq!(library.requests(), 1);
    assert!(library.returned("E1").is_some());
}

#[test]
fn the_offer_says_which_editions_serve_how_many_wait_and_where() {
    let family = family();
    let library = &family.library;
    let (ana, bia) = (library.patron("1"), library.patron("2"));
    let [one, two, three] = family.editions;
    library.hold(ana, "E2", HoldLevel::Record, false).unwrap();
    let at = AT.parse().unwrap();
    let offer = library
        .store
        .any_edition_offer(bia, one, &at)
        .unwrap()
        .unwrap();
    assert_eq!(offer.work, family.work);
    assert!(offer.pickups.contains(&library.central));
    let serving: Vec<_> = offer
        .serving
        .iter()
        .map(|edition| (edition.instance, edition.waiting))
        .collect();
    assert_eq!(serving, [(one, 0), (two, 1), (three, 0)]);
    // Who holds one of them is told which stays out, and why.
    let offer = library
        .store
        .any_edition_offer(ana, three, &at)
        .unwrap()
        .unwrap();
    assert_eq!(offer.serving.len(), 2);
    let (left, why) = offer.left_out.first().unwrap();
    assert_eq!(
        (left.instance, *why),
        (two, HoldRefusal::TooManyHoldsForThisRecord { limit: 1 })
    );
}

#[test]
fn a_request_counts_as_one_in_every_limit() {
    for (rule, value) in [
        ("reservesallowed", "2"),
        ("holds_per_day", "2"),
        ("max_holds", "2"),
    ] {
        let mut family = family();
        submit(
            &family.library.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey {
                    category: (rule == "max_holds").then_some(family.library.category),
                    ..RuleScopeKey::default()
                },
                values: vec![(rule.to_owned(), Some(value.to_owned()))],
            })),
        )
        .unwrap();
        let ana = family.library.patron("1");
        family.ask(ana, true).unwrap();
        let mut hold_another = |title, barcode| {
            family.library.instance = record(&family.library.store, title);
            family.library.item(barcode, ItemStatus::default());
            family.library.hold(ana, barcode, HoldLevel::Record, true)
        };
        assert_eq!(hold_another("Quincas Borba", "Q"), Ok(1), "{rule}");
        assert!(hold_another("Helena", "H").is_err(), "{rule}");
    }
}

#[test]
fn the_first_edition_set_aside_wins_and_the_others_wait_until_it_goes_back() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, false).unwrap();
    let next = library.patron("2");
    library.hold(next, "E2", HoldLevel::Record, false).unwrap();
    let of_next = library
        .store
        .holds(next, date(2026, 11, 20))
        .unwrap()
        .first()
        .unwrap()
        .id;
    let [one, two, three] = [0, 1, 2].map(|index: usize| held.holds.get(index).unwrap().hold);
    // Two desks each find an Item for the request; the second to confirm is refused, and its
    // Item goes to the next in its queue.
    assert_eq!(library.returned("E1"), Some(HoldMatch::Reserved(one)));
    assert_eq!(library.returned("E2"), Some(HoldMatch::Reserved(two)));
    library.set_aside(one, "E1").unwrap();
    assert_eq!(library.set_aside(two, "E2"), Err(HoldRefused::OtherEdition));
    assert_eq!(library.returned("E2"), Some(HoldMatch::Reserved(of_next)));
    assert_eq!(library.returned("E3"), None);
    // Confirming the one set aside again is no refusal.
    library.set_aside(one, "E1").unwrap();
    // The positions stay.
    let positions: Vec<_> = library
        .store
        .holds(ana, date(2026, 11, 20))
        .unwrap()
        .iter()
        .map(|hold| (hold.id, hold.priority, hold.found))
        .collect();
    assert_eq!(
        positions,
        [
            (one, 0, Some(Found::Waiting)),
            (two, 1, None),
            (three, 1, None)
        ]
    );
}

#[test]
fn borrowing_any_edition_meets_the_request_with_one_line_and_undoing_brings_it_back() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    family.ask(ana, false).unwrap();
    let before = library.store.holds(ana, date(2026, 11, 20)).unwrap();
    library.returned("E2");
    let Ok(CirculationOutput::CheckedOut(lent)) =
        library.circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: ana,
            barcode: "E2".to_owned(),
            desk: library.central,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            chosen_due: None,
            automatic_renewal: false,
            later_in_list: false,
            at: AT.parse().unwrap(),
        }))
    else {
        panic!("not lent");
    };
    assert!(
        library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    assert_eq!(library.requests(), 0);
    let [_, two, _] = family.editions;
    assert_eq!(library.ended(), [(two.0, "FILLED".to_owned())]);
    library
        .circulation(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron: ana,
            desk: library.central,
            barcode: "E2".to_owned(),
            loan: lent.loan,
            before: lent.before,
            reason: DeskException {
                reason: None,
                note: "Leitor errado".to_owned(),
                authorized_by: None,
            },
            at: AT.parse().unwrap(),
        })))
        .unwrap();
    assert_eq!(
        library.store.holds(ana, date(2026, 11, 20)).unwrap(),
        before
    );
    assert_eq!((library.requests(), library.ended()), (1, Vec::new()));
}

#[test]
fn cancelling_one_hold_ends_the_whole_request_as_one_line() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, true).unwrap();
    let behind = library.patron("2");
    library
        .hold(behind, "E3", HoldLevel::Record, false)
        .unwrap();
    let cancel = |hold, by_patron| {
        library.circulation(CirculationCommand::CancelHold(HoldCancellation {
            patron: ana,
            hold,
            at: AT.parse().unwrap(),
            by_patron,
            reason: None,
        }))
    };
    let [one, two] = [0, 1].map(|index: usize| held.holds.get(index).unwrap().hold);
    library.returned("E1");
    library.set_aside(one, "E1").unwrap();
    // With an edition set aside, the patron asks the desk, whichever edition they point at.
    assert_eq!(cancel(two, true), Err(HoldRefused::SetAside));
    cancel(two, false).unwrap();
    assert!(
        library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    assert_eq!(library.ended().len(), 1);
    assert_eq!(library.requests(), 0);
    // Whoever was behind moves up in every queue.
    let holds = library.store.holds(behind, date(2026, 11, 20)).unwrap();
    assert_eq!(holds.first().unwrap().priority, 1);
}

#[test]
fn a_request_not_picked_up_ends_whole() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, true).unwrap();
    library.returned("E1");
    library
        .set_aside(held.holds.first().unwrap().hold, "E1")
        .unwrap();
    let expire = || {
        library
            .circulation(CirculationCommand::ExpireHolds {
                at: "2027-02-20T10:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
            })
            .unwrap()
    };
    // A hold waiting to be picked up ends by its day only where the library chose so.
    expire();
    assert!(
        !library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    library.choose(ChoiceKey::ExpireWaitingHolds, ChoiceValue::Boolean(true));
    expire();
    assert!(
        library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    assert_eq!(library.ended().len(), 1);
}

#[test]
fn the_days_and_the_note_are_those_of_every_edition() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let from = AT.parse::<jiff::Zoned>().unwrap().date();
    let day = |days: i64| Some(from.checked_add(jiff::Span::new().days(days)).unwrap());
    let asked = AnyEditionHold {
        from: day(5),
        until: day(20),
        note: Some("Not the pocket edition".to_owned()),
        ..family.asked(ana, false)
    };
    assert_eq!(
        family.place(asked.clone()),
        Err(HoldRefused::Days(HoldDaysRefusal::LaterDayNotAllowed))
    );
    library.choose(ChoiceKey::LaterDay, ChoiceValue::Boolean(true));
    family.place(asked).unwrap();
    let holds = library.store.holds(ana, date(2026, 11, 20)).unwrap();
    assert_eq!(holds.len(), 3);
    for hold in &holds {
        assert_eq!((hold.starts_on, hold.expires_on), (day(5), day(20)));
        assert_eq!(hold.note.as_deref(), Some("Not the pocket edition"));
    }
    // Before its day no edition answers it.
    assert_eq!(library.returned("E1"), None);
    // Past the day the patron still wanted it, the request ends as one.
    let ended = library
        .circulation(CirculationCommand::ExpireHolds {
            at: "2026-12-20T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })
        .unwrap();
    assert!(
        matches!(ended, CirculationOutput::HoldsExpired { cancelled: 1, .. }),
        "{ended:?}"
    );
    assert!(
        library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    assert_eq!(library.ended().len(), 1);
}

/// The library gives a hold some days in the queue. Those of the editions passed over do not
/// end the request while the patron has time to pick up the one set aside.
#[test]
fn the_days_in_the_queue_do_not_end_a_request_set_aside() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, true).unwrap();
    let one = held.holds.first().unwrap().hold;
    library.returned("E1");
    library.set_aside(one, "E1").unwrap();
    library
        .database()
        .execute(
            "UPDATE holds SET expires_on = '2026-11-20' WHERE id <> ?1",
            [one.0],
        )
        .unwrap();
    library
        .circulation(CirculationCommand::ExpireHolds {
            at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })
        .unwrap();
    assert_eq!(
        library.store.holds(ana, date(2026, 11, 20)).unwrap().len(),
        3
    );
}

#[test]
fn an_edition_leaves_the_request_and_the_last_one_is_an_ordinary_hold() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, true).unwrap();
    let [one, two, three] = [0, 1, 2].map(|index: usize| held.holds.get(index).unwrap().hold);
    let take_out = |patron, hold| {
        library
            .circulation(CirculationCommand::TakeEditionOut(EditionRemoval {
                patron,
                hold,
            }))
            .map(drop)
    };
    let stranger = library.patron("2");
    assert_eq!(take_out(stranger, one), Err(HoldRefused::UnknownHold));
    library.returned("E3");
    library.set_aside(three, "E3").unwrap();
    assert_eq!(take_out(ana, three), Err(HoldRefused::SetAside));
    take_out(ana, one).unwrap();
    assert_eq!(library.requests(), 1);
    take_out(ana, two).unwrap();
    assert_eq!(library.requests(), 0);
    assert_eq!(take_out(ana, three), Err(HoldRefused::NotInRequest));
    let left: Vec<_> = library.store.holds(ana, date(2026, 11, 20)).unwrap();
    assert_eq!(left.iter().map(|hold| hold.id).collect::<Vec<_>>(), [three]);
    assert!(library.ended().is_empty());
}

#[test]
fn suspending_and_resuming_are_of_the_whole_request() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, true).unwrap();
    let two = held.holds.get(1).unwrap().hold;
    let change = |change| {
        library
            .circulation(CirculationCommand::SuspendHold(HoldSuspensionRequest {
                patron: ana,
                hold: two,
                change,
            }))
            .map(drop)
    };
    change(SuspensionChange::Suspend(Suspension::Indefinite)).unwrap();
    let suspended = |library: &Library| {
        library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .iter()
            .filter(|hold| hold.suspended.is_some())
            .count()
    };
    assert_eq!(suspended(library), 3);
    assert_eq!(library.returned("E1"), None);
    change(SuspensionChange::Resume).unwrap();
    assert_eq!(suspended(library), 0);
    // With one edition set aside, nothing of the request is suspended.
    let one = held.holds.first().unwrap().hold;
    library.set_aside(one, "E1").unwrap();
    assert_eq!(
        change(SuspensionChange::Suspend(Suspension::Indefinite)),
        Err(HoldRefused::SuspendSetAside)
    );
}

#[test]
fn a_serial_and_a_work_in_volumes_are_refused() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    library
        .database()
        .execute(
            "INSERT INTO item_issues (item_id, enumeration)
             SELECT id, 'v. 2' FROM items WHERE barcode = 'E2'",
            [],
        )
        .unwrap();
    assert_eq!(family.refusal(ana), AnyEditionRefusal::InParts);
    assert!(
        library
            .store
            .holds(ana, date(2026, 11, 20))
            .unwrap()
            .is_empty()
    );
    assert_eq!(library.requests(), 0);
}

#[test]
fn a_hidden_edition_is_left_alone() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let [one, two, three] = family.editions;
    let hide = |instance: InstanceId| {
        library
            .database()
            .execute(
                "UPDATE instances SET opac_hidden = 1 WHERE id = ?1",
                [instance.0],
            )
            .unwrap()
    };
    hide(three);
    let held = family.ask(ana, true).unwrap();
    assert_eq!(
        held.holds
            .iter()
            .map(|held| held.instance)
            .collect::<Vec<_>>(),
        [one, two]
    );
    assert!(held.left_out.is_empty());
    hide(two);
    assert_eq!(
        family.refusal(library.patron("2")),
        AnyEditionRefusal::TooFew {
            serving: 1,
            refusal: None
        }
    );
}

/// A line of an account: whose it is and how much.
type AccountLine = (i64, i64);

/// What a request costs with a fee of 2.50 for each hold, charged at `moment` and for each
/// edition or once, and the lines it leaves in the account.
fn cost_of_a_request(
    moment: &'static str,
    (somebody_waits, each): (bool, bool),
) -> (Option<(HoldFeeDue, Money)>, Vec<AccountLine>) {
    let family = family();
    let library = &family.library;
    if somebody_waits {
        library
            .hold(library.patron("1"), "E2", HoldLevel::Record, false)
            .unwrap();
    }
    library
        .circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("hold_fee".to_owned(), Some("2.50".to_owned()))],
        }))
        .unwrap();
    library.choose(
        ChoiceKey::HoldFeeMode,
        ChoiceValue::Option(OptionName(moment)),
    );
    library.choose(ChoiceKey::AnyEditionFeeEach, ChoiceValue::Boolean(each));
    let ana = library.patron("2");
    let at = AT.parse().unwrap();
    let offer = library
        .store
        .any_edition_offer(ana, family.editions[0], &at)
        .unwrap()
        .unwrap();
    let held = family.ask(ana, true).unwrap();
    assert_eq!(offer.fee, held.fee, "what the patron was told");
    assert_eq!(held.holds.len(), 3);
    let lines = library
        .database()
        .prepare("SELECT patron_id, amount FROM account_lines ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        library.store.holds(ana, date(2026, 11, 20)).unwrap().len(),
        3
    );
    (held.fee, lines)
}

#[test]
fn a_request_has_one_fee_whatever_its_editions() {
    let fee = Money(250);
    let (told, lines) = cost_of_a_request("any_time_is_placed", (false, false));
    assert_eq!(told, Some((HoldFeeDue::Now, fee)));
    assert_eq!(lines.iter().map(|line| line.1).collect::<Vec<_>>(), [250]);
    let (told, lines) = cost_of_a_request("not_always", (true, false));
    assert_eq!(told, Some((HoldFeeDue::Now, fee)));
    assert_eq!(lines.len(), 1);
}

#[test]
fn a_request_nobody_waits_before_or_paid_with_the_loan_charges_nothing_yet() {
    assert_eq!(
        cost_of_a_request("not_always", (false, false)),
        (None, vec![])
    );
    let (told, lines) = cost_of_a_request("any_time_is_collected", (false, false));
    assert_eq!(told, Some((HoldFeeDue::AtPickup, Money(250))));
    assert!(lines.is_empty());
}

impl Library {
    /// The hourly run: how many holds joined a request and how many left one.
    fn follow(&self) -> (usize, usize) {
        let at = AT.parse().unwrap();
        match self.circulation(CirculationCommand::FollowRequests { at }) {
            Ok(CirculationOutput::RequestsFollowed { joined, left }) => (joined, left),
            other => panic!("{other:?}"),
        }
    }

    /// The records a patron holds, with the place in each queue.
    fn places(&self, patron: PatronId) -> Vec<(i64, i64)> {
        self.database()
            .prepare(
                "SELECT instance_id, priority FROM holds WHERE patron_id = ?1 ORDER BY instance_id",
            )
            .unwrap()
            .query_map([patron.0], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
}

#[test]
fn an_edition_that_comes_later_joins_and_one_of_another_work_leaves() {
    let mut family = family();
    let ana = family.library.patron("1");
    let bia = family.library.patron("2");
    let [one, two, three] = family.editions;
    let held = family.ask(ana, true).unwrap();
    assert_eq!(family.library.follow(), (0, 0));

    // The one the patron took out does not come back.
    family
        .library
        .circulation(CirculationCommand::TakeEditionOut(EditionRemoval {
            patron: ana,
            hold: held.holds.first().unwrap().hold,
        }))
        .unwrap();
    assert_eq!(family.library.follow(), (0, 0));

    // A new edition: at the end of the queue it already has.
    let fourth = record(&family.library.store, "Dom Casmurro, 2024");
    let other_work: i64 = family
        .library
        .database()
        .query_row(
            "SELECT work_id FROM instances WHERE id = ?1",
            [fourth.0],
            |row| row.get(0),
        )
        .unwrap();
    family.library.instance = fourth;
    family.library.item("E4", ItemStatus::default());
    let borrower = family.library.patron("9");
    family.library.lend(borrower, "E4");
    family
        .library
        .hold(bia, "E4", HoldLevel::Record, false)
        .unwrap();
    let to_work = |instance: InstanceId, work: i64| {
        family
            .library
            .database()
            .execute(
                "UPDATE instances SET work_id = ?2 WHERE id = ?1",
                [instance.0, work],
            )
            .unwrap();
    };
    to_work(fourth, family.work.0);
    assert_eq!(family.library.follow(), (1, 0));
    assert_eq!(
        family.library.places(ana),
        [(two.0, 1), (three.0, 1), (fourth.0, 2)]
    );

    // An edition that was of another Work after all.
    to_work(three, other_work);
    assert_eq!(family.library.follow(), (0, 1));
    assert_eq!(family.library.places(ana), [(two.0, 1), (fourth.0, 2)]);
    assert_eq!(family.library.requests(), 1);

    // Both moved together: the request goes with them, and takes the one that is there.
    to_work(two, other_work);
    to_work(fourth, other_work);
    assert_eq!(family.library.follow(), (1, 0));
    assert_eq!(
        family.library.places(ana),
        [(two.0, 1), (three.0, 1), (fourth.0, 2)]
    );
    assert_eq!(family.library.places(bia), [(fourth.0, 1)]);
    assert!(!family.library.places(ana).contains(&(one.0, 1)));
    assert!(family.library.ended().is_empty());
}

#[test]
fn an_edition_joins_only_when_the_rules_take_it_without_counting_the_request_again() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let until = Some(date(2026, 12, 20));
    let held = family
        .place(AnyEditionHold {
            until,
            note: Some("Not the pocket edition".to_owned()),
            ..family.asked(ana, false)
        })
        .unwrap();
    let [_, _, three] = family.editions;
    let hide = |hidden: i64| {
        library
            .database()
            .execute(
                "UPDATE instances SET opac_hidden = ?2 WHERE id = ?1",
                [three.0, hidden],
            )
            .unwrap();
    };
    // Its hold ended by other means, with no word of the patron against it.
    library
        .database()
        .execute(
            "DELETE FROM holds WHERE id = ?1",
            [held.holds.get(2).unwrap().hold.0],
        )
        .unwrap();
    hide(1);
    assert_eq!(library.follow(), (0, 0));
    hide(0);
    // A limit of one hold in all: the request is that one.
    library
        .circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey {
                category: Some(library.category),
                ..RuleScopeKey::default()
            },
            values: vec![("max_holds".to_owned(), Some("1".to_owned()))],
        }))
        .unwrap();
    assert_eq!(library.follow(), (1, 0));
    let holds = library.store.holds(ana, date(2026, 11, 20)).unwrap();
    assert_eq!(holds.len(), 3);
    // The days and the note of the request are those of the edition that joined.
    for hold in &holds {
        assert_eq!(hold.expires_on, until);
        assert_eq!(hold.note.as_deref(), Some("Not the pocket edition"));
    }
}

#[test]
fn two_editions_made_one_leave_one_hold_and_the_one_set_aside_stays() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let held = family.ask(ana, true).unwrap();
    let [one, two, three] = family.editions;
    let last = held.holds.get(2).unwrap().hold;
    library.returned("E3");
    library.set_aside(last, "E3").unwrap();
    // What the merge of the three records does to their holds.
    library
        .database()
        .execute(
            "UPDATE holds SET instance_id = ?1 WHERE instance_id IN (?2, ?3)",
            [one.0, two.0, three.0],
        )
        .unwrap();
    assert_eq!(library.follow().1, 2);
    let left = library.store.holds(ana, date(2026, 11, 20)).unwrap();
    assert!(left.iter().any(|hold| hold.id == last));
    assert_eq!(left.iter().filter(|hold| hold.instance == one).count(), 1);
}

#[test]
fn two_requests_of_one_patron_for_one_work_become_one_with_the_older_day() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let bia = library.patron("2");
    family.ask(ana, true).unwrap();
    family.ask(bia, true).unwrap();
    // What the merge of two patrons does to their holds.
    library
        .database()
        .execute_batch(&format!(
            "UPDATE holds SET patron_id = {} WHERE patron_id = {};
             UPDATE hold_requests SET placed_on = '2026-01-02' WHERE id = 2;",
            ana.0, bia.0
        ))
        .unwrap();
    assert_eq!(library.follow(), (0, 3));
    assert_eq!(library.places(ana).len(), 3);
    let day: String = library
        .database()
        .query_row("SELECT placed_on FROM hold_requests", [], |row| row.get(0))
        .unwrap();
    assert_eq!(day, "2026-01-02");
}

/// Two requests united, the older for another branch: the Item set aside for the newer one is
/// still picked up where it waits, and the editions in the queue follow the older.
#[test]
fn an_item_set_aside_keeps_its_branch_when_two_requests_become_one() {
    for waits in [2, 1] {
        let family = family();
        let library = &family.library;
        let (ana, bia) = (library.patron("1"), library.patron("2"));
        submit(
            &library.store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                code: "B2".to_owned(),
                name: "Annex".to_owned(),
            }])),
        )
        .unwrap();
        let branches = library.store.codes().unwrap().branches;
        let other = branches
            .iter()
            .find(|branch| branch.name == "Annex")
            .unwrap()
            .id;
        for (patron, pickup) in [(ana, other), (bia, library.central)] {
            let asked = family.asked(patron, true);
            family.place(AnyEditionHold { pickup, ..asked }).unwrap();
        }
        let hold: i64 = library
            .database()
            .query_row(
                "SELECT h.id FROM holds h JOIN items i ON i.instance_id = h.instance_id
                 WHERE h.request_id = ?1 AND i.barcode = 'E1'",
                [waits],
                |row| row.get(0),
            )
            .unwrap();
        library.returned("E1");
        library.set_aside(HoldId(hold), "E1").unwrap();
        let state = || -> String {
            library
                .database()
                .query_row(
                    "SELECT coalesce(found, '-') || ' ' || pickup_id FROM holds WHERE id = ?1",
                    [hold],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let before = state();
        library
            .database()
            .execute(
                "UPDATE holds SET patron_id = ?1 WHERE patron_id = ?2",
                [ana.0, bia.0],
            )
            .unwrap();
        library.follow();
        assert_eq!(state(), before, "the Item of request {waits}");
        let queue: Vec<i64> = library
            .database()
            .prepare("SELECT DISTINCT pickup_id FROM holds WHERE found IS NULL")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(queue, [other.0], "the queue of request {waits}");
    }
}

#[test]
fn the_library_may_charge_each_edition_as_koha_does() {
    let amounts =
        |lines: Vec<AccountLine>| lines.into_iter().map(|line| line.1).collect::<Vec<_>>();
    let (told, lines) = cost_of_a_request("any_time_is_placed", (false, true));
    assert_eq!(told, Some((HoldFeeDue::Now, Money(750))));
    assert_eq!(amounts(lines), [250, 250, 250]);
    // Only the edition somebody waits for already.
    let (told, lines) = cost_of_a_request("not_always", (true, true));
    assert_eq!(told, Some((HoldFeeDue::Now, Money(250))));
    assert_eq!(amounts(lines), [250]);
    // Paid with the loan: the edition lent.
    let (told, lines) = cost_of_a_request("any_time_is_collected", (false, true));
    assert_eq!(told, Some((HoldFeeDue::AtPickup, Money(250))));
    assert!(lines.is_empty());
}

#[test]
fn the_library_chooses_where_a_patron_picks_any_edition_up() {
    let family = family();
    let library = &family.library;
    let (ana, bento) = (library.patron("1"), library.patron("2"));
    let db = library.database();
    db.execute("INSERT INTO branches (name) VALUES ('Annex')", [])
        .unwrap();
    let annex = BranchId(db.last_insert_rowid());
    library.choose(ChoiceKey::PatronsChoosePickup, ChoiceValue::Boolean(false));
    let kept = |patron: PatronId, by_patron| {
        let mut asked = family.asked(patron, by_patron);
        asked.pickup = annex;
        family.place(asked).unwrap();
        library
            .database()
            .query_row(
                "SELECT min(pickup_id), max(pickup_id) FROM holds WHERE patron_id = ?1",
                [patron.0],
                |row| Ok((BranchId(row.get(0)?), BranchId(row.get(1)?))),
            )
            .unwrap()
    };
    // The patron's own branch, whatever was asked; the desk still chooses.
    assert_eq!(kept(ana, true), (library.central, library.central));
    assert_eq!(kept(bento, false), (annex, annex));
}

#[test]
fn an_edition_the_patron_does_not_want_stays_out_for_good() {
    let family = family();
    let library = &family.library;
    let ana = library.patron("1");
    let [one, two, three] = family.editions;
    assert_eq!(
        family.ask_without(ana, &[one, two]),
        Err(HoldRefused::AnyEdition(AnyEditionRefusal::TooFew {
            serving: 1,
            refusal: None
        }))
    );
    let held = family.ask_without(ana, &[two]).unwrap();
    assert!(held.left_out.is_empty());
    assert_eq!(library.places(ana), [(one.0, 1), (three.0, 1)]);
    assert_eq!(library.follow(), (0, 0));
}
