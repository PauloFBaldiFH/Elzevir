// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices saved in `circulation_settings` (ADR 0021, item 4;
//! docs/specs/operations/policy-choices.md, items 12 to 16): the row, its command, and
//! `ReturnBeforeExpiry` deciding the next checkout and renewal, and what the choices screen
//! reads (items 17 to 20).

use elzevir_app::audit_entities::{AuditEntity, CIRCULATION_SETTINGS};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsRefusal,
    CirculationSettingsStore, Impact, OptionName, OptionSet, in_force, installed, last_change,
};
use elzevir_app::policy::CirculationPolicies;
use elzevir_data::policy_choice::{ChoiceDomain, ChoiceType};
use elzevir_domain::policy::Source;

use super::*;

mod acquisitions;
mod anonymized;
mod authorized_exceptions;
mod auto_return;
mod automatic_by_hand;
mod barcode_filter;
mod changed_zone;
mod checkin_blocks;
mod checkin_told;
mod chosen_due;
mod closed_days;
mod course_rules;
mod daylight_saving;
mod debt;
mod debt_limits;
mod debts_not_counted;
mod desk_blocks;
mod desk_statuses;
mod due_preview;
mod exception_reasons;
mod expired_hold_next;
mod expired_patron;
mod file_values;
mod fine_of_the_loan;
mod fixed_pickup;
mod held_items;
mod high_holds;
mod hold_closed_days;
mod hold_days;
mod hold_end;
mod hold_fees;
mod hold_notes;
mod hold_override;
mod hold_subjects;
mod holds;
mod kit_items;
mod kit_pieces;
mod late_renewal;
mod level_exceptions;
mod library_profiles;
mod loan_simulator;
mod loss_worth;
mod lost_items;
mod no_more_time;
mod no_renewal;
mod on_site;
mod on_site_use;
mod opac_account;
mod opening_hours;
mod other_copies;
mod overdue_ends;
mod overdue_renewals;
mod own_device;
mod parts;
mod patron_blocks;
mod previous_loan;
mod read_back;
mod renew_when_paid;
mod renewal_dates_oracle;
mod renewal_exceptions;
mod renewal_fines;
mod renewal_rehearsal;
mod rental_fees;
mod rule_branches;
mod rule_branches_apart;
mod rule_branches_of_holds;
mod rule_branches_of_losses;
mod rule_branches_of_renewals;
mod rule_branches_of_returns;
mod several_copies;
mod shelf_pickup;
mod shelf_rules;
mod situation;
mod staff_access;
mod statuses_read_here;
mod statuses_without_holds;
mod undo;
mod withdrawal;
mod younger_patron;

/// When the choices screen is opened, after every loan of these tests is due.
fn previewed() -> Zoned {
    "2026-12-15T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

const RETURN_BEFORE_EXPIRY: Choice = Choice(ChoiceKey::ReturnBeforeExpiry);

fn change(
    library: &Library,
    command: CirculationSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    submit(&library.store, WriteCommand::CirculationSettings(command))
}

fn save(library: &Library, on: bool, row_version: i64) -> Result<(), CirculationSettingsRefusal> {
    match change(
        library,
        CirculationSettingsCommand::Save {
            choice: RETURN_BEFORE_EXPIRY,
            value: ChoiceValue::Boolean(on),
            row_version,
            reason: None,
        },
    ) {
        Ok(WriteOutput::CirculationSettings) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// A library lending for 21 days, whose patron's enrolment ends on 2026-12-31.
fn lending(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode, ItemStatus::default());
    }
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "21"),
        ("renewalperiod", "21"),
        ("renewalsallowed", "2"),
    ]);
    library
}

