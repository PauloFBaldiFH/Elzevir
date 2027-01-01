// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron moves their own hold to another pickup branch
//! (docs/specs/opac/patron-account.md, item 25b; evolution item W2-26), against
//! `koha-hold-pickup-change.tsv`, recorded on the oracle by
//! `tools/koha-parity/hold_pickup_change.pl`.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore, Impact,
    OptionSet,
};
use elzevir_app::holds::{HoldPickupChange, PickupChangeRefusal};
use elzevir_app::loans::LoanDesk;
use elzevir_app::trail::{TrailReader, What, describe};
use elzevir_app::transfers::TransferLimitsChange;
use elzevir_domain::hold::HoldMatch;
use rusqlite::{Connection, OptionalExtension, params};

use super::*;

/// The recording of `tools/koha-parity/hold_pickup_change.pl`.
const ORACLE: &str = include_str!("koha-hold-pickup-change.tsv");

/// The recording's lines of `kind`, without the kind.
fn recorded(kind: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .filter_map(|line| line.strip_prefix(kind)?.strip_prefix('\t'))
        .map(|line| line.split('\t').collect())
        .collect()
}

/// The recording's library: branches A, B and C, an Item that lives and is at A and one at
/// B, and a patron of A.
struct Branches {
    library: Library,
    patron: PatronId,
}

const A: BranchId = BranchId(1);
const ITEM_A: &str = "00A1";
const ITEM_B: &str = "00B1";

impl Branches {
    fn new() -> Self {
        let library = library(Some("1"));
        for (code, name) in [("B2", "Norte"), ("B3", "Sul")] {
            submit(
                &library.store,
                WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                    table: CodeTable::Branch,
                    code: code.to_owned(),
                    name: name.to_owned(),
                }])),
            )
            .unwrap();
        }
        library.item(ITEM_A, ItemStatus::default());
        library.item(ITEM_B, ItemStatus::default());
        assert_eq!(library.central, A);
        let patron = library.patron("000901");
        let new = Self { library, patron };
        new.db()
            .execute(
                "UPDATE items SET home_branch = 2, holding_branch = 2 WHERE barcode = ?1",
                [ITEM_B],
            )
            .unwrap();
        new
    }

    fn db(&self) -> Connection {
        Connection::open(self.library.dir.path().join("elzevir.db")).unwrap()
    }

    fn allow(&self, statuses: &str) {
        let row_version = self.library.store.circulation_row().unwrap().row_version;
        let value = ChoiceValue::OptionSet(OptionSet::from_text(statuses).unwrap());
        submit(
            &self.library.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(ChoiceKey::PatronChangesPickup),
                value,
                row_version,
                reason: None,
            }),
        )
        .unwrap();
    }

    fn rule(&self, name: &str, value: &str) {
        submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: vec![(name.to_owned(), Some(value.to_owned()))],
            })),
        )
        .unwrap();
    }

    fn limit(&self, blocked: &[(i64, i64)]) {
        let policy = self
            .db()
            .query_row("SELECT policy_id FROM items LIMIT 1", [], |row| row.get(0))
            .unwrap();
        submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::SetTransferLimits(
                TransferLimitsChange {
                    policy: elzevir_domain::catalog::PolicyId(policy),
                    blocked: blocked
                        .iter()
                        .map(|(from, to)| (BranchId(*from), BranchId(*to)))
                        .collect(),
                    read: None,
                },
            )),
        )
        .unwrap();
    }

    /// A hold picked up at B in a state of the recording: in transit, the first Item is on
    /// its way from A to B.
    fn hold(&self, state: &str, level: HoldLevel) -> HoldId {
        self.library
            .hold(self.patron, ITEM_A, level, false)
            .unwrap();
        let hold = self
            .library
            .store
            .holds(self.patron, date(2026, 11, 20))
            .unwrap()
            .first()
            .unwrap()
            .id;
        let found = match state {
            "intransit" => Some("T"),
            "waiting" => Some("W"),
            _ => None,
        };
        let db = self.db();
        db.execute(
            "UPDATE holds SET pickup_id = 2, found = ?2, suspended = ?3, priority = ?2 IS NULL,
                    item_id = CASE WHEN ?2 IS NULL THEN item_id ELSE
                        (SELECT id FROM items WHERE barcode = '00A1') END
             WHERE id = ?1",
            params![hold.0, found, state == "suspended"],
        )
        .unwrap();
        if state == "intransit" {
            db.execute(
                "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
                 SELECT id, 1, 2, 'Reserve', ?1 FROM items WHERE barcode = '00A1'",
                [AT],
            )
            .unwrap();
        }
        hold
    }

    fn move_to(&self, patron: PatronId, hold: HoldId, pickup: i64) -> Result<(), HoldRefused> {
        let command = CirculationCommand::ChangeHoldPickup(HoldPickupChange {
            patron,
            hold,
            pickup: BranchId(pickup),
            at: AT.parse().unwrap(),
        });
        match self.library.store.patron_hold(command) {
            Ok(CirculationOutput::HoldPickupChanged) => Ok(()),
            Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn may_change(&self) -> bool {
        let holds = self
            .library
            .store
            .holds(self.patron, date(2026, 11, 20))
            .unwrap();
        holds.first().unwrap().pickup_may_change
    }

    /// The branches the page offers, or why it offers none.
    fn offered(&self, hold: HoldId) -> Result<Vec<i64>, PickupChangeRefusal> {
        let choices = self
            .library
            .store
            .pickup_choices(self.patron, hold, date(2026, 11, 20))
            .unwrap()
            .unwrap()?;
        Ok(choices.branches.iter().map(|(id, _)| id.0).collect())
    }

    fn check_in(&self, desk: i64) -> Option<HoldMatch> {
        match submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: ITEM_A.to_owned(),
                desk: BranchId(desk),
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => {
                done.hold.map(|hold| hold.found)
            }
            other => panic!("{other:?}"),
        }
    }
}

