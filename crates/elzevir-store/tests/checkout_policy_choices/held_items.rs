// SPDX-License-Identifier: GPL-3.0-or-later
//! Lending an Item held for another patron (evolution roadmap item W2-28;
//! docs/specs/circulation/desk-exceptions.md, item 36).

use super::debt::save_money;
use super::*;

const AT: &str = "2026-11-20T12:00:00-03:00";

/// Neither the confirmation nor an exception lends it; the holder still takes their own.
#[test]
fn an_item_held_for_another_is_not_lent_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let (library, bia, first, _) = two_holds(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    library
        .set_aside(
            first.hold,
            "0001",
            (library.annex, "2026-11-20T11:00:00-03:00"),
        )
        .unwrap();
    save_money(
        &library,
        Choice(ChoiceKey::AllowHeldItemCheckout),
        ChoiceValue::Boolean(false),
        Some("board decision"),
    )
    .unwrap();
    for (barcode, held) in [("0001", HeldFor::Waiting), ("0002", HeldFor::Reserved)] {
        for confirmed in [false, true] {
            let Err(CheckoutRefusal::Impossible(reasons)) = library.lend(barcode, AT, confirmed)
            else {
                panic!("{barcode} was lent");
            };
            assert!(
                matches!(
                    reasons[..],
                    [Impossible::Held {
                        held: found,
                        origin: Source::Institution { .. }
                    }] if found == held
                ),
                "{reasons:?}"
            );
        }
    }
    library.lend_to(bia, "0001", AT, false).unwrap();
}
