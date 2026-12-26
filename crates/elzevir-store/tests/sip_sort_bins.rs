// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of the sorters on SQLite (docs/specs/circulation/sip2.md, items 49 to 52).

#![expect(clippy::unwrap_used, reason = "tests: a wrong answer fails the test")]

use elzevir_app::audit_entities::{AuditEntity, SIP_TERMINALS};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_app::sip_terminals::{
    SipTerminals as _, TerminalCommand, TerminalEntry, TerminalError, TerminalId, TerminalOutput,
    TerminalRefusal, TerminalWays,
};
use elzevir_app::sort_bins::{
    ClassEnd, ClassNumber, MAX_SORT_RULES, SortRule, SortRuleCommand, SortRuleId, SortRuleRefusal,
    SortScope, SortTests, Test,
};
use elzevir_app::staff::StaffId;
use elzevir_app::trail::TrailReader as _;
use elzevir_domain::catalog::{BranchId, CollectionId, ItemId, PolicyId, SublocationId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

const KEEPER: StaffId = StaffId(1);
const DESK: StaffId = StaffId(2);
const CENTRAL: BranchId = BranchId(1);
const ANNEX: BranchId = BranchId(2);
const DOOR: TerminalId = TerminalId(1);
/// An Item of the annex, in its "Youth" collection and its "Stacks" location.
const ITEM: ItemId = ItemId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');
         INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'keeper', 'x'), (2, 'desk', 'x'), (3, 'door', 'x');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
             (1, 'self_check_terminals'), (2, 'staff_interface'), (2, 'operate_desk');
         INSERT INTO collections (id, branch_id, name)
             VALUES (1, 1, 'Youth'), (2, 2, 'Youth'), (3, 1, 'Local');
         INSERT INTO sublocations (id, branch_id, name)
             VALUES (1, 1, 'Stacks'), (2, 2, 'Stacks'), (3, 2, 'Cart');
         INSERT INTO circulation_policies (id, name) VALUES (11, 'Book'), (12, 'Disc');
         INSERT INTO works (id, title, sort_key) VALUES (1, 'Work', 'work');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Work');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                 collection_id, sublocation_id, call_number)
             VALUES (1, 1, '1001', 2, 1, 11, 2, 2, '339.6 A1');",
    )
    .unwrap();
    store
        .change_terminals(
            Some(KEEPER),
            TerminalCommand::Add(TerminalEntry {
                name: "Porta".to_owned(),
                staff: StaffId(3),
                branch: CENTRAL,
                ways: TerminalWays::default(),
                active: true,
            }),
        )
        .unwrap();
    (dir, store, db)
}

const fn is<T>(value: T) -> Test<T> {
    Test { is: true, value }
}

fn at_central(bin: &str, tests: SortTests) -> SortRule {
    SortRule {
        scope: SortScope::Branch(CENTRAL),
        bin: bin.to_owned(),
        tests,
    }
}

fn of_policy(policy: i64) -> SortTests {
    SortTests {
        policy: Some(is(PolicyId(policy))),
        ..SortTests::default()
    }
}

fn change(store: &ElzevirStore, command: SortRuleCommand) -> Result<TerminalOutput, TerminalError> {
    store.change_terminals(Some(KEEPER), TerminalCommand::SortRule(command))
}

fn add(store: &ElzevirStore, rule: SortRule) {
    let done = change(store, SortRuleCommand::Add(rule));
    assert_eq!(done, Ok(TerminalOutput::SortRulesChanged));
}

fn bins(store: &ElzevirStore) -> Vec<(i64, i64, String)> {
    let rules = store.sort_rules().unwrap();
    let rules = rules.into_iter();
    rules
        .map(|kept| (kept.id.0, kept.row_version, kept.rule.bin))
        .collect()
}

fn bin(store: &ElzevirStore) -> Option<String> {
    store.sort_bin(DOOR, CENTRAL, ITEM).unwrap()
}

#[test]
fn a_rule_is_kept_whole_and_its_order_decides() {
    let (_dir, store, _db) = institution();
    assert_eq!(bin(&store), None);
    let end = |number: &str, included| {
        Some(ClassEnd {
            number: ClassNumber::parse(number).unwrap(),
            included,
        })
    };
    let whole = SortTests {
        policy: Some(is(PolicyId(11))),
        collection: Some(Test {
            is: false,
            value: CollectionId(3),
        }),
        location: Some(is(SublocationId(1))),
        home: Some(is(ANNEX)),
        from: end("339.60", true),
        to: end("340", false),
    };
    add(&store, at_central(" 1 ", whole.clone()));
    add(&store, at_central("2", of_policy(11)));
    add(&store, at_central("3", of_policy(12)));
    let kept = store.sort_rules().unwrap();
    assert_eq!(kept[0].rule, at_central("1", whole));
    assert_eq!(bin(&store).as_deref(), Some("1"));

    let raise = |id, row_version| SortRuleCommand::Raise {
        id: SortRuleId(id),
        row_version,
        bin: "2".to_owned(),
    };
    change(&store, raise(2, 1)).unwrap();
    assert_eq!(
        bins(&store),
        [
            (2, 2, "2".to_owned()),
            (1, 2, "1".to_owned()),
            (3, 1, "3".to_owned())
        ]
    );
    assert_eq!(bin(&store).as_deref(), Some("2"));
    // The first stays first, and a page of before the move changes nothing.
    change(&store, raise(2, 2)).unwrap();
    assert_eq!(bins(&store)[0], (2, 2, "2".to_owned()));
    let stale = change(&store, raise(1, 1)).unwrap_err();
    assert_eq!(stale, TerminalError::Refused(TerminalRefusal::Stale));

    let changed = SortRuleCommand::Change {
        id: SortRuleId(2),
        row_version: 2,
        rule: at_central("2", of_policy(12)),
    };
    change(&store, changed).unwrap();
    assert_eq!(bins(&store)[0], (2, 3, "2".to_owned()));
    assert_eq!(bin(&store).as_deref(), Some("1"));
    let remove = SortRuleCommand::Remove {
        id: SortRuleId(1),
        row_version: 2,
        bin: "1".to_owned(),
    };
    change(&store, remove.clone()).unwrap();
    assert_eq!(bin(&store), None);
    let gone = change(&store, remove).unwrap_err();
    assert_eq!(gone, TerminalError::Refused(TerminalRefusal::Gone));

    let trail = store
        .trail(AuditEntity::Settings, SIP_TERMINALS, 0, 50)
        .unwrap();
    let kinds: Vec<_> = trail
        .entries
        .iter()
        .map(|entry| entry.kind.as_str())
        .collect();
    assert_eq!(
        &kinds[..3],
        [
            "sip_terminals.remove_bin",
            "sip_terminals.change_bin",
            "sip_terminals.raise_bin"
        ]
    );
}

