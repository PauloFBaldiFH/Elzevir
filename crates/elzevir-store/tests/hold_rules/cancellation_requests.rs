// SPDX-License-Identifier: GPL-3.0-or-later
//! `waiting_hold_cancellation`: the patron asks to cancel a waiting hold, and the check-in
//! of its Item cancels it (docs/specs/circulation/holds.md, items 41 to 46).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::holds::{GivingUp, HoldCancellation, HoldCancellationRequest};
use elzevir_app::loans::{CheckedIn, LoanDesk};
use elzevir_app::pending::PendingReader;
use elzevir_app::waiting_holds::{
    WaitingAction, WaitingHoldsActed, WaitingHoldsChange, WaitingRefusal,
};
use elzevir_domain::catalog::PolicyId;
use elzevir_domain::hold::HoldMatch;
use rusqlite::{Connection, OptionalExtension};

use super::*;

/// The recording of `tools/koha-parity/hold_cancellation_requests.pl`.
const ORACLE: &str = include_str!("koha-hold-cancellation-requests.tsv");

/// The Item every hold here waits for.
const ITEM: &str = "000A";

/// The fields of the recording's lines of `kind`, without the kind.
fn recorded(kind: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .filter_map(|line| line.strip_prefix(kind)?.strip_prefix('\t'))
        .map(|line| line.split('\t').collect())
        .collect()
}

/// A scope of the recording's rules.
enum Scope {
    PatronBranch,
    ItemBranch,
    Category,
    Policy,
}

impl Library {
    fn db(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn cancellation_rule(&self, scope: &Scope, value: &str) {
        let central = Some(self.central);
        let scope = match scope {
            Scope::PatronBranch => (central, None, None),
            Scope::ItemBranch => (Some(self.annex()), None, None),
            Scope::Category => (central, Some(self.category), None),
            Scope::Policy => (central, None, Some(self.livros())),
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey {
                    branch: scope.0,
                    category: scope.1,
                    policy: scope.2,
                },
                values: vec![(
                    "waiting_hold_cancellation".to_owned(),
                    Some(value.to_owned()),
                )],
            })),
        )
        .unwrap();
    }

    fn annex(&self) -> BranchId {
        let branches = self.store.codes().unwrap().branches;
        branches
            .iter()
            .find(|branch| branch.id != self.central)
            .unwrap()
            .id
    }

    fn livros(&self) -> PolicyId {
        let policies = self.store.codes().unwrap().policies;
        policies
            .iter()
            .find(|policy| policy.name == "Livros")
            .unwrap()
            .id
    }

    /// The hold's state as the recording writes it.
    fn state(&self, hold: HoldId) -> String {
        self.db()
            .query_row(
                "SELECT coalesce(found, 'queued') FROM holds WHERE id = ?1",
                [hold.0],
                |row| row.get(0),
            )
            .optional()
            .unwrap()
            .unwrap_or_else(|| "ended".to_owned())
    }

    /// Puts the hold in a state of the recording, with the Item when it is set aside.
    fn put(&self, hold: HoldId, found: &str) {
        let found = (found != "queued").then_some(found);
        self.db()
            .execute(
                "UPDATE holds SET found = ?2, priority = ?2 IS NULL,
                        item_id = CASE WHEN ?2 IS NOT NULL THEN
                            (SELECT id FROM items WHERE barcode = '000A') END,
                        waiting_since = CASE WHEN ?2 = 'W' THEN '2026-11-20' END,
                        expires_on = CASE WHEN ?2 = 'W' THEN '2026-11-27' END
                 WHERE id = ?1",
                rusqlite::params![hold.0, found],
            )
            .unwrap();
    }

    fn giving_up(&self, patron: PatronId) -> GivingUp {
        let holds = self.store.holds(patron, date(2026, 11, 20)).unwrap();
        holds.first().unwrap().giving_up
    }

    fn ask(&self, patron: PatronId, hold: HoldId) -> Result<(), HoldRefused> {
        let asked = self
            .store
            .patron_hold(CirculationCommand::RequestHoldCancellation(
                HoldCancellationRequest {
                    at_terminal: false,
                    patron,
                    hold,
                    at: AT.parse().unwrap(),
                },
            ));
        done(asked)
    }

    fn cancel_as_patron(&self, patron: PatronId, hold: HoldId) -> Result<(), HoldRefused> {
        let cancelled = self
            .store
            .patron_hold(CirculationCommand::CancelHold(HoldCancellation {
                patron,
                hold,
                at: AT.parse().unwrap(),
                by_patron: true,
                reason: None,
            }));
        done(cancelled)
    }

    /// Whether the desk's list and the home count the hold as asked to cancel.
    fn listed(&self) -> bool {
        let holds = self.store.waiting_holds(None).unwrap();
        let listed = holds.iter().filter(|hold| hold.asked_to_cancel).count();
        let now = AT.parse::<jiff::Zoned>().unwrap().timestamp();
        let counted = self
            .store
            .pending(elzevir_app::staff::StaffId(0), now, Some(self.central))
            .unwrap();
        assert_eq!(
            u64::try_from(listed).unwrap(),
            counted.cancellation_requests
        );
        listed > 0
    }

    fn check_in(&self) -> CheckedIn {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: ITEM.to_owned(),
                desk: self.central,
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => done,
            other => panic!("{other:?}"),
        }
    }
}

