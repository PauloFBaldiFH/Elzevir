// SPDX-License-Identifier: GPL-3.0-or-later
//! Circulation rules set and read through the real store (docs/specs/circulation/rules.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleBook, RuleChange, RuleKind,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::{RuleScopeKey, effective_rule};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn catalog(store: &ElzevirStore, command: CatalogCommand) -> CatalogOutput {
    let WriteOutput::Catalog(output) = store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("not a catalog answer");
    };
    output
}

fn set(
    store: &ElzevirStore,
    scope: RuleScopeKey,
    values: &[(&str, Option<&str>)],
) -> Result<CirculationOutput, CommandFailed<WriteRefusal>> {
    store
        .submit(WriteCommand::Circulation(CirculationCommand::SetRules(
            RuleChange {
                scope,
                values: values
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), value.map(str::to_owned)))
                    .collect(),
            },
        )))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Circulation(output) = output else {
                panic!("not a circulation answer");
            };
            output
        })
}

fn library(dir: &tempfile::TempDir) -> (ElzevirStore, BranchId, PolicyId) {
    let store = open(dir);
    let CatalogOutput::Branch(branch) = catalog(
        &store,
        CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        },
    ) else {
        panic!("no branch");
    };
    let CatalogOutput::Policy(policy) = catalog(
        &store,
        CatalogCommand::CreatePolicy {
            name: "Empréstimo curto".to_owned(),
        },
    ) else {
        panic!("no policy");
    };
    (store, branch, policy)
}

#[test]
fn rules_are_set_replaced_and_removed_and_the_most_specific_applies() {
    let dir = tempfile::tempdir().unwrap();
    let (store, branch, policy) = library(&dir);
    let any = RuleScopeKey::default();
    let short = RuleScopeKey {
        policy: Some(policy),
        ..any
    };
    assert_eq!(
        set(
            &store,
            any,
            &[
                ("issuelength", Some("14")),
                ("fine", Some("1.00")),
                ("finedays", Some(""))
            ]
        )
        .unwrap(),
        CirculationOutput::RulesSet {
            stored: 3,
            removed: 0
        }
    );
    set(&store, short, &[("issuelength", Some("3"))]).unwrap();
    set(&store, any, &[("issuelength", Some("21"))]).unwrap();
    // A kind that cannot be blank is removed by an empty value.
    set(&store, any, &[("holdallowed", Some("from_any_library"))]).unwrap();
    assert_eq!(
        set(&store, any, &[("holdallowed", Some("")), ("fine", None)]).unwrap(),
        CirculationOutput::RulesSet {
            stored: 0,
            removed: 2
        }
    );
    let rules = store.rules().unwrap();
    assert_eq!(rules.len(), 3);
    let value =
        |at: &RuleScopeKey, kind| effective_rule(&rules, kind, at).map(|rule| rule.value.clone());
    let loan = RuleScopeKey {
        branch: Some(branch),
        category: None,
        policy: Some(policy),
    };
    assert_eq!(value(&loan, RuleKind::Issuelength).as_deref(), Some("3"));
    assert_eq!(value(&any, RuleKind::Issuelength).as_deref(), Some("21"));
    assert_eq!(value(&loan, RuleKind::Finedays).as_deref(), Some(""));
    assert_eq!(value(&loan, RuleKind::Fine), None);
    // The policy has a rule now, so it stays.
    let deleted = store
        .submit(WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
            RegistryChange::Delete(RegistryEntry::Policy(policy)),
        )))
        .unwrap()
        .wait();
    assert!(
        matches!(deleted, Err(CommandFailed::Rejected(_))),
        "{deleted:?}"
    );
}

#[test]
fn unknown_rules_scopes_and_values_are_refused_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, policy) = library(&dir);
    let refused = |scope, values: &[(&str, Option<&str>)]| match set(&store, scope, values) {
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => refusal,
        other => panic!("not refused: {other:?}"),
    };
    let any = RuleScopeKey::default();
    assert_eq!(
        refused(
            any,
            &[("issuelength", Some("14")), ("loan_days", Some("1"))]
        ),
        CirculationRefusal::UnknownRule("loan_days".to_owned())
    );
    assert!(matches!(
        refused(any, &[("fine", Some("R$ 1"))]),
        CirculationRefusal::BadValue { .. }
    ));
    let nowhere = RuleScopeKey {
        category: Some(PatronCategoryId(9)),
        ..any
    };
    assert_eq!(
        refused(nowhere, &[("issuelength", Some("14"))]),
        CirculationRefusal::UnknownCategory
    );
    // `patron_maxissueqty` is per branch and category, never per policy.
    let per_policy = RuleScopeKey {
        policy: Some(policy),
        ..any
    };
    assert!(matches!(
        refused(per_policy, &[("patron_maxissueqty", Some("5"))]),
        CirculationRefusal::BadValue { .. }
    ));
    assert!(store.rules().unwrap().is_empty());
}

