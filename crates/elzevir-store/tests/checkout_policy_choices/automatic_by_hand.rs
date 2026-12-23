// SPDX-License-Identifier: GPL-3.0-or-later
//! Marking one loan to renew itself at the desk (docs/specs/circulation/automatic-renewal.md,
//! item 1), and renewing such a loan by hand (docs/specs/circulation/renewal.md, item 2c).

use elzevir_data::RuleKind;

use super::hold_end::choose;
use super::*;

const LENT: &str = "2026-11-10T10:00:00-03:00";

/// Lends Item `0001` with the box "Renew automatically" ticked or not.
fn lend(library: &Library, automatic_renewal: bool) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: library.patron,
            barcode: "0001".to_owned(),
            desk: library.central,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal,
            at: format!("{LENT}[America/Sao_Paulo]").parse().unwrap(),
        })),
    )
    .unwrap();
}

#[test]
fn the_desk_marks_one_loan_only_where_the_library_lets_it() {
    // The choice, the box, the rule, and whether the loan is marked.
    for (allowed, asked, rule, marked) in [
        (true, false, "", 0),
        (true, true, "", 1),
        (false, true, "", 0),
        (true, false, "1", 1),
        (false, false, "1", 1),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        library.rules(&[("auto_renew", rule)]);
        choose(
            &library,
            ChoiceKey::StaffSetAutomaticRenewal,
            ChoiceValue::Boolean(allowed),
        );
        lend(&library, asked);
        assert_eq!(
            library.read::<i64>("SELECT auto_renew FROM loans"),
            marked,
            "{allowed} {asked} {rule}"
        );
    }
}

/// Five days after the checkout the rule ends the automatic renewals: the loan marked is
/// refused by hand too, the other is not, and the desk goes past it.
#[test]
fn a_loan_that_renews_itself_is_refused_by_hand_when_its_time_ended() {
    for marked in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        library.rules(&[("renewalsallowed", "5"), ("no_auto_renewal_after", "5")]);
        lend(&library, marked);
        library
            .renew("0001", "2026-11-14T10:00:00-03:00", false)
            .unwrap();
        let late = library.renew("0001", "2026-11-15T10:00:00-03:00", false);
        if marked {
            let Err(RenewRefusal::Refused(RenewalRefusal::AutomaticTooLate { rule })) = late else {
                panic!("{late:?}");
            };
            assert_eq!(
                (rule.kind, rule.value.as_str()),
                (RuleKind::NoAutoRenewalAfter, "5")
            );
            library
                .renew("0001", "2026-11-15T10:00:00-03:00", true)
                .unwrap();
        } else {
            late.unwrap();
        }
    }
}