fn done(
    answer: Result<CirculationOutput, elzevir_app::circulation_rules::CirculationDeskError>,
) -> Result<(), HoldRefused> {
    use elzevir_app::circulation_rules::CirculationDeskError as E;
    match answer {
        Ok(_) => Ok(()),
        Err(E::Refused(CirculationRefusal::Hold(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// The Item of the annex, now at Central, and the hold of a patron of Central waiting for
/// it there.
fn waiting() -> (Library, PatronId, HoldId) {
    let library = library(Some("1"));
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B2".to_owned(),
            name: "Anexo".to_owned(),
        }])),
    )
    .unwrap();
    library.item(ITEM, ItemStatus::default());
    library
        .db()
        .execute("UPDATE items SET home_branch = ?1", [library.annex().0])
        .unwrap();
    let patron = library.patron("000901");
    assert_eq!(library.hold(patron, ITEM, HoldLevel::Record, true), Ok(1));
    let hold = library
        .store
        .holds(patron, date(2026, 11, 20))
        .unwrap()
        .first()
        .unwrap()
        .id;
    library.put(hold, "W");
    (library, patron, hold)
}

/// Pass 2 probe `p2_rule_kinds_without_effect`, `waiting_hold_cancellation` part, inverted:
/// until W2-22 the desk alone cancelled a waiting hold whatever the rule said; now "1" lets
/// the patron ask, and "0" does not.
#[test]
fn waiting_hold_cancellation_decides_since_w2_22() {
    let outcome = |value: &str| {
        let (library, patron, hold) = waiting();
        library.cancellation_rule(&Scope::PatronBranch, value);
        library.ask(patron, hold)
    };
    assert_eq!(outcome("1"), Ok(()));
    assert_eq!(outcome("0"), Err(HoldRefused::SetAside));
}

/// Koha: `Koha::Hold::cancellation_requestable_from_opac`. Elzevir reads the rule at the
/// patron's branch, as Koha with `ReservesControlBranch` `PatronLibrary`.
#[test]
fn the_rule_decides_as_koha_decides_at_the_patrons_branch() {
    let cases: Vec<_> = recorded("rule")
        .into_iter()
        .filter(|fields| fields.get(1) == Some(&"PatronLibrary"))
        .collect();
    assert_eq!(cases.len(), 8);
    for fields in cases {
        let [name, _, may_ask] = fields[..] else {
            panic!("{fields:?}");
        };
        let (library, patron, hold) = waiting();
        let rules: &[(Scope, &str)] = match name {
            "none" => &[],
            "patron branch 0" => &[(Scope::PatronBranch, "0")],
            "patron branch 1" => &[(Scope::PatronBranch, "1")],
            "item branch 1" => &[(Scope::ItemBranch, "1")],
            "category 1" => &[(Scope::Category, "1")],
            "type 1" => &[(Scope::Policy, "1")],
            "category 1, type 0" => &[(Scope::Category, "1"), (Scope::Policy, "0")],
            "blank value" => &[(Scope::PatronBranch, "")],
            other => panic!("{other}"),
        };
        for (scope, value) in rules {
            library.cancellation_rule(scope, value);
        }
        let expected = if may_ask == "1" {
            (GivingUp::Ask, Ok(()), GivingUp::Asked)
        } else {
            (
                GivingUp::AtTheDesk,
                Err(HoldRefused::SetAside),
                GivingUp::AtTheDesk,
            )
        };
        // What the account offers, what the server answers, and what the account then says.
        let before = library.giving_up(patron);
        let asked = library.ask(patron, hold);
        let after = library.giving_up(patron);
        assert_eq!((before, asked, after), expected, "{name}");
    }
}