/// A location and a collection belong to a branch, but the machine of one branch takes back
/// the Items of all: what counts is the name.
#[test]
fn an_item_of_another_branch_is_sorted_by_the_names_of_its_own() {
    let (_dir, store, db) = institution();
    let youth = SortTests {
        collection: Some(is(CollectionId(1))),
        location: Some(is(SublocationId(1))),
        ..SortTests::default()
    };
    add(&store, at_central("5", youth));
    assert_eq!(bin(&store).as_deref(), Some("5"));
    // On the cart it is still of its own location.
    db.execute_batch(
        "INSERT INTO items_in_passing (item_id, at_sublocation, own_sublocation) VALUES (1, 3, 2);
         UPDATE items SET sublocation_id = 3;",
    )
    .unwrap();
    assert_eq!(bin(&store).as_deref(), Some("5"));
    db.execute_batch("UPDATE items SET collection_id = NULL;")
        .unwrap();
    assert_eq!(bin(&store), None);
}

#[test]
fn the_rules_of_a_terminal_replace_those_of_its_branch_and_go_with_it() {
    let (_dir, store, _db) = institution();
    add(&store, at_central("1", of_policy(11)));
    let own = SortRule {
        scope: SortScope::Terminal(DOOR),
        ..at_central("9", of_policy(12))
    };
    add(&store, own);
    assert_eq!(bin(&store), None);
    let other = store.sort_bin(TerminalId(7), CENTRAL, ITEM).unwrap();
    assert_eq!(other.as_deref(), Some("1"));
    let remove = TerminalCommand::Remove {
        id: DOOR,
        row_version: 1,
        name: "Porta".to_owned(),
        staff: StaffId(3),
    };
    store.change_terminals(Some(KEEPER), remove).unwrap();
    assert_eq!(bins(&store), [(1, 1, "1".to_owned())]);
}

#[test]
fn a_rule_that_cannot_be_kept_changes_nothing() {
    let (_dir, store, db) = institution();
    let refusal = |rule| match change(&store, SortRuleCommand::Add(rule)) {
        Err(TerminalError::Refused(TerminalRefusal::SortRule(refusal))) => Some(refusal),
        _ => None,
    };
    assert_eq!(
        refusal(at_central("1|2", of_policy(11))),
        Some(SortRuleRefusal::Bin)
    );
    assert_eq!(
        refusal(at_central("1", SortTests::default())),
        Some(SortRuleRefusal::SaysNothing)
    );
    assert_eq!(
        refusal(at_central("1", of_policy(99))),
        Some(SortRuleRefusal::NamesGone)
    );
    let denied = store.change_terminals(
        Some(DESK),
        TerminalCommand::SortRule(SortRuleCommand::Add(at_central("1", of_policy(11)))),
    );
    assert_eq!(denied, Err(TerminalError::Denied));
    assert_eq!(bins(&store), []);

    db.execute(
        "INSERT INTO sip_sort_rules (position, branch_id, bin, policy_is, policy_id)
         WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         SELECT i, 1, '1', 1, 12 FROM n",
        [i64::try_from(MAX_SORT_RULES).unwrap()],
    )
    .unwrap();
    assert_eq!(
        refusal(at_central("1", of_policy(11))),
        Some(SortRuleRefusal::TooMany)
    );
}

#[test]
fn what_a_rule_names_is_in_use() {
    let (_dir, store, db) = institution();
    db.execute_batch("DELETE FROM items;").unwrap();
    let tests = SortTests {
        collection: Some(is(CollectionId(2))),
        location: Some(is(SublocationId(2))),
        ..of_policy(12)
    };
    add(&store, at_central("1", tests));
    let delete = |entry| {
        let change = CatalogCommand::ChangeRegistry(RegistryChange::Delete(entry));
        let sent = store.submit(WriteCommand::Catalog(change)).unwrap();
        sent.wait().is_ok()
    };
    let named = [
        RegistryEntry::Collection(CollectionId(2)),
        RegistryEntry::Sublocation(SublocationId(2)),
        RegistryEntry::Policy(PolicyId(12)),
    ];
    assert_eq!(named.map(delete), [false; 3]);
    db.execute_batch("DELETE FROM sip_sort_rules;").unwrap();
    assert_eq!(named.map(delete), [true; 3]);
}
