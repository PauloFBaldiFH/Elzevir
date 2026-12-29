// SPDX-License-Identifier: GPL-3.0-or-later
//! Funds through the writer (docs/specs/acquisitions/budgets.md, items 9 to 13 and edge
//! cases 1, 2, 3, 7 and 11).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetOutput, Budgets, BudgetsError, FundDraft,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{Budget, BudgetId};
use elzevir_domain::acquisitions::fund::{Fund, FundAccess, FundCode, FundId, FundRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const CENTRAL: BranchId = BranchId(1);
const ANNEX: BranchId = BranchId(2);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Holds `funds` and `all_funds`.
    admin: StaffId,
    budget: BudgetId,
}

fn staff(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions
                .iter()
                .copied()
                .chain([Permission::StaffInterface])
                .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn money(units: i64) -> Amount {
    Amount::from_millionths(units * 1_000_000).unwrap()
}

fn budget(description: &str, total: Option<i64>) -> Budget {
    Budget {
        description: description.to_owned(),
        first_day: date(2027, 1, 1),
        last_day: date(2027, 12, 31),
        total: total.map(money),
        active: true,
        locked: false,
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');")
        .unwrap();
    let admin = staff(
        &store,
        "compras",
        &[Permission::Budgets, Permission::Funds, Permission::AllFunds],
    );
    let Ok(BudgetOutput::BudgetSaved(budget)) =
        store.change_budgets(admin, BudgetCommand::AddBudget(budget("2027", Some(1_000))))
    else {
        panic!("expected a budget")
    };
    Library {
        dir,
        store,
        admin,
        budget,
    }
}

fn fund(code: &str, parent: Option<FundId>, units: i64) -> FundDraft {
    FundDraft {
        fund: Fund {
            code: FundCode::parse(code).unwrap(),
            name: format!("Fundo {code}"),
            parent,
            branch: None,
            allocated: money(units),
            warn_percent: None,
            warn_amount: None,
            notes: String::new(),
            access: FundAccess::Anyone,
        },
        owner: None,
        users: BTreeSet::new(),
    }
}

impl Library {
    fn send(&self, actor: StaffId, command: BudgetCommand) -> Result<BudgetOutput, BudgetsError> {
        self.store.change_budgets(actor, command)
    }

    fn add_as(&self, actor: StaffId, draft: FundDraft) -> Result<FundId, BudgetChangeRefusal> {
        let command = BudgetCommand::AddFund {
            budget: self.budget,
            draft,
            desk: None,
        };
        match self.send(actor, command) {
            Ok(BudgetOutput::FundSaved(id)) => Ok(id),
            Err(BudgetsError::Refused(refusal)) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn add(&self, draft: FundDraft) -> Result<FundId, BudgetChangeRefusal> {
        self.add_as(self.admin, draft)
    }

    fn edit_as(
        &self,
        actor: StaffId,
        id: FundId,
        draft: FundDraft,
        desk: Option<BranchId>,
    ) -> Result<(), BudgetChangeRefusal> {
        match self.send(
            actor,
            BudgetCommand::EditFund {
                id,
                draft,
                desk,
                read: None,
            },
        ) {
            Ok(BudgetOutput::FundSaved(saved)) if saved == id => Ok(()),
            Err(BudgetsError::Refused(refusal)) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn delete(&self, id: FundId) -> Result<(), BudgetChangeRefusal> {
        match self.send(self.admin, BudgetCommand::DeleteFund { id, desk: None }) {
            Ok(BudgetOutput::FundDeleted(deleted)) if deleted == id => Ok(()),
            Err(BudgetsError::Refused(refusal)) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn funds_make_a_tree_within_the_budget_s_total() {
    let library = library();
    let books = library.add(fund("LIV", None, 300)).unwrap();
    library.add(fund("REV", None, 300)).unwrap();
    // Edge case 1: 400 of the 1,000 are free.
    assert_eq!(
        library.add(fund("DVD", None, 500)),
        Err(FundRefusal::OverFree { free: money(400) }.into())
    );
    assert_eq!(
        library.edit_as(library.admin, books, fund("LIV", None, 800), None),
        Err(FundRefusal::OverFree { free: money(700) }.into())
    );
    library
        .edit_as(library.admin, books, fund("LIV", None, 700), None)
        .unwrap();
    // Edge case 2: a child given more than its parent has free.
    let children = library.add(fund("LIV-INF", Some(books), 600)).unwrap();
    assert_eq!(
        library.add(fund("LIV-ADU", Some(books), 101)),
        Err(FundRefusal::OverFree { free: money(100) }.into())
    );
    assert_eq!(
        library.edit_as(library.admin, books, fund("LIV", None, 599), None),
        Err(FundRefusal::BelowChildren { given: money(600) }.into())
    );
    // Edge case 3: Books cannot move under its own child.
    assert_eq!(
        library.edit_as(library.admin, books, fund("LIV", Some(children), 700), None),
        Err(FundRefusal::ParentBelow.into())
    );
    let listed = library.store.funds(library.budget).unwrap();
    let codes: Vec<(&str, Option<FundId>)> = listed
        .iter()
        .map(|line| (line.draft.fund.code.as_str(), line.draft.fund.parent))
        .collect();
    assert_eq!(
        codes,
        [("LIV", None), ("LIV-INF", Some(books)), ("REV", None)]
    );
    assert_eq!(listed[0].draft.fund.allocated, money(700));
}

#[test]
fn codes_are_used_once_per_budget_without_case() {
    let library = library();
    library.add(fund("LIV", None, 0)).unwrap();
    assert_eq!(
        library.add(fund("liv", None, 0)),
        Err(BudgetChangeRefusal::CodeTaken(
            FundCode::parse("liv").unwrap()
        ))
    );
    // Another budget may use it, but its funds are not parents here.
    let Ok(BudgetOutput::BudgetSaved(other)) = library.send(
        library.admin,
        BudgetCommand::AddBudget(budget("2028", None)),
    ) else {
        panic!("expected a budget")
    };
    let Ok(BudgetOutput::FundSaved(elsewhere)) = library.send(
        library.admin,
        BudgetCommand::AddFund {
            budget: other,
            draft: fund("LIV", None, 0),
            desk: None,
        },
    ) else {
        panic!("expected a fund")
    };
    assert_eq!(
        library.add(fund("REV", Some(elsewhere), 0)),
        Err(FundRefusal::ParentElsewhere.into())
    );
}

#[test]
fn a_locked_budget_keeps_its_funds_and_a_parent_keeps_its_children() {
    let library = library();
    let books = library.add(fund("LIV", None, 100)).unwrap();
    let children = library.add(fund("INF", Some(books), 50)).unwrap();
    // Edge case 11: a fund with a child stays.
    assert_eq!(library.delete(books), Err(FundRefusal::HasChildren.into()));
    let mut locked = budget("2027", Some(1_000));
    locked.locked = true;
    library
        .send(
            library.admin,
            BudgetCommand::EditBudget {
                id: library.budget,
                budget: locked,
                read: None,
            },
        )
        .unwrap();
    assert_eq!(library.delete(children), Err(BudgetChangeRefusal::Locked));
    assert_eq!(
        library.add(fund("REV", None, 0)),
        Err(BudgetChangeRefusal::Locked)
    );
    assert_eq!(
        library.edit_as(library.admin, books, fund("LIV", None, 100), None),
        Err(BudgetChangeRefusal::Locked)
    );
    library
        .send(
            library.admin,
            BudgetCommand::EditBudget {
                id: library.budget,
                budget: budget("2027", Some(1_000)),
                read: None,
            },
        )
        .unwrap();
    library.delete(children).unwrap();
    library.delete(books).unwrap();
    assert_eq!(
        library.delete(books),
        Err(BudgetChangeRefusal::UnknownFund(books))
    );
    assert!(library.store.funds(library.budget).unwrap().is_empty());
}

#[test]
fn owners_users_and_branches_are_kept_and_checked() {
    let library = library();
    let ana = staff(&library.store, "ana", &[Permission::Funds]);
    let bia = staff(&library.store, "bia", &[Permission::Funds]);
    let mut draft = fund("LIV", None, 10);
    draft.owner = Some(ana);
    draft.users = BTreeSet::from([bia]);
    draft.fund.branch = Some(CENTRAL);
    draft.fund.access = FundAccess::OwnerUsers;
    draft.fund.warn_percent =
        elzevir_domain::acquisitions::fund::Percent::from_hundredths(9_000).ok();
    draft.fund.notes = " compras do ano ".to_owned();
    let books = library.add(draft.clone()).unwrap();
    let stored = &library.store.funds(library.budget).unwrap()[0];
    assert_eq!(stored.id, books);
    assert_eq!(stored.draft.owner, Some(ana));
    assert_eq!(stored.draft.users, BTreeSet::from([bia]));
    assert_eq!(stored.draft.fund.branch, Some(CENTRAL));
    assert_eq!(stored.draft.fund.notes, "compras do ano");
    assert_eq!(stored.draft.fund.access, FundAccess::OwnerUsers);
    // Editing replaces the users.
    draft.users = BTreeSet::from([ana]);
    library
        .edit_as(library.admin, books, draft.clone(), None)
        .unwrap();
    assert_eq!(
        library.store.funds(library.budget).unwrap()[0].draft.users,
        BTreeSet::from([ana])
    );
    let mut wrong = fund("REV", None, 0);
    wrong.fund.branch = Some(BranchId(9));
    assert_eq!(
        library.add(wrong),
        Err(BudgetChangeRefusal::UnknownBranch(BranchId(9)))
    );
    let mut wrong = fund("REV", None, 0);
    wrong.users = BTreeSet::from([StaffId(99)]);
    assert_eq!(
        library.add(wrong),
        Err(BudgetChangeRefusal::UnknownStaff(StaffId(99)))
    );
}

#[test]
fn staff_edit_only_the_funds_they_may_use_unless_they_hold_all_funds() {
    let library = library();
    let ana = staff(&library.store, "ana", &[Permission::Funds]);
    let bia = staff(&library.store, "bia", &[Permission::Funds]);
    let caio = staff(&library.store, "caio", &[Permission::Funds]);
    let dani = staff(&library.store, "dani", &[Permission::AllFunds]);
    let mut owned = fund("LIV", None, 10);
    owned.owner = Some(ana);
    owned.users = BTreeSet::from([bia]);
    owned.fund.access = FundAccess::OwnerUsers;
    let books = library.add(owned.clone()).unwrap();
    for (who, allowed) in [(ana, true), (bia, true), (caio, false), (dani, true)] {
        assert_eq!(
            library.edit_as(who, books, owned.clone(), None).is_ok(),
            allowed,
            "{who:?}"
        );
    }
    // Caio cannot add a fund under one he may not use either.
    assert_eq!(
        library.add_as(caio, fund("INF", Some(books), 1)),
        Err(BudgetChangeRefusal::NotYours)
    );
    // Owner, users and the branch's desk (rule 2).
    let mut branch = fund("REV", None, 10);
    branch.owner = Some(ana);
    branch.fund.branch = Some(CENTRAL);
    branch.fund.access = FundAccess::OwnerUsersBranch;
    let journals = library.add(branch.clone()).unwrap();
    assert_eq!(
        library.edit_as(caio, journals, branch.clone(), Some(ANNEX)),
        Err(BudgetChangeRefusal::NotYours)
    );
    library
        .edit_as(caio, journals, branch.clone(), Some(CENTRAL))
        .unwrap();
    // Edge case 7: owner only, without an owner, is open to anyone.
    let mut open = fund("DVD", None, 10);
    open.fund.access = FundAccess::Owner;
    let films = library.add(open.clone()).unwrap();
    library.edit_as(caio, films, open, None).unwrap();
}

#[test]
fn the_audit_log_names_fund_changes() {
    let library = library();
    let books = library.add(fund("LIV", None, 10)).unwrap();
    library.delete(books).unwrap();
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let mut statement = connection
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'acquisitions.%fund' ORDER BY seq")
        .unwrap();
    let kinds: Vec<String> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["acquisitions.add_fund", "acquisitions.delete_fund"]);
}

/// Two people open the same fund, and the second to save does not undo the first (budgets.md,
/// item 28; audit of rules, ACQ-5).
#[test]
fn a_fund_or_a_budget_changed_since_it_was_read_is_not_written_over() {
    let library = library();
    let books = library.add(fund("LIV", None, 300)).unwrap();
    let read = |id: FundId| {
        let funds = library.store.funds(library.budget).unwrap();
        let line = funds.into_iter().find(|line| line.id == id).unwrap();
        ReadMark::of(&line.draft)
    };
    let save = |draft: FundDraft, read: &ReadMark| {
        library.send(
            library.admin,
            BudgetCommand::EditFund {
                id: books,
                draft,
                desk: None,
                read: Some(read.clone()),
            },
        )
    };
    let opened = read(books);
    save(fund("LIV", None, 500), &opened).unwrap();
    // The name alone, on the form opened before the amount changed.
    let mut renamed = fund("LIV", None, 300);
    renamed.fund.name = "Livros e DVDs".to_owned();
    assert_eq!(
        save(renamed.clone(), &opened),
        Err(BudgetsError::Refused(BudgetChangeRefusal::Stale))
    );
    renamed.fund.allocated = money(500);
    save(renamed, &read(books)).unwrap();

    let budgets = library.store.budgets().unwrap();
    let before = ReadMark::of(&budgets[0].budget);
    let edit = |total: i64| {
        library.send(
            library.admin,
            BudgetCommand::EditBudget {
                id: library.budget,
                budget: budget("2027", Some(total)),
                read: Some(before.clone()),
            },
        )
    };
    edit(2_000).unwrap();
    assert_eq!(
        edit(1_500),
        Err(BudgetsError::Refused(BudgetChangeRefusal::Stale))
    );
}
