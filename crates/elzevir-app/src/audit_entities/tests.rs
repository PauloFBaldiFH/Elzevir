// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Zoned;

use super::*;
use crate::circulation_rules::RuleChange;
use crate::desk_exceptions::DeskException;
use crate::loans::{CheckedOut, CheckoutRequest, LoanId};
use crate::patron_lists::{PatronListChange, PatronListCommand};
use crate::undo_checkout::{BeforeCheckout, CheckoutUndone, FilledHold, UndoCheckout};

fn now() -> Zoned {
    "2026-12-20T10:00:00[UTC]".parse().unwrap()
}

fn id(entity: AuditEntity, id: i64) -> Touch {
    Touch {
        entity,
        key: EntityKey::Id(id),
    }
}

/// The declarations name every variant: no arm catches the variants it does not name, so a
/// new command kind fails to compile until it declares. This guards the rule against a
/// later edit that adds one, besides the module's `deny` of the lint.
#[test]
fn every_command_kind_declares_by_name() {
    for (file, source) in [
        ("mod.rs", include_str!("mod.rs")),
        ("families.rs", include_str!("families.rs")),
    ] {
        let code: String = source
            .lines()
            .take_while(|line| !line.starts_with("#[cfg(test)]"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!code.contains("_ =>"), "{file} has a catch-all arm");
    }
    assert!(include_str!("mod.rs").contains("#![deny(clippy::wildcard_enum_match_arm)]"));
}

#[test]
fn entity_numbers_are_distinct_and_keep_the_catalog_ones() {
    let mut numbers: Vec<i64> = AuditEntity::ALL.iter().map(|e| e.number()).collect();
    let count = numbers.len();
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), count);
    assert_eq!(numbers, (1..=47).collect::<Vec<_>>());
    assert_eq!(AuditEntity::of_catalog(EntityKind::Hub).number(), 1);
    assert_eq!(AuditEntity::of_catalog(EntityKind::Work).number(), 2);
    assert_eq!(AuditEntity::of_catalog(EntityKind::Instance).number(), 3);
    assert_eq!(AuditEntity::of_catalog(EntityKind::Item).number(), 4);
}

#[test]
fn a_checkout_is_in_the_patron_and_the_item_history() {
    let command = WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron: PatronId(5),
        barcode: "0042".to_owned(),
        desk: BranchId(1),
        on_site: false,
        confirmed: false,
        exception: None,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: None,
        automatic_renewal: false,
        at: now(),
    }));
    let output = WriteOutput::Circulation(CirculationOutput::CheckedOut(CheckedOut {
        loan: LoanId(9),
        barcode: "0001".to_owned(),
        due: now(),
        alerts: Vec::new(),
        before: before(Some(7)),
        returned_from: None,
        hold_fee: None,
        rental: elzevir_domain::rental_fee::RentalFees::default(),
    }));
    assert_eq!(
        touched(&command, &output),
        Touched::Entities(vec![
            Touch {
                entity: AuditEntity::Item,
                key: EntityKey::Barcode("0042".to_owned()),
            },
            id(AuditEntity::Patron, 5),
            id(AuditEntity::Hold, 7),
        ])
    );
}

/// Whoever had the Item, when the checkout returned it first, has it in their History too.
#[test]
fn a_checkout_that_returns_the_item_first_is_in_the_history_of_who_had_it() {
    let command = WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron: PatronId(5),
        barcode: "0042".to_owned(),
        desk: BranchId(1),
        on_site: false,
        confirmed: true,
        exception: None,
        keep_loan_period: false,
        chosen_due: None,
        at: now(),
        automatic_renewal: false,
        later_in_list: false,
    }));
    let output = WriteOutput::Circulation(CirculationOutput::CheckedOut(CheckedOut {
        loan: LoanId(9),
        barcode: "0001".to_owned(),
        due: now(),
        alerts: Vec::new(),
        before: before(None),
        returned_from: Some(PatronId(7)),
        hold_fee: None,
        rental: elzevir_domain::rental_fee::RentalFees::default(),
    }));
    let Touched::Entities(touched) = touched(&command, &output) else {
        panic!("a checkout touches entities");
    };
    for patron in [5, 7] {
        assert!(touched.contains(&id(AuditEntity::Patron, patron)));
    }
}