/// A hidden kind is refused by `circ.set_rules` and still written by the Koha migration,
/// so a migrated value is kept (docs/specs/circulation/rules.md, items 18 and 19).
#[test]
fn hidden_kinds_are_refused_by_the_command_and_kept_by_the_migration() {
    use elzevir_app::koha_migration::{KohaRule, KohaRulesBatch};
    use elzevir_app::patrons::{PatronCommand, PatronOutput};
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = library(&dir);
    let any = RuleScopeKey::default();
    assert!(matches!(
        set(&store, any, &[("issuelength", Some("14")), ("unseen_renewals_allowed", Some("3"))]),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::HiddenRule(rule)
        ))) if rule == "unseen_renewals_allowed"
    ));
    assert!(store.rules().unwrap().is_empty());
    // A stored kind with no effect yet is still set by the command.
    set(&store, any, &[("hold_fee", Some("2.50"))]).unwrap();
    let migrated = store
        .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaRules(
            Box::new(KohaRulesBatch {
                rules: vec![KohaRule {
                    id: 1,
                    branch: None,
                    category: None,
                    item_type: None,
                    name: "unseen_renewals_allowed".to_owned(),
                    value: "3".to_owned(),
                }],
                ..KohaRulesBatch::default()
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    assert!(matches!(
        migrated,
        WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(ref done)) if done.rules == 1
    ));
    let kept: Vec<(RuleKind, String)> = store
        .rules()
        .unwrap()
        .into_iter()
        .map(|rule| (rule.kind, rule.value))
        .collect();
    assert!(kept.contains(&(RuleKind::UnseenRenewalsAllowed, "3".to_owned())));
    assert!(kept.contains(&(RuleKind::HoldFee, "2.50".to_owned())));
}

/// The starting rules go into a library without rules only, and the Koha migration takes
/// out the ones nobody saved since (docs/specs/circulation/rules.md, items 22 and 24).
#[test]
fn starting_rules_reach_only_a_new_library_and_leave_with_the_koha_migration() {
    use elzevir_app::koha_migration::{KohaRule, KohaRulesBatch, KohaRulesMigrated};
    use elzevir_app::patrons::{PatronCommand, PatronOutput};
    use elzevir_domain::starting_rules::StartingRules;
    let start = |store: &ElzevirStore| {
        let command = CirculationCommand::starting(StartingRules::of(None));
        match store
            .submit(WriteCommand::Circulation(command))
            .unwrap()
            .wait()
            .unwrap()
        {
            WriteOutput::Circulation(CirculationOutput::RulesSet { stored, removed }) => {
                (stored, removed)
            }
            other => panic!("{other:?}"),
        }
    };
    let any = RuleScopeKey::default();

    // A library with a rule of its own, wherever it applies, is left as it is.
    let dir = tempfile::tempdir().unwrap();
    let (existing, branch, _) = library(&dir);
    let at_branch = RuleScopeKey {
        branch: Some(branch),
        ..any
    };
    set(&existing, at_branch, &[("issuelength", Some("7"))]).unwrap();
    assert_eq!(start(&existing), (0, 0));
    assert_eq!(existing.rules().unwrap().len(), 1);

    let dir = tempfile::tempdir().unwrap();
    let (store, branch, _) = library(&dir);
    let at_branch = RuleScopeKey {
        branch: Some(branch),
        ..any
    };
    assert_eq!(start(&store), (8, 0));
    // The staff save one kind and come back to its starting value, change another, and
    // write a third for one branch, which does not make the general one theirs.
    set(&store, any, &[("renewalsallowed", Some("9"))]).unwrap();
    set(&store, any, &[("renewalsallowed", Some("3"))]).unwrap();
    set(&store, any, &[("maxissueqty", Some("8"))]).unwrap();
    set(&store, at_branch, &[("reservesallowed", Some("2"))]).unwrap();
    let koha = |store: &ElzevirStore| match store
        .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaRules(
            Box::new(KohaRulesBatch {
                rules: vec![KohaRule {
                    id: 1,
                    branch: None,
                    category: None,
                    item_type: None,
                    name: "issuelength".to_owned(),
                    value: "21".to_owned(),
                }],
                ..KohaRulesBatch::default()
            }),
        )))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(done)) => done,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        koha(&store),
        KohaRulesMigrated {
            rules: 1,
            starting_rules_removed: 6,
            ..KohaRulesMigrated::default()
        }
    );
    let mut kept: Vec<(&str, bool, String)> = store
        .rules()
        .unwrap()
        .into_iter()
        .map(|rule| (rule.kind.koha_name(), rule.scope == any, rule.value))
        .collect();
    kept.sort();
    let expected = [
        ("issuelength", true, "21"),
        ("maxissueqty", true, "8"),
        ("renewalsallowed", true, "3"),
        ("reservesallowed", false, "2"),
    ]
    .map(|(kind, general, value)| (kind, general, value.to_owned()));
    assert_eq!(kept, expected);
}
