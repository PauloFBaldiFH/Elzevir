// SPDX-License-Identifier: GPL-3.0-or-later
//! The group "Holds and loan period" (evolution roadmap item W2-20, PR 3b;
//! docs/specs/circulation/high-holds.md, part b): the five `decreaseLoanHighHolds`
//! choices saved, read back with their source, refused when they do not fit, and resolved
//! into the settings the shorter loan reads.

use elzevir_app::circulation_settings::{OptionName, OptionSet};
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatus};

use super::*;

fn save_value(
    library: &Library,
    choice: ChoiceKey,
    value: ChoiceValue,
    row_version: i64,
) -> Result<(), CirculationSettingsRefusal> {
    match change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version,
            reason: None,
        },
    ) {
        Ok(WriteOutput::CirculationSettings) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// With nothing saved the settings are Koha's: off, static, 0, 0 and no status.
#[test]
fn the_group_starts_at_kohas_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let policy = library.store.circulation_policy().unwrap();
    let settings = policy.high_holds();
    assert!(!settings.enabled);
    assert_eq!(settings.control, Some(HighHoldsControl::Static));
    assert_eq!((settings.threshold, settings.duration), (0, 0));
    assert_eq!(settings.ignored.iter().count(), 0);
    assert_eq!(
        policy.decrease_loan_high_holds_duration().source,
        Source::KohaDefault
    );
}

/// Each saved value comes back as saved, from the institution row, and reaches the
/// settings the shorter loan reads; a set keeps Koha's order whatever order it came in.
#[test]
fn each_saved_value_resolves_into_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let saves = [
        (ChoiceKey::DecreaseLoanHighHolds, ChoiceValue::Boolean(true)),
        (
            ChoiceKey::DecreaseLoanHighHoldsControl,
            ChoiceValue::Option(OptionName("dynamic")),
        ),
        (
            ChoiceKey::DecreaseLoanHighHoldsValue,
            ChoiceValue::WholeNumber(2),
        ),
        (
            ChoiceKey::DecreaseLoanHighHoldsDuration,
            ChoiceValue::WholeNumber(7),
        ),
        (
            ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses,
            ChoiceValue::OptionSet(OptionSet::from_text("notforloan,itemlost").unwrap()),
        ),
    ];
    let first = library.store.circulation_row().unwrap().row_version;
    for (version, (choice, value)) in (first..).zip(saves) {
        save_value(&library, choice, value, version).unwrap();
    }
    let last = library.store.circulation_row().unwrap().row_version;
    assert_eq!(last, first + 5);
    let policy = library.store.circulation_policy().unwrap();
    let settings = policy.high_holds();
    assert!(settings.enabled);
    assert_eq!(settings.control, Some(HighHoldsControl::Dynamic));
    assert_eq!((settings.threshold, settings.duration), (2, 7));
    assert_eq!(
        settings.ignored.iter().collect::<Vec<_>>(),
        [IgnoredStatus::Lost, IgnoredStatus::NotForLoan]
    );
    assert_eq!(
        policy.decrease_loan_high_holds_value().source,
        Source::Institution { row_version: last }
    );
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let stored: String = connection
        .query_row(
            "SELECT decrease_loan_high_holds_ignore_statuses FROM circulation_settings",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, "itemlost,notforloan");
    // The empty set is a saved value, not the default: Koha's own empty text.
    save_value(
        &library,
        ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses,
        ChoiceValue::OptionSet(OptionSet::EMPTY),
        last,
    )
    .unwrap();
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(policy.high_holds().ignored.iter().count(), 0);
    assert_eq!(
        policy.decrease_loan_high_holds_ignore_statuses().source,
        Source::Institution {
            row_version: last + 1
        }
    );
}

/// A value of another type, or a set with a value the choice does not list, is refused
/// before any write; the columns refuse what the types cannot hold.
#[test]
fn values_that_do_not_fit_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let first = library.store.circulation_row().unwrap().row_version;
    let wrong = |choice, value| {
        assert_eq!(
            save_value(&library, choice, value, first),
            Err(CirculationSettingsRefusal::WrongType(Choice(choice)))
        );
    };
    wrong(
        ChoiceKey::DecreaseLoanHighHoldsValue,
        ChoiceValue::Boolean(true),
    );
    wrong(
        ChoiceKey::DecreaseLoanHighHoldsControl,
        ChoiceValue::WholeNumber(1),
    );
    wrong(
        ChoiceKey::DecreaseLoanHighHolds,
        ChoiceValue::OptionSet(OptionSet::EMPTY),
    );
    assert_eq!(library.store.circulation_row().unwrap().row_version, first);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    for sql in [
        "UPDATE circulation_settings SET decrease_loan_high_holds_control = 'often'",
        "UPDATE circulation_settings SET decrease_loan_high_holds_value = -1",
        "UPDATE circulation_settings SET decrease_loan_high_holds_duration = 4294967296",
        "UPDATE circulation_settings SET decrease_loan_high_holds = 2",
    ] {
        assert!(connection.execute(sql, []).is_err(), "{sql}");
    }
}
