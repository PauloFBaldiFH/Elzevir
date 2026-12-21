// SPDX-License-Identifier: GPL-3.0-or-later
//! The group "Debt and fines" of the circulation choices (evolution roadmap item W1-8b;
//! docs/specs/operations/policy-choices.md, item 23): the debt limit for holds placed by
//! patrons (Koha: `maxoutstanding`) and the overdue fine cap (Koha: `MaxFine`), saved with
//! a reason, deciding the next hold and the next fine, with their previews.

use elzevir_app::circulation_settings::MoneyLimit;

use super::*;

const HOLD_LIMIT: Choice = Choice(ChoiceKey::HoldDebtLimit);
const FINE_CAP: Choice = Choice(ChoiceKey::OverdueFineCap);

pub(super) fn limit(cents: i64) -> ChoiceValue {
    ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents)))
}

pub(super) fn save_money(
    library: &Library,
    choice: Choice,
    value: ChoiceValue,
    reason: Option<&str>,
) -> Result<(), CirculationSettingsRefusal> {
    let row_version = library.store.circulation_row().unwrap().row_version;
    match change(
        library,
        CirculationSettingsCommand::Save {
            choice,
            value,
            row_version,
            reason: reason.map(str::to_owned),
        },
    ) {
        Ok(WriteOutput::CirculationSettings) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// A patron who owes 6.00 after returning an Item two days late at 3.00 a day.
pub(super) fn owing(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library.rules(&[
        ("reservesallowed", ""),
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "3.00"),
        ("chargeperiod", "1"),
    ]);
    library
        .lend("0002", "2026-11-01T10:00:00-03:00", false)
        .unwrap();
    library
        .give_back("0002", library.central, "2026-11-10T10:00:00-03:00")
        .unwrap();
    library
}

/// The limit saved decides the next hold placed in the OPAC or the API; the debt exactly
/// at the limit does not refuse (Koha compares with "greater than"); the desk never looks
/// at the debt; and the preview counts the patrons above the limit now and after.
#[test]
fn the_hold_debt_limit_saved_decides_the_next_hold_a_patron_places() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let asked = (HoldLevel::Record, library.central);
    let refused = |cents| {
        Err(HoldRefused::Rules(HoldRefusal::DebtLimit {
            owed: Money(600),
            limit: Money(cents),
        }))
    };
    assert_eq!(
        library.hold_asked(library.patron, "0001", asked, true),
        refused(500)
    );
    let store = &library.store;
    assert_eq!(
        store
            .impact(
                ChoiceKey::HoldDebtLimit,
                ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
                &previewed()
            )
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 1, after: 0 })
    );
    assert_eq!(
        store
            .impact(ChoiceKey::HoldDebtLimit, limit(599), &previewed())
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 1, after: 1 })
    );

    // A change of a patron-block choice needs a reason; nothing is written without it.
    assert_eq!(
        save_money(&library, HOLD_LIMIT, limit(600), None),
        Err(CirculationSettingsRefusal::ReasonRequired(HOLD_LIMIT))
    );
    assert_eq!(
        save_money(&library, HOLD_LIMIT, limit(-1), Some("below")),
        Err(CirculationSettingsRefusal::NegativeAmount(HOLD_LIMIT))
    );
    assert_eq!(store.circulation_row().unwrap().hold_debt_limit, None);

    // At the limit: the hold is placed.
    save_money(&library, HOLD_LIMIT, limit(600), Some("board decision")).unwrap();
    let policy = store.circulation_policy().unwrap();
    assert_eq!(
        policy.hold_debt_limit().source,
        Source::Institution { row_version: 2 }
    );
    let placed = library.hold_asked(library.patron, "0001", asked, true);
    assert_eq!(placed.map(|placed| placed.priority), Ok(1));

    // One cent below the debt refuses again, naming the saved limit.
    save_money(&library, HOLD_LIMIT, limit(599), Some("one cent less")).unwrap();
    assert_eq!(
        library.hold_asked(library.patron, "0002", asked, true),
        refused(599)
    );
    // The desk does not look at the debt (the record already has the patron's hold).
    assert!(!matches!(
        library.hold_asked(library.patron, "0002", asked, false),
        Err(HoldRefused::Rules(HoldRefusal::DebtLimit { .. }))
    ));

    let last = last_change(&store.changes().unwrap(), ChoiceKey::HoldDebtLimit).unwrap();
    assert_eq!(
        (last.before, last.after, last.reason.as_deref()),
        (Some(limit(600)), Some(limit(599)), Some("one cent less"))
    );
}

