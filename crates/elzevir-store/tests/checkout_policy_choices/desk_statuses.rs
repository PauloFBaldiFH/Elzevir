// SPDX-License-Identifier: GPL-3.0-or-later
//! The "not for loan" status an Item gets when it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2a).

use elzevir_app::desk_statuses::{
    DeskMoment, DeskStatusChange, DeskStatusRefusal, DeskStatusRule, StatusMove,
};
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::koha_migration::{KohaDeskStatus, KohaLossCharge, KohaRulesBatch};
use elzevir_app::loss_charges::LossCharge;
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_domain::catalog::PolicyId;

use super::*;

const ON_ORDER: i64 = -1;

pub(super) fn set(library: &Library, change: DeskStatusChange) -> Result<(), CirculationRefusal> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeDeskStatus(change)),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::DeskStatusChanged)) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

const fn rule(moment: DeskMoment, from: i64, to: Option<i64>) -> DeskStatusRule {
    DeskStatusRule {
        moment,
        policy: None,
        from,
        to,
    }
}

fn status_of(library: &Library, barcode: &str) -> i64 {
    library.read(&format!(
        "SELECT not_for_loan FROM items WHERE barcode = '{barcode}'"
    ))
}

pub(super) fn with_status(not_for_loan: i64) -> ItemStatus {
    ItemStatus {
        not_for_loan,
        ..ItemStatus::default()
    }
}

/// The Item is free before the hold is looked for, a rule that only tells keeps the
/// status, and a check-in that is refused changes nothing.
#[test]
fn a_returned_item_gets_its_status_before_its_hold_is_looked_for() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("reservesallowed", "5"), ("holds_per_record", "5")]);
    library.item("0001", with_status(1));
    library.item("0002", with_status(2));
    library.item(
        "0003",
        ItemStatus {
            withdrawn: 1,
            ..with_status(1)
        },
    );
    library.item("0004", ItemStatus::default());
    library
        .hold(library.patron, "0004", HoldLevel::Record, library.central)
        .unwrap();
    let back =
        |barcode: &str| library.give_back(barcode, library.central, "2026-11-20T10:00:00-03:00");
    let kept = back("0001").unwrap();
    assert_eq!((kept.status, kept.hold.is_some()), (None, false));
    for rule in [
        rule(DeskMoment::CheckIn, 1, Some(0)),
        rule(DeskMoment::CheckIn, 2, None),
    ] {
        set(&library, DeskStatusChange::Set(rule)).unwrap();
    }
    let freed = back("0001").unwrap();
    assert_eq!(
        freed.status,
        Some(StatusMove {
            from: 1,
            to: Some(0)
        })
    );
    assert!(freed.hold.is_some());
    assert_eq!(status_of(&library, "0001"), 0);
    let told = back("0002").unwrap();
    assert_eq!(told.status, Some(StatusMove { from: 2, to: None }));
    assert_eq!(status_of(&library, "0002"), 2);
    assert_eq!(back("0003").unwrap_err(), CheckinRefusal::Withdrawn);
    assert_eq!(status_of(&library, "0003"), 1);
}

/// A loan changes the status by the rules for loans, once it is made.
#[test]
fn a_lent_item_gets_its_status() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("maxissueqty", "9"), ("issuelength", "7")]);
    library.item("0001", ItemStatus::default());
    for change in [
        rule(DeskMoment::CheckIn, 0, Some(3)),
        rule(DeskMoment::CheckOut, 0, Some(2)),
        rule(DeskMoment::CheckOut, 1, Some(2)),
    ] {
        set(&library, DeskStatusChange::Set(change)).unwrap();
    }
    let at = "2026-11-19T10:00:00-03:00";
    library.item("0002", with_status(1));
    assert!(library.lend("0002", at, false).is_err());
    assert_eq!(status_of(&library, "0002"), 1);
    library.lend("0001", at, false).unwrap();
    assert_eq!(status_of(&library, "0001"), 2);
}

/// A rule takes the place of the one for the same status, is taken out, and is refused
/// with nothing written when it makes no sense.
#[test]
fn a_rule_is_replaced_taken_out_and_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let check_in = |from, to| rule(DeskMoment::CheckIn, from, to);
    set(&library, DeskStatusChange::Set(check_in(1, Some(0)))).unwrap();
    set(&library, DeskStatusChange::Set(check_in(1, None))).unwrap();
    assert_eq!(library.store.desk_statuses().unwrap(), [check_in(1, None)]);
    for (refused, why) in [
        (check_in(1, Some(1)), DeskStatusRefusal::SameStatus.into()),
        (check_in(100, None), DeskStatusRefusal::BadNumber.into()),
        (
            rule(DeskMoment::CheckOut, 1, None),
            DeskStatusRefusal::CheckoutOnlyTells.into(),
        ),
        (
            DeskStatusRule {
                policy: Some(PolicyId(999)),
                ..check_in(2, None)
            },
            CirculationRefusal::UnknownPolicy,
        ),
    ] {
        assert_eq!(set(&library, DeskStatusChange::Set(refused)), Err(why));
    }
    assert_eq!(library.store.desk_statuses().unwrap(), [check_in(1, None)]);
    let remove = DeskStatusChange::Remove {
        moment: DeskMoment::CheckIn,
        policy: None,
        from: 1,
    };
    set(&library, remove).unwrap();
    assert_eq!(library.store.desk_statuses().unwrap(), []);
}

/// The switch from Koha gives each policy what its item type says, and counts the types
/// that are no policy here.
#[test]
fn the_switch_brings_the_rules_of_the_item_types() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    let status = |item_type: Option<&str>| KohaDeskStatus {
        item_type: item_type.map(str::to_owned),
        rule: rule(DeskMoment::CheckIn, ON_ORDER, Some(0)),
    };
    let loss = |item_type: &str| KohaLossCharge {
        item_type: item_type.to_owned(),
        charge: LossCharge {
            default_price: Some(Money(4500)),
            fee_note: None,
        },
    };
    let batch = KohaRulesBatch {
        desk_statuses: vec![status(None), status(Some("P1")), status(Some("GONE"))],
        loss_charges: vec![loss("P1"), loss("GONE")],
        ..KohaRulesBatch::default()
    };
    let Ok(WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(done))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::MigrateKohaRules(Box::new(batch))),
    ) else {
        panic!("the rules were not migrated");
    };
    assert_eq!((done.desk_statuses, done.desk_statuses_unknown), (2, 1));
    assert_eq!(done.loss_charges, 1);
    let policy: i64 = library.read("SELECT policy_id FROM items WHERE barcode = '0001'");
    let kept = library.store.desk_statuses().unwrap();
    assert_eq!(
        kept.iter().map(|rule| rule.policy).collect::<Vec<_>>(),
        [None, Some(PolicyId(policy))]
    );
    assert_eq!(
        library.read::<i64>("SELECT default_price_cents FROM policy_loss_charges"),
        4500
    );
}
