// SPDX-License-Identifier: GPL-3.0-or-later
//! The preferences of the branches of a network.

use super::{preferences, prefs_config};

/// Koha has two names for no branch, which are one here (branch-rules.md, item 10).
#[test]
fn a_renewal_counted_for_no_branch_has_one_name() {
    use crate::circulation_settings::{Choice, ChoiceKey, ChoiceValue, OptionName};
    for (name, koha, choice, value) in [
        (
            "OpacRenewalBranch",
            "none",
            ChoiceKey::OpacRenewalsFor,
            "opacrenew",
        ),
        (
            "OpacRenewalBranch",
            "opacrenew",
            ChoiceKey::OpacRenewalsFor,
            "opacrenew",
        ),
        (
            "RESTAPIRenewalBranch",
            "none",
            ChoiceKey::ApiRenewalsFor,
            "apirenew",
        ),
        (
            "RESTAPIRenewalBranch",
            "itemhomebranch",
            ChoiceKey::ApiRenewalsFor,
            "itemhomebranch",
        ),
    ] {
        let config = prefs_config(&preferences(&[(name, koha)]));
        let brought = ChoiceValue::Option(OptionName(value));
        assert_eq!(
            config.report.policy_choices,
            [(Choice(choice), brought)],
            "{name} {koha}"
        );
    }
}
