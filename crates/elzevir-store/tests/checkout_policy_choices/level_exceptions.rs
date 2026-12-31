// SPDX-License-Identifier: GPL-3.0-or-later
//! The exceptions of a choice for a branch or a patron category (evolution roadmap item
//! `R-03`, part 5; docs/specs/operations/policy-choices.md, items 109 to 113): saved and
//! removed, and deciding the checkout, what the desk shows, the fine and the suspension by
//! the branch that supplies the rules.

use elzevir_app::circulation_settings::{ChoiceException, MoneyLimit, PolicyLevel};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_domain::checkout::Passed;
use elzevir_domain::patron::PatronCategoryId;

use super::closed_days::{fine, lent};
use super::debt::{limit, owing};
use super::hold_end::choose;
use super::rule_branches::Network;
use super::*;

const DEBT: Choice = Choice(ChoiceKey::CheckoutDebtLimit);

fn version(library: &Library) -> i64 {
    library.store.circulation_row().unwrap().row_version
}

/// The category of the library's one patron.
fn category_of(library: &Library) -> PatronCategoryId {
    PatronCategoryId(library.read("SELECT category_id FROM patrons"))
}

fn send(
    library: &Library,
    command: CirculationSettingsCommand,
) -> Result<(), CirculationSettingsRefusal> {
    match change(library, command) {
        Ok(WriteOutput::CirculationSettings) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Saves `value` for `level`, or with none removes it.
fn except(
    library: &Library,
    choice: Choice,
    level: PolicyLevel,
    value: Option<ChoiceValue>,
) -> Result<(), CirculationSettingsRefusal> {
    let (row_version, reason) = (version(library), Some("board decision".to_owned()));
    send(
        library,
        match value {
            Some(value) => CirculationSettingsCommand::SaveException {
                choice,
                level,
                value,
                row_version,
                reason,
            },
            None => CirculationSettingsCommand::RemoveException {
                choice,
                level,
                row_version,
                reason,
            },
        },
    )
}

/// The limit that stopped the checkout, and where it came from.
fn stopped_by(result: Result<CheckedOut, CheckoutRefusal>) -> Option<(Money, Source)> {
    match result {
        Ok(_) => None,
        Err(CheckoutRefusal::Impossible(reasons)) => match reasons.as_slice() {
            [
                Impossible::Debt(Owed {
                    passed: Passed::Library { limit, origin },
                    ..
                }),
            ] => Some((*limit, *origin)),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The approved example: the category lends past the library's limit, and the branch, which
/// wins, stops at any debt. Each refusal says which exception decided.
#[test]
fn the_exception_of_the_branch_wins_over_the_one_of_the_category() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let at = "2026-11-11T10:00:00-03:00";
    let category = PolicyLevel::Category(category_of(&library));
    // The Items are at the central branch, whose rules decide by Koha's defaults.
    let branch = PolicyLevel::Branch(library.central);

    let (stops, _) = stopped_by(library.lend("0001", at, true)).unwrap();
    assert_eq!(stops, Money(500));
    except(&library, DEBT, category, Some(limit(5_000))).unwrap();
    library.lend("0001", at, true).unwrap();

    except(&library, DEBT, branch, Some(limit(0))).unwrap();
    library.item("0003", ItemStatus::default());
    assert_eq!(
        stopped_by(library.lend("0003", at, true)),
        Some((
            Money(0),
            Source::Exception {
                level: branch,
                row_version: version(&library),
            }
        ))
    );
    let saved = library.store.exceptions().unwrap();
    let values: Vec<_> = saved
        .iter()
        .map(|one| (one.level, one.value.clone()))
        .collect();
    assert_eq!(values, [(branch, limit(0)), (category, limit(5_000))]);

    // The terminal and the desk read the same answer.
    let there = library
        .store
        .circulation_policy_for(library.patron, library.central)
        .unwrap();
    assert_eq!(
        there.checkout_debt_limit().value,
        MoneyLimit::Above(Money(0))
    );
    let elsewhere = library
        .store
        .circulation_policy_for(library.patron, library.annex)
        .unwrap();
    assert_eq!(
        elsewhere.checkout_debt_limit().value,
        MoneyLimit::Above(Money(5_000))
    );

    except(&library, DEBT, branch, None).unwrap();
    library.lend("0003", at, true).unwrap();
}

/// A change over an old screen, a level the choice does not have, a branch that is not there
/// and an exception that is gone change nothing.
#[test]
fn what_an_exception_cannot_be_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let branch = PolicyLevel::Branch(library.annex);
    let calendar = Choice(ChoiceKey::FinesCalendar);
    let ignore = ChoiceValue::Option(OptionName("ignoreCalendar"));
    let stale = CirculationSettingsCommand::SaveException {
        choice: DEBT,
        level: branch,
        value: limit(0),
        row_version: version(&library) + 1,
        reason: Some("board decision".to_owned()),
    };
    assert_eq!(
        send(&library, stale),
        Err(CirculationSettingsRefusal::Stale)
    );
    assert_eq!(
        except(
            &library,
            calendar,
            PolicyLevel::Category(category_of(&library)),
            Some(ignore)
        ),
        Err(CirculationSettingsRefusal::NoException(calendar))
    );
    let before = version(&library);
    assert_eq!(
        except(
            &library,
            DEBT,
            PolicyLevel::Branch(BranchId(999)),
            Some(limit(0))
        ),
        Err(CirculationSettingsRefusal::ExceptionGone(DEBT))
    );
    assert_eq!(
        except(&library, DEBT, branch, None),
        Err(CirculationSettingsRefusal::ExceptionGone(DEBT))
    );
    assert_eq!(version(&library), before);
    assert_eq!(library.store.exceptions().unwrap(), []);
}

/// The preview counts the patrons of the category, or for a branch every patron; the one of
/// the library leaves out the categories with a limit of their own.
#[test]
fn the_previews_count_whom_the_exception_reaches() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let store = &library.store;
    let category = PolicyLevel::Category(category_of(&library));
    let other = PolicyLevel::Category(PatronCategoryId(999));
    let over = |level, value| {
        store
            .exception_impact(ChoiceKey::CheckoutDebtLimit, level, value)
            .unwrap()
    };
    let counted = |now, after| Some(Impact::PatronsOverLimit { now, after });
    assert_eq!(over(category, limit(600)), counted(1, 0));
    assert_eq!(over(other, limit(0)), counted(0, 0));
    assert_eq!(
        over(PolicyLevel::Branch(library.annex), limit(0)),
        counted(1, 1)
    );
    except(&library, DEBT, category, Some(limit(5_000))).unwrap();
    assert_eq!(over(category, limit(599)), counted(0, 1));
    assert_eq!(
        store
            .impact(ChoiceKey::CheckoutDebtLimit, limit(0), &previewed())
            .unwrap(),
        counted(0, 0)
    );
}

/// The exception of a branch decides when the rules come from it, whoever the network says
/// supplies them.
#[test]
fn the_branch_of_the_exception_is_the_one_that_supplies_the_rules() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    let patron = network.library.patron;
    for place in ["home", "holding", "patron", "desk"] {
        let cents = 1_000 + network.at(place).0;
        let level = PolicyLevel::Branch(network.at(place));
        except(&network.library, DEBT, level, Some(limit(cents))).unwrap();
    }
    network.write(&format!(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, created_at,
                                    updated_at)
         VALUES ({}, 'MANUAL', 9000, 9000, '2026-11-01T10:00:00-03:00',
                 '2026-11-01T10:00:00-03:00')",
        patron.0
    ));
    for (rules_of, item_branch, decides) in [
        ("ItemHomeLibrary", "homebranch", "home"),
        ("ItemHomeLibrary", "holdingbranch", "holding"),
        ("PatronLibrary", "holdingbranch", "patron"),
        ("PickupLibrary", "holdingbranch", "desk"),
    ] {
        let word = |name| ChoiceValue::Option(OptionName(name));
        choose(&network.library, ChoiceKey::LoanRulesOf, word(rules_of));
        choose(&network.library, ChoiceKey::ItemBranch, word(item_branch));
        let (stops, source) = stopped_by(network.lend("0001")).unwrap();
        assert_eq!(stops, Money(1_000 + network.at(decides).0), "{decides}");
        assert!(matches!(
            source,
            Source::Exception { level: PolicyLevel::Branch(from), .. } if from == network.at(decides)
        ));
    }
}