/// Koha: `Koha::Hold::can_update_pickup_location_opac`. What the account offers, what the
/// page answers and what the server does agree.
#[test]
fn the_patron_moves_the_holds_koha_lets_them_move() {
    let cases = recorded("status");
    assert_eq!(cases.len(), 20);
    let mut library: Option<(&str, Branches)> = None;
    for fields in cases {
        let [preference, state, may_move] = fields[..] else {
            panic!("{fields:?}");
        };
        if library.as_ref().is_none_or(|(last, _)| *last != preference) {
            let new = Branches::new();
            new.allow(if preference == "-" { "" } else { preference });
            library = Some((preference, new));
        }
        let (_, branches) = library.as_ref().unwrap();
        let hold = branches.hold(state, HoldLevel::Record);
        let expected = match (may_move, state) {
            ("1", _) => Ok(()),
            (_, "waiting") => Err(PickupChangeRefusal::Waiting),
            _ => Err(PickupChangeRefusal::NotAllowed),
        };
        let case = format!("{preference}, {state}");
        assert_eq!(branches.may_change(), expected.is_ok(), "{case}");
        assert_eq!(branches.offered(hold).map(drop), expected, "{case}");
        assert_eq!(
            branches.move_to(branches.patron, hold, 3),
            expected.map_err(HoldRefused::PickupChange),
            "{case}"
        );
        branches.db().execute("DELETE FROM holds", []).unwrap();
        branches.db().execute("DELETE FROM transfers", []).unwrap();
    }
}

/// Koha: `Koha::Hold::set_pickup_location`, `Koha::Item::pickup_locations` and
/// `Koha::Biblio::pickup_locations`.
#[test]
fn the_branches_that_serve_are_kohas() {
    let cases = recorded("serves");
    assert_eq!(cases.len(), 14);
    let mut library: Option<(&str, Branches)> = None;
    for fields in cases {
        let [case, level, accepted] = fields[..] else {
            panic!("{fields:?}");
        };
        if library.as_ref().is_none_or(|(last, _)| *last != case) {
            let new = Branches::new();
            new.allow("pending");
            library = Some((case, new));
        }
        let (_, branches) = library.as_ref().unwrap();
        branches.db().execute("DELETE FROM holds", []).unwrap();
        let level = if level == "item" {
            HoldLevel::Item
        } else {
            HoldLevel::Record
        };
        // The rule and the limits come after the hold, as they may in a library.
        branches.rule("holdallowed", "from_any_library");
        let hold = branches.hold("pending", level);
        match case {
            "no rule" => {}
            "fulfillment homebranch" => branches.rule("hold_fulfillment_policy", "homebranch"),
            "fulfillment holdingbranch" => {
                branches.rule("hold_fulfillment_policy", "holdingbranch");
            }
            "allowed from_home_library" => branches.rule("holdallowed", "from_home_library"),
            "allowed not_allowed" => branches.rule("holdallowed", "not_allowed"),
            "limit A to C" => branches.limit(&[(1, 3)]),
            "limits A to C, B to C" => branches.limit(&[(1, 3), (2, 3)]),
            other => panic!("{other}"),
        }
        let expected: Vec<i64> = [("A", 1), ("B", 2), ("C", 3)]
            .iter()
            .filter(|(name, _)| accepted.split(',').any(|one| one == *name))
            .map(|(_, id)| *id)
            .collect();
        let mut offered = branches.offered(hold).unwrap();
        offered.sort_unstable();
        assert_eq!(offered, expected, "{case}, {level:?}");
        for pickup in 1..=3 {
            let moved = branches.move_to(branches.patron, hold, pickup);
            assert_eq!(
                moved.is_ok(),
                expected.contains(&pickup),
                "{case}, {level:?}, {pickup}"
            );
        }
    }
}

