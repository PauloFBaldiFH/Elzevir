// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desk reads, and may say, of an Item that nothing says the worth of
//! (docs/specs/circulation/lost-items.md, item 4b).

use elzevir_app::item_status::{ItemStatusDesk, NotCharged};
use elzevir_app::loss_charges::{LossCharge, LossChargeChange};
use elzevir_domain::catalog::PolicyId;

use super::*;

const LENT: &str = "2026-11-19T10:00:00-03:00";
const LOST: &str = "2026-11-21T10:00:00-03:00";
const BOUGHT: Option<Money> = Some(Money(4500));

/// A library with the Item 0001 on loan, which cost `price` and has `replacement_price`.
fn on_loan(
    dir: &tempfile::TempDir,
    price: Option<Money>,
    replacement_price: Option<Money>,
) -> Library {
    let library = library(dir);
    library.rules(&[("maxissueqty", "9"), ("issuelength", "7")]);
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance: library.instance,
            item: ItemData {
                barcode: Some("0001".to_owned()),
                price,
                replacement_price,
                ..ItemData::new("B1", "P1")
            },
        }))),
    )
    .unwrap();
    library.lend("0001", LENT, false).unwrap();
    library
}

fn default_price(library: &Library, price: Money) {
    let policy = PolicyId(library.read("SELECT policy_id FROM items WHERE barcode = '0001'"));
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetLossCharge(LossChargeChange {
            policy,
            charge: LossCharge {
                default_price: Some(price),
                fee_note: None,
            },
        })),
    )
    .unwrap();
}

/// The Item marked lost, with what the desk says it is worth.
fn lose_worth(
    library: &Library,
    price: Option<Money>,
) -> Result<ItemStatusChanged, ItemStatusRefusal> {
    let item: i64 = library.read("SELECT id FROM items WHERE barcode = '0001'");
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetItemStatus(ItemStatusChange {
            desk: None,
            item: ItemId(item),
            kind: StatusKind::Lost,
            from: 0,
            to: 1,
            price,
            at: format!("{LOST}[America/Sao_Paulo]").parse().unwrap(),
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::ItemStatusChanged(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::ItemStatus(refusal),
        ))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// What the desk reads before it marks the Item lost.
fn before(library: &Library) -> Option<NotCharged> {
    let found = library.store.item_at_the_desk("0001").unwrap().unwrap();
    found.not_charged
}

/// N-1 of the operation audit: the loan ended, nothing was charged and nobody was told.
#[test]
fn an_item_with_only_what_it_cost_says_so_and_charges_nothing_by_itself() {
    for price in [BOUGHT, None, Some(Money(0))] {
        let dir = tempfile::tempdir().unwrap();
        let library = on_loan(&dir, price, None);
        let why = Some(NotCharged::NoPrice {
            bought_for: price.filter(|price| price.0 > 0),
        });
        assert_eq!(before(&library), why);
        let done = lose_worth(&library, None).unwrap();
        assert_eq!(
            done,
            ItemStatusChanged {
                not_charged: why,
                loan_ended: true,
                ..ItemStatusChanged::default()
            }
        );
        assert_eq!(library.read::<i64>("SELECT count(*) FROM account_lines"), 0);
        // On the shelf again there is nobody to charge, and nothing to say.
        assert_eq!(before(&library), None);
    }
}

#[test]
fn what_the_desk_says_is_charged_and_given_back_when_the_item_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let library = on_loan(&dir, BOUGHT, None);
    for nothing in [Money(0), Money(-100)] {
        assert_eq!(
            lose_worth(&library, Some(nothing)),
            Err(ItemStatusRefusal::BadPrice)
        );
    }
    let done = lose_worth(&library, Some(Money(5000))).unwrap();
    assert_eq!(done.charged, [(DebitType::Lost, Money(5000))]);
    assert_eq!(done.not_charged, None);
    // It is said of this loss: the Item still has no replacement price.
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM items WHERE replacement_price_cents IS NOT NULL"),
        0
    );
    library
        .give_back("0001", library.central, "2026-11-25T10:00:00-03:00")
        .unwrap();
    assert_eq!(
        item_lines(&library, "0001"),
        "LOST FOUND 5000 0, LOST_FOUND - -5000 0"
    );
}

#[test]
fn a_price_the_library_already_has_comes_before_what_the_desk_says() {
    for (own, of_policy, charged) in [
        (Some(Money(3000)), None, Money(3000)),
        (Some(Money(3000)), Some(Money(2000)), Money(3000)),
        (None, Some(Money(2000)), Money(2000)),
        (Some(Money(0)), Some(Money(2000)), Money(2000)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = on_loan(&dir, BOUGHT, own);
        if let Some(price) = of_policy {
            default_price(&library, price);
        }
        assert_eq!(before(&library), None);
        let done = lose_worth(&library, Some(Money(9900))).unwrap();
        assert_eq!(done.charged, [(DebitType::Lost, charged)]);
        assert_eq!(done.not_charged, None);
    }
}

#[test]
fn a_library_that_charges_no_loss_says_that_it_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = on_loan(&dir, BOUGHT, Some(Money(3000)));
    change(
        &library,
        CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ChargeLostItems),
            value: ChoiceValue::Boolean(false),
            row_version: library
                .store
                .rows()
                .unwrap()
                .version(ChoiceKey::ChargeLostItems),
            reason: Some("Decisão da direção".to_owned()),
        },
    )
    .unwrap();
    assert_eq!(before(&library), Some(NotCharged::ByChoice));
    let done = lose_worth(&library, Some(Money(9900))).unwrap();
    assert_eq!(done.charged, []);
    assert_eq!(done.not_charged, Some(NotCharged::ByChoice));
}