#[test]
fn every_choice_has_a_column_in_its_row_that_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let columns = |table: &str| -> Vec<String> {
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare("SELECT name FROM pragma_table_info(?1)")
            .unwrap();
        statement
            .query_map([table], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let (circulation, opac) = (
        columns("circulation_settings"),
        columns("opac_account_settings"),
    );
    let staff = columns("staff_settings");
    let technical = columns("technical_settings");
    for choice in ChoiceKey::ALL {
        let info = choice.info();
        let kept = match info.domain {
            ChoiceDomain::Circulation => &circulation,
            ChoiceDomain::Opac => &opac,
            ChoiceDomain::Catalog => panic!("the catalog has an enumeration of its own"),
            ChoiceDomain::Staff => &staff,
            ChoiceDomain::Technical => &technical,
        };
        assert!(kept.iter().any(|c| c == info.column), "{}", info.key);
    }
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(policy.return_before_expiry().source, Source::KohaDefault);
    // The column takes only what the choice's type allows.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    assert!(
        connection
            .execute(
                "UPDATE circulation_settings SET return_before_expiry = 2 WHERE id = 1",
                [],
            )
            .is_err()
    );
    assert!(
        connection
            .execute("INSERT INTO circulation_settings (id) VALUES (2)", [])
            .is_err()
    );
}

#[test]
fn return_before_expiry_saved_decides_the_next_checkout_and_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    // Koha's default: the loan runs its 21 days past the enrolment's end.
    let before = library
        .lend("0001", "2026-12-20T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(before.due.date(), date(2027, 1, 10));

    save(&library, true, 1).unwrap();
    let policy = library.store.circulation_policy().unwrap();
    assert!(policy.return_before_expiry().value);
    assert_eq!(
        policy.return_before_expiry().source,
        Source::Institution { row_version: 2 }
    );
    // The next checkout stops at the enrolment's end; the earlier loan keeps its date.
    let after = library
        .lend("0002", "2026-12-20T10:05:00-03:00", false)
        .unwrap();
    assert_eq!(after.due.date(), date(2026, 12, 31));
    assert_eq!(
        library.read::<String>("SELECT substr(due, 1, 10) FROM loans ORDER BY id LIMIT 1"),
        "2027-01-10"
    );
    // A renewal is a due date too (Koha: `AddRenewal` calls `CalcDateDue`).
    library
        .lend("0003", "2026-12-05T10:00:00-03:00", false)
        .unwrap();
    let renewed = library
        .renew("0003", "2026-12-21T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(renewed.due.date(), date(2026, 12, 31));
    // It never takes days from a loan that has more (renewal.md, item 5a).
    let shorter = library.renew("0001", "2026-12-21T10:00:00-03:00", false);
    assert!(
        matches!(
            shorter,
            Err(RenewRefusal::Refused(RenewalRefusal::NoMoreTime { .. }))
        ),
        "{shorter:?}"
    );
}

#[test]
fn a_save_on_an_old_version_is_refused_and_a_reset_brings_the_default_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    save(&library, true, 1).unwrap();
    // Someone else's screen still shows version 1.
    assert_eq!(
        save(&library, false, 1),
        Err(CirculationSettingsRefusal::Stale)
    );
    assert!(
        library
            .store
            .circulation_policy()
            .unwrap()
            .return_before_expiry()
            .value
    );
    let reset = change(
        &library,
        CirculationSettingsCommand::Reset {
            choice: RETURN_BEFORE_EXPIRY,
            row_version: 2,
            reason: None,
        },
    );
    assert!(
        matches!(reset, Ok(WriteOutput::CirculationSettings)),
        "{reset:?}"
    );
    let policy = library.store.circulation_policy().unwrap();
    assert!(!policy.return_before_expiry().value);
    assert_eq!(policy.return_before_expiry().source, Source::KohaDefault);
    let due = library
        .lend("0003", "2026-12-20T10:00:00-03:00", false)
        .unwrap()
        .due;
    assert_eq!(due.date(), date(2027, 1, 10));
}