/// A checkout that found the Item at home and filled the patron's hold `hold`.
fn before(hold: Option<i64>) -> BeforeCheckout {
    BeforeCheckout {
        holding_branch: BranchId(1),
        lost: 0,
        lost_on: None,
        put_back: None,
        transfer: None,
        loss: None,
        on_site: None,
        settled: false,
        last_issued_on: None,
        stood: crate::undo_checkout::Stood::default(),
        hold: hold.map(|id| {
            Box::new(FilledHold {
                id: HoldId(id),
                ended: 1,
                instance: 2,
                item: None,
                volume: None,
                pickup: BranchId(1),
                priority: 1,
                placed_on: "2026-12-19".to_owned(),
                created_at: now().to_string(),
                item_level: false,
                found: None,
                waiting_since: None,
                expires_on: None,
                suspended: false,
                suspended_until: None,
                channel: Some(1),
                starts_on: None,
                wanted_until: None,
                note: None,
                passed_on: None,
                branch_desk: None,
                recall: None,
                request: None,
            })
        }),
    }
}

/// The undone checkout is in the same three histories, by the hold that is back.
#[test]
fn undoing_a_checkout_is_in_the_patron_the_item_and_the_hold_history() {
    let command =
        WriteCommand::Circulation(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron: PatronId(5),
            desk: BranchId(1),
            barcode: "0042".to_owned(),
            loan: LoanId(9),
            before: before(Some(7)),
            reason: DeskException {
                reason: None,
                note: "Livro errado".to_owned(),
                authorized_by: None,
            },
            at: now(),
        })));
    let output = WriteOutput::Circulation(CirculationOutput::CheckoutUndone(CheckoutUndone {
        hold: Some(HoldId(8)),
        aside_again: None,
        on_site_again: false,
    }));
    assert_eq!(
        touched(&command, &output),
        Touched::Entities(vec![
            Touch {
                entity: AuditEntity::Item,
                key: EntityKey::Barcode("0042".to_owned()),
            },
            id(AuditEntity::Patron, 5),
            id(AuditEntity::Hold, 8),
        ])
    );
}

#[test]
fn opening_a_patron_record_is_in_its_history() {
    let command = WriteCommand::Patrons(PatronCommand::View(PatronId(3)));
    let output = WriteOutput::Patrons(PatronOutput::Viewed(PatronId(3)));
    assert_eq!(
        touched(&command, &output),
        Touched::Entities(vec![id(AuditEntity::Patron, 3)])
    );
}

#[test]
fn a_rule_change_is_in_the_rules_and_its_scope() {
    let command = WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
        scope: RuleScopeKey {
            branch: Some(BranchId(2)),
            category: None,
            policy: Some(PolicyId(4)),
        },
        values: vec![("issuelength".to_owned(), Some("14".to_owned()))],
    }));
    let output = WriteOutput::Circulation(CirculationOutput::RulesSet {
        stored: 1,
        removed: 0,
    });
    assert_eq!(
        touched(&command, &output),
        Touched::Entities(vec![
            id(AuditEntity::Branch, 2),
            id(AuditEntity::CirculationPolicy, 4),
            id(AuditEntity::CirculationRules, RULES),
        ])
    );
    let category = WriteCommand::Circulation(CirculationCommand::SetDueNotices {
        category: PatronCategoryId(6),
        notices: elzevir_domain::due_notice::DueNotices::default(),
        read: None,
    });
    assert_eq!(
        touched(
            &category,
            &WriteOutput::Circulation(CirculationOutput::DueNoticesSet)
        ),
        Touched::Entities(vec![id(AuditEntity::PatronCategory, 6)])
    );
}