/// With one branch and no exception, every choice of whose rules decide gives the policy the
/// library has.
#[test]
fn a_library_without_exceptions_sees_no_difference() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let whole = library.store.circulation_policy().unwrap();
    let there = library
        .store
        .circulation_policy_for(library.patron, library.annex)
        .unwrap();
    assert_eq!(there, whole);
    assert_eq!(
        library.store.exceptions().unwrap(),
        Vec::<ChoiceException>::new()
    );
}

/// The closed days of a branch with values of its own count and are charged there; an
/// exception of another branch changes nothing.
#[test]
fn the_closed_days_of_a_branch_count_by_its_exceptions() {
    for (own, charged, amount) in [(false, 0, Money(150)), (true, 1, Money(200))] {
        let dir = tempfile::tempdir().unwrap();
        let library = lent(&dir);
        // The Item is held at the annex, which closes on Sundays.
        let branch = if own { library.annex } else { library.central };
        for (choice, value) in [
            (
                ChoiceKey::FinesCalendar,
                ChoiceValue::Option(OptionName("ignoreCalendar")),
            ),
            (
                ChoiceKey::ChargeFinesOnClosedDays,
                ChoiceValue::Boolean(true),
            ),
        ] {
            except(
                &library,
                Choice(choice),
                PolicyLevel::Branch(branch),
                Some(value),
            )
            .unwrap();
        }
        let sunday = charge_overdues(&library, "2026-11-29T10:00:00-03:00");
        assert_eq!(sunday.charged, charged);
        if own {
            assert_eq!(fine(&library), "UNRETURNED 150");
        }
        // Monday: the 27th, 28th and 30th, and Sunday the 29th where every day counts.
        let back = library
            .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
            .unwrap();
        assert_eq!(back.fine, Some(amount));
    }
}