/// Koha: `Koha::Hold::is_cancelable_from_opac`, `cancellation_requestable_from_opac`.
#[test]
fn where_the_hold_stands_decides_between_cancelling_and_asking() {
    let cases = recorded("state");
    assert_eq!(cases.len(), 3);
    for fields in cases {
        let [found, may_cancel, may_ask] = fields[..] else {
            panic!("{fields:?}");
        };
        let (library, patron, hold) = waiting();
        library.cancellation_rule(&Scope::PatronBranch, "1");
        library.put(hold, found);
        assert_eq!(library.ask(patron, hold).is_ok(), may_ask == "1", "{found}");
        let cancelled = library.cancel_as_patron(patron, hold);
        assert_eq!(cancelled.is_ok(), may_cancel == "1", "{found}");
    }
    let (library, patron, hold) = waiting();
    library.cancellation_rule(&Scope::PatronBranch, "1");
    // Another patron's hold is not theirs to ask about, and one in the queue is cancelled.
    let other = library.patron("000902");
    assert_eq!(library.ask(other, hold), Err(HoldRefused::UnknownHold));
    library.put(hold, "queued");
    assert_eq!(library.ask(patron, hold), Err(HoldRefused::NotSetAside));
}

/// Koha: `circ/returns.pl`. The check-in cancels the waiting hold whose patron asked, and
/// the next hold in the queue takes the Item.
#[test]
fn the_checkin_cancels_what_koha_cancels() {
    let cases = recorded("checkin");
    assert_eq!(cases.len(), 3);
    for fields in cases {
        let [name, requests, first_after, next_after, found] = fields[..] else {
            panic!("{fields:?}");
        };
        let (library, patron, first) = waiting();
        library.cancellation_rule(&Scope::PatronBranch, "1");
        let next = (next_after != "-").then(|| {
            let other = library.patron("000902");
            assert_eq!(library.hold(other, ITEM, HoldLevel::Record, true), Ok(1));
            library
                .store
                .holds(other, date(2026, 11, 20))
                .unwrap()
                .first()
                .unwrap()
                .id
        });
        if requests == "1" {
            library.ask(patron, first).unwrap();
        }
        let back = library.check_in();
        assert_eq!(library.state(first), first_after, "{name}");
        let next_state = next.map_or_else(|| "-".to_owned(), |next| library.state(next));
        assert_eq!(next_state, next_after, "{name}");
        let answers = match back.hold.map(|hold| hold.found) {
            None => "-",
            Some(HoldMatch::Waiting(_)) => "Waiting",
            Some(HoldMatch::InTransit(_)) => "Transferred",
            Some(HoldMatch::Reserved(_)) => "Reserved",
        };
        assert_eq!(answers, found, "{name}");
        let cancelled = back.cancelled_on_request;
        assert_eq!(cancelled.is_some(), first_after == "ended", "{name}");
        if let Some(cancelled) = cancelled {
            assert_eq!((cancelled.hold, cancelled.patron), (first, patron));
            assert_check_in_logged(&library, first, patron);
        }
    }
}

