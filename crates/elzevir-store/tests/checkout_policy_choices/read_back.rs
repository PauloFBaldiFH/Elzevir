// SPDX-License-Identifier: GPL-3.0-or-later
//! Every choice of the registry, saved, is the one read back, and no other choice changes
//! with it (docs/specs/operations/policy-choices.md, items 12 to 16). The rows are read by
//! the position of their columns, so a column read out of place fails here.

use elzevir_app::circulation_settings::{MoneyLimit, OptionSet, in_force, text_value};
use elzevir_data::policy_choice::ChoiceType;

use super::*;

/// Values `choice` takes, none of them Koha's default.
fn values(choice: ChoiceKey) -> Vec<ChoiceValue> {
    match choice.info().value {
        ChoiceType::Boolean { koha_default } => vec![ChoiceValue::Boolean(!koha_default)],
        ChoiceType::MoneyLimit { .. } => {
            vec![ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(1_234)))]
        }
        ChoiceType::Options {
            values,
            koha_default,
        } => values
            .iter()
            .filter(|value| **value != koha_default)
            .map(|value| ChoiceValue::Option(OptionName(value)))
            .collect(),
        ChoiceType::WholeNumber { koha_default } => [7, 30, 1, 60]
            .into_iter()
            .filter(|number| *number != koha_default)
            .map(ChoiceValue::WholeNumber)
            .collect(),
        ChoiceType::OptionSet {
            values,
            koha_default,
        } => values
            .iter()
            .map(|value| [*value])
            .filter(|set| set[..] != *koha_default)
            .filter_map(|set| OptionSet::of(set).map(ChoiceValue::OptionSet))
            .collect(),
        ChoiceType::Text { format, .. } => [
            "10.0.0.1",
            "library@example.org",
            "Shelf 1",
            "505",
            "https://example.org/{TERM}",
        ]
        .into_iter()
        .filter_map(|text| text_value(format, text).map(ChoiceValue::Text))
        .collect(),
    }
}

#[test]
fn every_choice_saved_is_read_back_and_changes_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let read = || {
        let policies = library.store.policies_in_force().unwrap();
        ChoiceKey::ALL.map(|choice| in_force(&policies, choice).value)
    };
    let mut before = read();
    for (index, choice) in ChoiceKey::ALL.into_iter().enumerate() {
        let saved = values(choice).into_iter().find(|value| {
            change(
                &library,
                CirculationSettingsCommand::MigrateKoha {
                    values: vec![(Choice(choice), value.clone())],
                },
            )
            .is_ok()
        });
        let key = choice.key();
        before[index] = saved.unwrap_or_else(|| panic!("{key} takes no value"));
        let after = read();
        for (other, (is, was)) in ChoiceKey::ALL.iter().zip(after.iter().zip(&before)) {
            assert_eq!(is, was, "{} after {key} was saved", other.key());
        }
    }
}
