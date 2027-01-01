// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron rows of the block matrix (evolution roadmap item W2-28;
//! docs/specs/circulation/desk-exceptions.md, items 28 and 29): an overdue loan at checkout
//! under each value of `OverduesBlockCirc`, and a suspended patron at renewal under each
//! value of `RestrictionBlockRenewing`.

use elzevir_app::circulation_settings::OptionName;
use elzevir_app::restrictions::{RestrictPatron, StaffRestrictionCommand};
use elzevir_domain::checkout::OverdueLoans;

use super::debt::save_money;
use super::overdue_renewals::late;
use super::*;

const AT: &str = "2026-11-12T10:00:00-03:00";

fn choose(library: &Library, key: ChoiceKey, value: ChoiceValue) {
    save_money(library, Choice(key), value, Some("matrix test")).unwrap();
}

fn suspend_by_staff(library: &Library) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::StaffRestriction(
            StaffRestrictionCommand::Place(RestrictPatron {
                patron: library.patron,
                kind: None,
                reason: "Aguarda a devolução de um volume".to_owned(),
                patron_text: None,
                until: None,
                at: format!("{AT}[America/Sao_Paulo]").parse().unwrap(),
                send: None,
            }),
        )),
    )
    .unwrap();
}

#[test]
fn an_overdue_loan_stops_the_next_checkout_as_the_library_chose() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    for barcode in ["0003", "0004"] {
        library.item(barcode, ItemStatus::default());
    }
    let overdues = |value| {
        choose(
            &library,
            ChoiceKey::OverduesBlockCheckout,
            ChoiceValue::Option(OptionName(value)),
        );
    };
    overdues("block");
    let refused = library.lend("0003", AT, true);
    assert!(
        matches!(
            refused.as_ref().unwrap_err(),
            CheckoutRefusal::Impossible(reasons) if matches!(
                reasons.as_slice(),
                [Impossible::Overdue(OverdueLoans {
                    count: 1,
                    origin: Source::Institution { .. }
                })]
            )
        ),
        "{refused:?}"
    );
    overdues("confirmation");
    let asked = library.lend("0003", AT, false);
    assert!(
        matches!(
            asked.as_ref().unwrap_err(),
            CheckoutRefusal::NeedsConfirmation(reasons)
                if matches!(reasons.as_slice(), [Confirm::Overdue(_)])
        ),
        "{asked:?}"
    );
    library.lend("0003", AT, true).unwrap();
    overdues("noblock");
    library.lend("0004", AT, false).unwrap();
}

#[test]
fn a_suspended_patron_renews_only_where_the_library_lets_them() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    suspend_by_staff(&library);
    let blocks = |on| {
        choose(
            &library,
            ChoiceKey::RestrictionBlocksRenewing,
            ChoiceValue::Boolean(on),
        );
    };
    blocks(true);
    assert!(matches!(
        library.renew("0002", AT, false),
        Err(RenewRefusal::Refused(RenewalRefusal::Restricted {
            origin: Source::Institution { .. }
        }))
    ));
    blocks(false);
    library.renew("0002", AT, false).unwrap();
}