/// "No limit", a limit of zero and an empty column are three values: no debt stops the
/// hold, any debt does, and Koha's 5.00 applies again.
#[test]
fn no_limit_a_zero_limit_and_the_default_are_three_values() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let asked = (HoldLevel::Record, library.central);
    save_money(
        &library,
        HOLD_LIMIT,
        ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
        Some("no debt rule"),
    )
    .unwrap();
    assert_eq!(
        library.store.circulation_row().unwrap().hold_debt_limit,
        Some(MoneyLimit::NoLimit)
    );
    assert!(
        library
            .hold_asked(library.patron, "0001", asked, true)
            .is_ok()
    );
    // A limit of zero is not "No limit": any debt stops the next hold (Koha's `0.00`).
    save_money(&library, HOLD_LIMIT, limit(0), Some("no debt allowed")).unwrap();
    assert_eq!(
        library.hold_asked(library.patron, "0002", asked, true),
        Err(HoldRefused::Rules(HoldRefusal::DebtLimit {
            owed: Money(600),
            limit: Money(0),
        }))
    );
    let reset = change(
        &library,
        CirculationSettingsCommand::Reset {
            choice: HOLD_LIMIT,
            row_version: 3,
            reason: Some("back to Koha".to_owned()),
        },
    );
    assert!(matches!(reset, Ok(WriteOutput::CirculationSettings)));
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(
        policy.hold_debt_limit(),
        elzevir_domain::policy::Resolved {
            value: MoneyLimit::Above(Money(500)),
            source: Source::KohaDefault,
        }
    );
    // The column refuses what no value of the choice stores.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    assert!(
        connection
            .execute(
                "UPDATE circulation_settings SET hold_debt_limit = -2 WHERE id = 1",
                []
            )
            .is_err()
    );
}

/// The cap saved stops the next fine at what the patron may owe in overdue fines
/// (Koha: `C4::Overdues::UpdateFine` with `MaxFine`); the preview counts the patrons
/// whose fines already reach it.
#[test]
fn the_fine_cap_saved_stops_the_next_fine() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "3.00"),
        ("chargeperiod", "1"),
    ]);
    for barcode in ["0001", "0002"] {
        library
            .lend(barcode, "2026-11-01T10:00:00-03:00", false)
            .unwrap();
    }
    // Two days late at 3.00: 6.00 owed.
    library
        .give_back("0002", library.central, "2026-11-10T10:00:00-03:00")
        .unwrap();
    let owed = || library.read::<i64>("SELECT sum(outstanding) FROM account_lines");
    assert_eq!(owed(), 600);
    let store = &library.store;
    assert_eq!(
        store
            .impact(ChoiceKey::OverdueFineCap, limit(600), &previewed())
            .unwrap(),
        Some(Impact::PatronsAtFineCap { now: 0, after: 1 })
    );
    assert_eq!(
        save_money(&library, FINE_CAP, limit(800), Some(" ")),
        Err(CirculationSettingsRefusal::ReasonRequired(FINE_CAP))
    );
    save_money(&library, FINE_CAP, limit(800), Some("council rule")).unwrap();
    // Four days late would be 12.00; only 2.00 fit under the 8.00 cap.
    library
        .give_back("0001", library.central, "2026-11-12T10:00:00-03:00")
        .unwrap();
    assert_eq!(owed(), 800);
    assert_eq!(
        store
            .impact(
                ChoiceKey::OverdueFineCap,
                ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
                &previewed()
            )
            .unwrap(),
        Some(Impact::PatronsAtFineCap { now: 1, after: 0 })
    );
}