/// The days of a suspension skip the closed ones or not by the branch that supplies the
/// rules of the loan: where the Item is, which in a return is the desk.
#[test]
fn the_suspension_of_a_branch_counts_by_its_exception() {
    let until = |except_at: Option<&str>| {
        let dir = tempfile::tempdir().unwrap();
        let network = Network::new(&dir);
        network.close_sundays("desk");
        if let Some(place) = except_at {
            except(
                &network.library,
                Choice(ChoiceKey::SuspensionsCalendar),
                PolicyLevel::Branch(network.at(place)),
                Some(ChoiceValue::Option(OptionName("ignoreCalendar"))),
            )
            .unwrap();
        }
        network.late_return().suspended_until().unwrap().unwrap()
    };
    let skipping = until(None);
    assert_eq!(until(Some("holding")), skipping);
    assert!(until(Some("desk")) < skipping);
}

/// A branch or a patron category with an exception is in use until it is removed.
#[test]
fn the_level_of_an_exception_is_not_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Professor".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B3".to_owned(),
            name: "Infantil".to_owned(),
        }])),
    )
    .unwrap();
    let codes = library.store.codes().unwrap();
    let branch = codes
        .branches
        .iter()
        .find(|branch| branch.name == "Infantil")
        .unwrap()
        .id;
    let delete = |level| {
        submit(
            &library.store,
            match level {
                PolicyLevel::Branch(id) => WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
                    RegistryChange::Delete(RegistryEntry::Branch(id)),
                )),
                PolicyLevel::Category(id) => {
                    WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Delete(id)))
                }
            },
        )
    };
    for level in [PolicyLevel::Branch(branch), PolicyLevel::Category(category)] {
        except(&library, DEBT, level, Some(limit(0))).unwrap();
        assert!(delete(level).is_err(), "{level:?}");
        except(&library, DEBT, level, None).unwrap();
        assert!(delete(level).is_ok(), "{level:?}");
    }
}
