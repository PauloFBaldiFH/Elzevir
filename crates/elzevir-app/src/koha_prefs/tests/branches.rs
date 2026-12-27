// SPDX-License-Identifier: GPL-3.0-or-later
//! The preferences of the branches of a network.

use super::{preferences, prefs_config};

/// Koha has two names for no branch, which are one here (branch-rules.md, item 10), and two
/// for the branch of the checkout (notices.md, item 6).
#[test]
fn a_branch_koha_names_twice_has_one_name() {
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
        (
            "OverdueNoticeFrom",
            "item-issuebranch",
            ChoiceKey::OverdueNoticeOf,
            "cron",
        ),
        (
            "OverdueNoticeFrom",
            "patron-homebranch",
            ChoiceKey::OverdueNoticeOf,
            "patron-homebranch",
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