#[test]
fn the_switch_saves_whatever_the_version_and_each_change_is_in_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    save(&library, false, 1).unwrap();
    let migrated = change(
        &library,
        CirculationSettingsCommand::MigrateKoha {
            values: vec![(RETURN_BEFORE_EXPIRY, ChoiceValue::Boolean(true))],
        },
    );
    assert!(
        matches!(migrated, Ok(WriteOutput::CirculationSettings)),
        "{migrated:?}"
    );
    assert_eq!(
        library
            .store
            .circulation_policy()
            .unwrap()
            .return_before_expiry()
            .source,
        Source::Institution { row_version: 3 }
    );
    let kinds: Vec<String> = {
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare(
                "SELECT a.kind FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                  WHERE e.entity_kind = ?1 AND e.entity_id = ?2 ORDER BY a.seq",
            )
            .unwrap();
        statement
            .query_map(
                rusqlite::params![AuditEntity::Settings.number(), CIRCULATION_SETTINGS],
                |row| row.get(0),
            )
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        kinds,
        [
            "circulation_settings.save",
            "circulation_settings.migrate_koha"
        ]
    );
}

/// The preview counts the open loans the other value would meet; the last change names
/// the value it replaced (policy-choices.md, items 19 and 20).
#[test]
fn the_preview_counts_open_loans_and_the_last_change_names_what_it_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let store = &library.store;
    let preview = |on| {
        store
            .impact(
                ChoiceKey::ReturnBeforeExpiry,
                ChoiceValue::Boolean(on),
                &previewed(),
            )
            .unwrap()
    };
    assert_eq!(
        preview(true),
        Some(Impact::LoansPastEnrolment {
            loans: 0,
            patrons: 0
        })
    );
    // Due 2027-01-10, after the enrolment's end on 2026-12-31.
    library
        .lend("0001", "2026-12-20T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(
        preview(true),
        Some(Impact::LoansPastEnrolment {
            loans: 1,
            patrons: 1
        })
    );
    save(&library, true, 1).unwrap();
    // Due on the enrolment's end, which turning the choice off would lengthen at renewal.
    library
        .lend("0002", "2026-12-20T10:05:00-03:00", false)
        .unwrap();
    assert_eq!(
        preview(false),
        Some(Impact::LoansAtEnrolmentEnd {
            loans: 1,
            patrons: 1
        })
    );
    // Reading the preview wrote nothing.
    assert_eq!(store.circulation_row().unwrap().row_version, 2);
    let in_force = store.policy_in_force().unwrap();
    assert!(in_force.return_before_expiry().value);

    let changes = store.changes().unwrap();
    assert_eq!(changes.len(), 1);
    let last = last_change(&changes, ChoiceKey::ReturnBeforeExpiry).unwrap();
    assert_eq!(
        (last.before, last.after),
        (None, Some(ChoiceValue::Boolean(true)))
    );
    assert!(last.at.is_some());
}

/// What the migrations save where Elzevir does not start as Koha is what the undo of a first
/// change goes back to, for every choice (policy-choices.md, item 20a).
#[test]
fn a_new_database_holds_what_the_undo_of_a_first_change_goes_back_to() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let policies = library.store.policies_in_force().unwrap();
    for choice in ChoiceKey::ALL {
        let resolved = in_force(&policies, choice);
        let saved = matches!(resolved.source, Source::Institution { .. }).then_some(resolved.value);
        assert_eq!(saved, installed(choice), "{}", choice.key());
    }
}

/// Each set choice keeps all of its values at once (policy-choices.md, item 20b).
#[test]
fn a_set_choice_keeps_every_value_it_declares() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for choice in ChoiceKey::ALL {
        let ChoiceType::OptionSet { values, .. } = choice.info().value else {
            continue;
        };
        let all = ChoiceValue::OptionSet(OptionSet::of(values.iter().copied()).unwrap());
        let values = vec![(Choice(choice), all.clone())];
        let saved = change(&library, CirculationSettingsCommand::MigrateKoha { values });
        assert!(saved.is_ok(), "{}: {saved:?}", choice.key());
        let policies = library.store.policies_in_force().unwrap();
        assert_eq!(in_force(&policies, choice).value, all, "{}", choice.key());
    }
}