/// Only the pickup branch changes; an Item on its way keeps its transfer, and the check-in
/// where it arrives sends it on to the new branch.
#[test]
fn the_hold_keeps_what_koha_keeps() {
    let cases = recorded("kept");
    assert_eq!(cases.len(), 3);
    for fields in cases {
        let [state, _, priority, found, suspended, goes_to, answers] = fields[..] else {
            panic!("{fields:?}");
        };
        let branches = Branches::new();
        branches.allow("pending,intransit,suspended");
        let hold = branches.hold(state, HoldLevel::Record);
        branches.move_to(branches.patron, hold, 3).unwrap();
        let kept: (i64, i64, Option<String>, bool) = branches
            .db()
            .query_row(
                "SELECT pickup_id, priority, found, suspended FROM holds WHERE id = ?1",
                [hold.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        let expected = (
            3,
            priority.parse().unwrap(),
            (found != "-").then(|| found.to_owned()),
            suspended == "1",
        );
        assert_eq!(kept, expected, "{state}");
        let transfer: Option<i64> = branches
            .db()
            .query_row(
                "SELECT to_branch FROM transfers WHERE arrived_at IS NULL",
                [],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        assert_eq!(transfer, (goes_to == "B").then_some(2), "{state}");
        let desk = if state == "intransit" { 2 } else { 1 };
        let answer = match branches.check_in(desk) {
            None => "-",
            Some(HoldMatch::Waiting(_)) => "Waiting",
            Some(HoldMatch::InTransit(_)) => "Transferred",
            Some(HoldMatch::Reserved(_)) => "Reserved",
        };
        assert_eq!(answer, answers, "{state}");
        if state == "intransit" {
            sent_on(&branches, hold);
        }
    }
}

/// The desk at B confirms the Item for the moved hold: it goes on to C.
fn sent_on(branches: &Branches, hold: HoldId) {
    let aside = submit(
        &branches.library.store,
        WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: ITEM_A.to_owned(),
            desk: BranchId(2),
            branch_desk: None,
            at: AT.parse().unwrap(),
        })),
    );
    let Ok(WriteOutput::Circulation(CirculationOutput::HoldSetAside(aside))) = aside else {
        panic!("{aside:?}");
    };
    assert_eq!(aside.pickup, BranchId(3));
    let legs: Vec<(i64, i64)> = branches
        .library
        .store
        .readers()
        .read(|c| {
            c.prepare("SELECT from_branch, to_branch FROM transfers WHERE arrived_at IS NULL")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .unwrap();
    assert_eq!(legs, [(2, 3)]);
}

#[test]
fn another_patrons_hold_and_an_unknown_branch_change_nothing() {
    let branches = Branches::new();
    branches.allow("pending");
    let hold = branches.hold("pending", HoldLevel::Record);
    let other = branches.library.patron("000902");
    assert_eq!(
        branches.move_to(other, hold, 1),
        Err(HoldRefused::UnknownHold)
    );
    let today = date(2026, 11, 20);
    let read = branches.library.store.pickup_choices(other, hold, today);
    assert_eq!(read.unwrap(), None);
    assert_eq!(
        branches.move_to(branches.patron, HoldId(999), 1),
        Err(HoldRefused::UnknownHold)
    );
    assert_eq!(
        branches.move_to(branches.patron, hold, 99),
        Err(HoldRefused::UnknownBranch)
    );
    let holds = branches
        .library
        .store
        .holds(branches.patron, date(2026, 11, 20))
        .unwrap();
    assert_eq!(holds.first().unwrap().pickup, "Norte");
}

/// The write shows in the History of the hold and of its patron, with the branch chosen.
#[test]
fn the_history_says_where_the_hold_goes() {
    let branches = Branches::new();
    branches.allow("pending");
    let hold = branches.hold("pending", HoldLevel::Record);
    branches.move_to(branches.patron, hold, 3).unwrap();
    for (entity, id) in [
        (AuditEntity::Hold, hold.0),
        (AuditEntity::Patron, branches.patron.0),
    ] {
        let page = branches.library.store.trail(entity, id, 0, 20).unwrap();
        let entry = page.entries.first().unwrap();
        assert_eq!(entry.kind, "circ.change_hold_pickup");
        assert!(
            matches!(describe(entry, None), What::HoldPickup { branch: 3 }),
            "{entity:?}"
        );
    }
}

/// The preview counts the holds there are by where they stand.
#[test]
fn the_preview_counts_the_holds_patrons_may_move() {
    let branches = Branches::new();
    branches.hold("suspended", HoldLevel::Record);
    let impact = |statuses: &str| {
        let value = ChoiceValue::OptionSet(OptionSet::from_text(statuses).unwrap());
        branches
            .library
            .store
            .impact(ChoiceKey::PatronChangesPickup, value, &AT.parse().unwrap())
            .unwrap()
    };
    let counted = |now, after| {
        Some(Impact::HoldsThatMayMove {
            now,
            after,
            holds: 1,
        })
    };
    assert_eq!(impact("pending"), counted(0, 0));
    assert_eq!(impact("pending,suspended"), counted(0, 1));
    branches.allow("suspended");
    assert_eq!(impact(""), counted(1, 0));
}

/// Item 12 of docs/specs/circulation/any-edition.md: one pickup branch for every edition.
#[test]
fn a_request_for_any_edition_moves_whole_to_a_branch_that_serves_every_edition() {
    let library = Branches::new();
    let other = record(&library.library.store, "Dom Casmurro, 2019");
    let work: i64 = library
        .db()
        .query_row(
            "UPDATE instances SET work_id = (SELECT work_id FROM instances WHERE id <> ?1)
             WHERE id = ?1 RETURNING work_id",
            [other.0],
            |row| row.get(0),
        )
        .unwrap();
    library
        .db()
        .execute(
            "UPDATE items SET instance_id = ?1 WHERE barcode = ?2",
            params![other.0, ITEM_B],
        )
        .unwrap();
    library.allow("pending");
    any_edition::take_requests(&library.library.store, true);
    submit(
        &library.library.store,
        WriteCommand::Circulation(CirculationCommand::HoldAnyEdition(
            elzevir_app::hold_requests::AnyEditionHold {
                patron: library.patron,
                work: elzevir_domain::catalog::WorkId(work),
                pickup: A,
                from: None,
                until: None,
                note: None,
                at: AT.parse().unwrap(),
                send: None,
                by_patron: true,
                without: Vec::new(),
            },
        )),
    )
    .unwrap();
    let holds = library
        .library
        .store
        .holds(library.patron, date(2026, 11, 20))
        .unwrap();
    let [first, second] = holds.as_slice() else {
        panic!("{holds:?}");
    };
    let change = |hold: HoldId, pickup| {
        submit(
            &library.library.store,
            WriteCommand::Circulation(CirculationCommand::ChangeHoldPickup(HoldPickupChange {
                patron: library.patron,
                hold,
                pickup: BranchId(pickup),
                at: AT.parse().unwrap(),
            })),
        )
    };
    // The Item of the second edition is at the second branch and may go anywhere; that of
    // the first may not go there.
    library.limit(&[(1, 2)]);
    let refused = change(second.id, 2);
    assert!(
        matches!(
            refused,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Hold(HoldRefused::Rules(HoldRefusal::PickupNotValid))
            )))
        ),
        "{refused:?}"
    );
    change(first.id, 3).unwrap();
    let pickups: Vec<i64> = library
        .db()
        .prepare("SELECT pickup_id FROM holds")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(pickups, [3, 3]);
}
