// SPDX-License-Identifier: GPL-3.0-or-later
//! The debt limits for checkouts (Koha: `noissuescharge`) and renewals (Koha:
//! `FineNoRenewals`) of the group "Debt and fines" (evolution roadmap item W1-8b;
//! docs/specs/operations/policy-choices.md, item 24): saved with a reason, deciding the
//! next checkout and renewal with the saved limit as the refusal's source, with their
//! previews.

use elzevir_app::circulation_settings::MoneyLimit;
use elzevir_domain::checkout::Passed;

use super::debt::{limit, owing, save_money};
use super::*;

const CHECKOUT_LIMIT: Choice = Choice(ChoiceKey::CheckoutDebtLimit);
const RENEWAL_LIMIT: Choice = Choice(ChoiceKey::RenewalDebtLimit);

/// The checkout refusal for a debt of 6.00 under the policy in force now.
fn over_the_limit(library: &Library) -> Result<CheckedOut, CheckoutRefusal> {
    let debt = library.store.circulation_policy().unwrap().debt();
    Err(CheckoutRefusal::Impossible(vec![Impossible::Debt(
        Owed::against(Money(600), &debt, None),
    )]))
}

/// The limit saved decides the next checkout: at the limit it asks to confirm (any debt
/// does, `AllFinesNeedOverride`), one cent below it the checkout is impossible, and a
/// limit of zero stops any debt, each refusal naming the saved row as its source.
#[test]
fn the_checkout_debt_limit_saved_decides_the_next_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    library.item("0003", ItemStatus::default());
    let at = "2026-11-11T10:00:00-03:00";
    // Koha's 5.00: 6.00 is over it.
    assert_eq!(library.lend("0001", at, true), over_the_limit(&library));
    let store = &library.store;
    assert_eq!(
        store
            .impact(
                ChoiceKey::CheckoutDebtLimit,
                ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
                &previewed()
            )
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 1, after: 0 })
    );
    assert_eq!(
        store
            .impact(ChoiceKey::CheckoutDebtLimit, limit(600), &previewed())
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 1, after: 0 })
    );
    assert_eq!(
        save_money(&library, CHECKOUT_LIMIT, limit(600), None),
        Err(CirculationSettingsRefusal::ReasonRequired(CHECKOUT_LIMIT))
    );

    save_money(&library, CHECKOUT_LIMIT, limit(600), Some("board decision")).unwrap();
    assert_eq!(
        store.circulation_policy().unwrap().debt().limit.source,
        Source::Institution { row_version: 2 }
    );
    library.lend("0001", at, true).unwrap();

    save_money(&library, CHECKOUT_LIMIT, limit(599), Some("one cent less")).unwrap();
    assert_eq!(
        library.lend("0003", at, true),
        Err(CheckoutRefusal::Impossible(vec![Impossible::Debt(Owed {
            owed: Money(600),
            passed: Passed::Library {
                limit: Money(599),
                origin: Source::Institution { row_version: 3 },
            },
        })]))
    );

    // A limit of zero is a limit: any debt stops the checkout (Koha's `0.00`).
    save_money(&library, CHECKOUT_LIMIT, limit(0), Some("no debt at all")).unwrap();
    assert_eq!(library.lend("0003", at, true), over_the_limit(&library));
    // No limit: the debt only asks to confirm.
    save_money(
        &library,
        CHECKOUT_LIMIT,
        ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
        Some("open borrowing"),
    )
    .unwrap();
    library.lend("0003", at, true).unwrap();
}

/// The limit saved decides the next renewal, the balance at the limit renews, above it
/// the renewal is refused naming the saved limit, and "No limit" renews whatever the
/// balance.
#[test]
fn the_renewal_debt_limit_saved_decides_the_next_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    library.rules(&[
        ("reservesallowed", ""),
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "3.00"),
        ("chargeperiod", "1"),
        ("renewalsallowed", "5"),
        ("renewalperiod", "14"),
    ]);
    library
        .lend("0001", "2026-11-11T10:00:00-03:00", true)
        .unwrap_err();
    save_money(
        &library,
        Choice(ChoiceKey::CheckoutDebtLimit),
        ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
        Some("lend to test renewals"),
    )
    .unwrap();
    library
        .lend("0001", "2026-11-11T10:00:00-03:00", true)
        .unwrap();
    let store = &library.store;
    assert_eq!(
        store
            .impact(ChoiceKey::RenewalDebtLimit, limit(599), &previewed())
            .unwrap(),
        Some(Impact::PatronsOverLimit { now: 0, after: 1 })
    );

    save_money(&library, RENEWAL_LIMIT, limit(599), Some("tighter")).unwrap();
    let row_version = store.circulation_row().unwrap().row_version;
    assert_eq!(
        library.renew("0001", "2026-11-12T10:00:00-03:00", false),
        Err(RenewRefusal::Refused(RenewalRefusal::TooMuchOwing {
            owed: Money(600),
            limit: Money(599),
            origin: Source::Institution { row_version },
        }))
    );
    save_money(&library, RENEWAL_LIMIT, limit(600), Some("at the debt")).unwrap();
    assert_eq!(
        library
            .renew("0001", "2026-11-12T10:00:00-03:00", false)
            .unwrap()
            .renewals,
        1
    );
    save_money(&library, RENEWAL_LIMIT, limit(0), Some("no debt at all")).unwrap();
    assert!(matches!(
        library.renew("0001", "2026-11-12T10:05:00-03:00", false),
        Err(RenewRefusal::Refused(RenewalRefusal::TooMuchOwing { .. }))
    ));
    save_money(
        &library,
        RENEWAL_LIMIT,
        ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
        Some("open"),
    )
    .unwrap();
    assert_eq!(
        library
            .renew("0001", "2026-11-12T10:05:00-03:00", false)
            .unwrap()
            .renewals,
        2
    );
    let last = last_change(&store.changes().unwrap(), ChoiceKey::RenewalDebtLimit).unwrap();
    assert_eq!(
        (last.before, last.reason.as_deref()),
        (Some(limit(0)), Some("open"))
    );
}
