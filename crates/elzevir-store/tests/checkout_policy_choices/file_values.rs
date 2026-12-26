// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices that `elzevir.toml` sets too: the saved value wins, and the file's values are
//! brought together (docs/specs/operations/policy-choices.md, items 29 and 30).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsRefusal,
    CirculationSettingsStore, OptionName, in_file, last_change,
};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::patron::EnrolmentRenewalBase;
use elzevir_domain::policy::{CirculationFile, Source};
use elzevir_store::CommandFailed;

use super::change;
use crate::library_with;

/// A file that sets two choices of one group and one of another.
fn file() -> CirculationFile {
    CirculationFile {
        renewal_base: Some(RenewalBase::Now),
        automatic_renewal_notices: Some(false),
        enrolment_renewal_base: Some(EnrolmentRenewalBase::Expiry),
        ..CirculationFile::default()
    }
}

fn taking(values: Vec<(ChoiceKey, ChoiceValue)>, row_version: i64) -> CirculationSettingsCommand {
    CirculationSettingsCommand::TakeFile {
        values: values
            .into_iter()
            .map(|(choice, value)| (Choice(choice), value))
            .collect(),
        row_version,
    }
}

#[test]
fn the_files_values_are_brought_together_and_the_file_no_longer_decides() {
    let dir = tempfile::tempdir().unwrap();
    let library = library_with(&dir, file());
    let store = &library.store;
    let set: Vec<_> = ChoiceKey::ALL
        .into_iter()
        .filter_map(|choice| in_file(&store.file_policies(), choice).map(|value| (choice, value)))
        .collect();
    assert_eq!(
        set,
        [
            (
                ChoiceKey::EnrolmentRenewalBase,
                (
                    ChoiceValue::Option(OptionName("dateexpiry")),
                    "[circulation] enrolment_renewal_base"
                )
            ),
            (
                ChoiceKey::AutomaticRenewalNotices,
                (
                    ChoiceValue::Option(OptionName("never")),
                    "[circulation] automatic_renewal_notices"
                )
            ),
            (
                ChoiceKey::RenewalBase,
                (
                    ChoiceValue::Option(OptionName("now")),
                    "[circulation] renewal_base"
                )
            ),
        ]
    );

    let values: Vec<_> = set
        .iter()
        .filter(|(choice, _)| *choice != ChoiceKey::EnrolmentRenewalBase)
        .map(|(choice, (value, _))| (*choice, value.clone()))
        .collect();
    let taken = change(&library, taking(values.clone(), 1));
    assert!(
        matches!(taken, Ok(WriteOutput::CirculationSettings)),
        "{taken:?}"
    );
    let policy = store.circulation_policy().unwrap();
    assert_eq!(policy.renewal_base().value, RenewalBase::Now);
    assert!(matches!(
        policy.renewal_base().source,
        Source::Institution { .. }
    ));
    assert!(!policy.automatic_renewal_notices().value);
    // The other group keeps reading the file.
    assert_eq!(
        policy.enrolment_renewal_base().source,
        Source::File("[circulation] enrolment_renewal_base")
    );
    // The change is the last one of each choice, so undoing it empties the column.
    let last = last_change(&store.changes().unwrap(), ChoiceKey::RenewalBase).unwrap();
    assert_eq!(last.before, None);
    assert_eq!(last.after, Some(ChoiceValue::Option(OptionName("now"))));

    // The same screen again is stale, and nothing of it is written.
    assert_eq!(
        refused(change(&library, taking(values, 1))),
        CirculationSettingsRefusal::Stale
    );
}

fn refused(done: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CirculationSettingsRefusal {
    match done {
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn values_changed_with_two_permissions_or_for_money_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = library_with(&dir, file());
    let notices = (
        ChoiceKey::AutomaticRenewalNotices,
        ChoiceValue::Option(OptionName("never")),
    );
    let override_on = (ChoiceKey::AllowFineOverride, ChoiceValue::Boolean(true));
    assert_eq!(
        refused(change(
            &library,
            taking(vec![notices, override_on.clone()], 1)
        )),
        CirculationSettingsRefusal::OtherPermission(Choice(override_on.0))
    );
    // A choice about money or blocks asks for a reason, which the file does not give.
    assert_eq!(
        refused(change(&library, taking(vec![override_on.clone()], 1))),
        CirculationSettingsRefusal::ReasonRequired(Choice(override_on.0))
    );
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(
        policy.automatic_renewal_notices().source,
        Source::File("[circulation] automatic_renewal_notices")
    );
}