#[test]
fn a_periodic_run_and_a_patron_list_declare_why_they_touch_nothing() {
    let run = WriteCommand::Circulation(CirculationCommand::ExpireHolds { at: now() });
    let output = WriteOutput::Circulation(CirculationOutput::HoldsExpired {
        cancelled: 3,
        passed_on: Vec::new(),
        left: Vec::new(),
    });
    assert_eq!(touched(&run, &output), Touched::Nothing(Untouched::Run));
    assert!(touched(&run, &output).entities().is_empty());
    // A hold that took the Item of an expired one shows it in its History.
    let output = WriteOutput::Circulation(CirculationOutput::HoldsExpired {
        cancelled: 3,
        passed_on: vec![crate::holds::PassedOn {
            hold: HoldId(4),
            patron: PatronId(5),
            item: ItemId(6),
        }],
        left: vec![ItemId(7)],
    });
    let mut entities = touched(&run, &output).entities().to_vec();
    entities.sort_unstable();
    let mut wanted = vec![
        id(AuditEntity::Hold, 4),
        id(AuditEntity::Patron, 5),
        id(AuditEntity::Item, 6),
        id(AuditEntity::Item, 7),
    ];
    wanted.sort_unstable();
    assert_eq!(entities, wanted);
    let list = WriteCommand::PatronLists(PatronListCommand {
        patron: PatronId(5),
        change: PatronListChange::Delete {
            list: crate::record_lists::ListId(1),
        },
        at: now().timestamp(),
    });
    let output = WriteOutput::PatronLists(crate::patron_lists::PatronListOutput::Deleted(
        crate::record_lists::ListId(1),
    ));
    assert_eq!(
        touched(&list, &output),
        Touched::Nothing(Untouched::PatronPrivate)
    );
}

#[test]
fn an_output_of_another_family_touches_nothing_rather_than_something_wrong() {
    let command = WriteCommand::Patrons(PatronCommand::View(PatronId(3)));
    assert_eq!(
        touched(&command, &WriteOutput::CatalogSettings),
        Touched::Nothing(Untouched::Run)
    );
}

/// A row saved in the Items grid is in its Item's History, besides its Instance's
/// (docs/specs/catalog/history.md, section 6).
#[test]
fn each_saved_row_is_in_its_item_history() {
    use crate::catalog::{CatalogCommand, CatalogOutput};
    use elzevir_domain::catalog::{InstanceId, ItemId};
    let command = WriteCommand::Catalog(CatalogCommand::SaveItems(Box::new(
        crate::items::ItemsUpdate {
            instance: InstanceId(3),
            row_version: 1,
            rows: Vec::new(),
            automatic: None,
        },
    )));
    let output = WriteOutput::Catalog(CatalogOutput::ItemsSaved {
        instance: InstanceId(3),
        row_version: 2,
        items: vec![ItemId(7), ItemId(8)],
        automatic: vec![None, None],
    });
    assert_eq!(
        touched(&command, &output),
        Touched::Entities(vec![
            id(AuditEntity::Instance, 3),
            id(AuditEntity::Item, 7),
            id(AuditEntity::Item, 8),
        ])
    );
}

/// A branch's and a policy's rows in the registries have a History; a shelving place has
/// none in this version (history.md, section 10).
#[test]
fn a_registry_change_touches_its_branch_or_policy() {
    use crate::catalog::{CatalogCommand, CatalogOutput};
    use crate::registries::{BranchContact, RegistryChange, RegistryEntry, RegistryList};
    use elzevir_domain::catalog::SublocationId;
    let change = |change| WriteCommand::Catalog(CatalogCommand::ChangeRegistry(change));
    let done = |entry| WriteOutput::Catalog(CatalogOutput::RegistryChanged(entry));
    assert_eq!(
        touched(
            &change(RegistryChange::Contact {
                branch: BranchId(3),
                contact: BranchContact::default(),
                read: None
            }),
            &done(None)
        ),
        Touched::Entities(vec![id(AuditEntity::Branch, 3)])
    );
    assert_eq!(
        touched(
            &change(RegistryChange::Create {
                list: RegistryList::Policies,
                name: "Livros".to_owned(),
            }),
            &done(Some(RegistryEntry::Policy(PolicyId(5))))
        ),
        Touched::Entities(vec![id(AuditEntity::CirculationPolicy, 5)])
    );
    assert_eq!(
        touched(
            &change(RegistryChange::Delete(RegistryEntry::Sublocation(
                SublocationId(2)
            ))),
            &done(None)
        ),
        Touched::Nothing(Untouched::NoHistory)
    );
}