/// The ended hold has no reason, and the check-in is in the History of the hold and of its
/// patron.
fn assert_check_in_logged(library: &Library, hold: HoldId, patron: PatronId) {
    let db = library.db();
    let ended: (String, Option<String>) = db
        .query_row(
            "SELECT outcome, cancellation_reason FROM ended_holds",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(ended, ("CANCELLED".to_owned(), None));
    for (kind, id) in [(AuditEntity::Hold, hold.0), (AuditEntity::Patron, patron.0)] {
        for command in ["circ.request_hold_cancellation", "circ.checkin"] {
            let entries: i64 = db
                .query_row(
                    "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                     WHERE l.kind = ?1 AND e.entity_kind = ?2 AND e.entity_id = ?3",
                    rusqlite::params![command, kind.number(), id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(entries, 1, "{command} {kind:?}");
        }
    }
}

/// Koha: `Koha::Hold::cancellation_requested`, `filter_by_has_cancellation_requests`. A
/// second request is the one difference (DEV-0010): Koha lists the hold twice.
#[test]
fn a_request_stays_with_a_hold_back_in_the_queue_and_is_kept_once() {
    let (library, patron, hold) = waiting();
    library.cancellation_rule(&Scope::PatronBranch, "1");
    library.ask(patron, hold).unwrap();
    let requests = || -> Vec<(i64, String)> {
        library
            .db()
            .prepare("SELECT hold_id, requested_at FROM hold_cancellation_requests")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let first = requests();
    assert_eq!(first.len(), 1);
    for fields in recorded("reverted") {
        let [step, requested, listed] = fields[..] else {
            panic!("{fields:?}");
        };
        match step {
            "waiting" => {}
            "back in the queue" => library.put(hold, "queued"),
            "waiting again" => library.put(hold, "W"),
            "asked twice" => {
                library.ask(patron, hold).unwrap();
                assert_eq!(listed, "2");
            }
            other => panic!("{other}"),
        }
        assert_eq!(requests() == first, requested == "1", "{step}");
        assert_eq!(library.listed(), listed != "0", "{step}");
    }
    // The hold's end takes the request with it.
    library.check_in();
    assert_eq!(requests(), []);
}

/// A terminal asks the staff about a hold still in the queue where the library chose so
/// (sip2.md, item 46). The hold keeps its place, the desk finds it and only cancels it.
#[test]
fn a_hold_in_the_queue_asked_about_at_a_terminal_is_listed_apart_until_it_is_cancelled() {
    let (library, patron, hold) = waiting();
    library.put(hold, "queued");
    let ask = |at_terminal| {
        done(
            library
                .store
                .patron_hold(CirculationCommand::RequestHoldCancellation(
                    HoldCancellationRequest {
                        at_terminal,
                        patron,
                        hold,
                        at: AT.parse().unwrap(),
                    },
                )),
        )
    };
    assert_eq!(ask(false), Err(HoldRefused::NotSetAside));
    assert_eq!((ask(true), ask(true)), (Ok(()), Ok(())));

    let asked = |branch| library.store.queued_requests(branch).unwrap();
    let day = AT.parse::<jiff::Zoned>().unwrap().date();
    let [request] = &asked(Some(library.central))[..] else {
        panic!("one request");
    };
    assert_eq!(
        (request.hold, request.priority, request.asked_on),
        (hold, 1, day)
    );
    assert_eq!(asked(Some(library.annex())), []);
    // It waits for no pickup, so the list of those counts nothing.
    assert!(!library.listed());
    let theirs = library.store.holds(patron, day).unwrap();
    assert!(theirs[0].asked_to_cancel && theirs[0].giving_up == GivingUp::Cancel);

    let act = |action| -> WaitingHoldsActed {
        let change = WaitingHoldsChange {
            holds: vec![hold],
            action,
            at: AT.parse().unwrap(),
        };
        let command = CirculationCommand::ActOnWaitingHolds(change);
        match submit(&library.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(CirculationOutput::WaitingHoldsActed(acted))) => acted,
            other => panic!("{other:?}"),
        }
    };
    for action in [
        WaitingAction::NotifyAgain,
        WaitingAction::ChangeLastDay(day),
    ] {
        assert_eq!(act(action).refused, [(hold, WaitingRefusal::NotWaiting)]);
    }
    assert_eq!(act(WaitingAction::Cancel(None)).done, [(hold, patron)]);
    assert_eq!(library.state(hold), "ended");
    assert_eq!(asked(None), []);
}

/// A hold in the queue nobody asked about is not of this list, whatever its number.
#[test]
fn the_list_never_cancels_a_hold_in_the_queue_that_nobody_asked_about() {
    let (library, _, hold) = waiting();
    library.put(hold, "queued");
    let change = WaitingHoldsChange {
        holds: vec![hold],
        action: WaitingAction::Cancel(None),
        at: AT.parse().unwrap(),
    };
    let command = CirculationCommand::ActOnWaitingHolds(change);
    submit(&library.store, WriteCommand::Circulation(command)).unwrap();
    assert_eq!(library.state(hold), "queued");
}
