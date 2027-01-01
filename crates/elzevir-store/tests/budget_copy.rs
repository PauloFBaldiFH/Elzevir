// SPDX-License-Identifier: GPL-3.0-or-later
//! A budget copied with its funds through the writer to close the year
//! (docs/specs/acquisitions/budgets.md, items 24 and 26, edge case 9).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::accounts::SendId;
use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetCopy, BudgetOutput, Budgets, BudgetsError, FundDraft,
    FundLine,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, MAX_AMOUNT};
use elzevir_domain::acquisitions::budget::{Budget, BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::budget_copy::{AmountChange, CopyOptions, CopyRefusal};
use elzevir_domain::acquisitions::fund::{Fund, FundAccess, FundCode, FundId, Percent};
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Holds `budgets`, `funds` and `all_funds`.
    admin: StaffId,
    /// Holds `funds` and `all_funds` but not `budgets`.
    clerk: StaffId,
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

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

fn fund(code: &str, parent: Option<FundId>, allocated: &str) -> FundDraft {
    FundDraft {
        fund: Fund {
            code: FundCode::parse(code).unwrap(),
            name: format!("Fundo {code}"),
            parent,
            branch: None,
            allocated: amount(allocated),
            warn_percent: None,
            warn_amount: None,
            notes: String::new(),
            access: FundAccess::Anyone,
        },
        owner: None,
        users: BTreeSet::new(),
    }
}

/// A budget of 1,000.00, locked after its funds were added: LIV 333.33 (at the central
/// branch, owned by the admin, used by the admin and the clerk, warning at 90% and
/// 300.00, with notes) with LIV-INF 10.50 under it and LIV-INF-PB 0.000001 under that,
/// and PER 123.456789.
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
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central');")
        .unwrap();
    let all = [Permission::Funds, Permission::AllFunds];
    let admin = staff(
        &store,
        "compras",
        &[&all[..], &[Permission::Budgets]].concat(),
    );
    let clerk = staff(&store, "auxiliar", &all);
    let books = Budget {
        description: "Livros 2027".to_owned(),
        first_day: date(2027, 1, 1),
        last_day: date(2027, 12, 31),
        total: Some(amount("1000")),
        active: true,
        locked: false,
    };
    let Ok(BudgetOutput::BudgetSaved(budget)) =
        store.change_budgets(admin, BudgetCommand::AddBudget(books.clone()))
    else {
        panic!("expected a budget")
    };
    let add = |draft: FundDraft| match store.change_budgets(
        admin,
        BudgetCommand::AddFund {
            budget,
            draft,
            desk: None,
        },
    ) {
        Ok(BudgetOutput::FundSaved(id)) => id,
        other => panic!("expected a fund, got {other:?}"),
    };
    let mut top = fund("LIV", None, "333.33");
    top.fund.branch = Some(BranchId(1));
    top.fund.warn_percent = Some(Percent::from_hundredths(9_000).unwrap());
    top.fund.warn_amount = Some(amount("300"));
    "Compras gerais".clone_into(&mut top.fund.notes);
    top.fund.access = FundAccess::OwnerUsers;
    top.owner = Some(admin);
    top.users = BTreeSet::from([admin, clerk]);
    let top = add(top);
    let children = add(fund("LIV-INF", Some(top), "10.5"));
    add(fund("LIV-INF-PB", Some(children), "0.000001"));
    add(fund("PER", None, "123.456789"));
    let locked = Budget {
        locked: true,
        ..books
    };
    store
        .change_budgets(
            admin,
            BudgetCommand::EditBudget {
                id: budget,
                budget: locked,
                read: None,
            },
        )
        .unwrap();
    Library {
        dir,
        store,
        admin,
        clerk,
        budget,
    }
}

impl Library {
    fn copy(&self, actor: StaffId, options: CopyOptions) -> Result<BudgetOutput, BudgetsError> {
        self.store.change_budgets(
            actor,
            BudgetCommand::CopyBudget(BudgetCopy {
                from: self.budget,
                description: " Livros 2028 ".to_owned(),
                first_day: date(2028, 1, 1),
                last_day: date(2028, 12, 31),
                options,
                send: None,
            }),
        )
    }

    fn budget(&self, id: BudgetId) -> Budget {
        let line = self.store.budgets().unwrap();
        line.into_iter().find(|line| line.id == id).unwrap().budget
    }

    /// The funds of `budget` by code, each with its parent's code.
    fn funds(&self, budget: BudgetId) -> Vec<(String, Option<String>, FundLine)> {
        let lines = self.store.funds(budget).unwrap();
        let code = |id: FundId| {
            let line = lines.iter().find(|line| line.id == id).unwrap();
            line.draft.fund.code.as_str().to_owned()
        };
        lines
            .iter()
            .map(|line| {
                (
                    line.draft.fund.code.as_str().to_owned(),
                    line.draft.fund.parent.map(code),
                    line.clone(),
                )
            })
            .collect()
    }
}

fn changed(percent: &str, step: &str) -> CopyOptions {
    CopyOptions {
        change: AmountChange::parse(percent, step, DecimalMark::Point).unwrap(),
        ..CopyOptions::default()
    }
}

fn refusal(result: Result<BudgetOutput, BudgetsError>) -> BudgetChangeRefusal {
    match result {
        Err(BudgetsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_copy_brings_the_fund_tree_with_owners_users_and_changed_amounts() {
    let library = library();
    let options = CopyOptions {
        retire_original: true,
        ..changed("16", "5")
    };
    let Ok(BudgetOutput::Copied { id, funds: 4 }) = library.copy(library.admin, options) else {
        panic!("expected a copy with four funds")
    };
    let copy = library.budget(id);
    assert_eq!(copy.description, "Livros 2028");
    assert_eq!(
        (copy.first_day, copy.last_day),
        (date(2028, 1, 1), date(2028, 12, 31))
    );
    assert_eq!(copy.total, Some(amount("1160")));
    // The copy is active and keeps the lock, as Koha copies the whole row.
    assert!(copy.active && copy.locked);
    assert!(!library.budget(library.budget).active);

    let original = library.funds(library.budget);
    let copied = library.funds(id);
    let shape = |funds: &[(String, Option<String>, FundLine)]| -> Vec<(String, Option<String>)> {
        funds
            .iter()
            .map(|(code, parent, _)| (code.clone(), parent.clone()))
            .collect()
    };
    assert_eq!(shape(&copied), shape(&original));
    let amounts: Vec<Amount> = copied
        .iter()
        .map(|(_, _, line)| line.draft.fund.allocated)
        .collect();
    // 333.33 + 16% is 386.6628, cut to 385; 10.50 to 10; a millionth to 0; 143.21 to 140.
    assert_eq!(
        amounts,
        [amount("385"), amount("10"), Amount::ZERO, amount("140")]
    );
    let (_, _, top) = &copied[0];
    let (_, _, before) = &original[0];
    assert_ne!(top.id, before.id);
    let unchanged = |draft: &FundDraft| {
        let mut fund = draft.fund.clone();
        fund.allocated = Amount::ZERO;
        fund.parent = None;
        (fund, draft.owner, draft.users.clone())
    };
    assert_eq!(unchanged(&top.draft), unchanged(&before.draft));
    assert_eq!(
        top.draft.users,
        BTreeSet::from([library.admin, library.clerk])
    );
}

#[test]
fn a_copy_may_set_every_fund_to_zero_while_the_total_changes() {
    let library = library();
    let options = CopyOptions {
        zero_funds: true,
        ..changed("10", "50")
    };
    let Ok(BudgetOutput::Copied { id, .. }) = library.copy(library.admin, options) else {
        panic!("expected a copy")
    };
    assert_eq!(library.budget(id).total, Some(amount("1100")));
    assert!(
        library
            .funds(id)
            .iter()
            .all(|(_, _, line)| line.draft.fund.allocated == Amount::ZERO)
    );
    // The original stays active unless asked.
    assert!(library.budget(library.budget).active);
}

#[test]
fn a_refused_copy_writes_nothing() {
    let library = library();
    let before = library.store.budgets().unwrap();
    // Only `budgets` closes the year (item 15); the writer refuses before the command.
    assert!(matches!(
        library.copy(library.clerk, CopyOptions::default()),
        Err(BudgetsError::Unavailable(_))
    ));
    let backwards = library.store.change_budgets(
        library.admin,
        BudgetCommand::CopyBudget(BudgetCopy {
            from: library.budget,
            description: "Livros 2028".to_owned(),
            first_day: date(2028, 12, 31),
            last_day: date(2028, 1, 1),
            options: CopyOptions::default(),
            send: None,
        }),
    );
    assert_eq!(
        refusal(backwards),
        BudgetChangeRefusal::Copy(CopyRefusal::Budget(BudgetRefusal::LastBeforeFirst))
    );
    let unknown = library.store.change_budgets(
        library.admin,
        BudgetCommand::CopyBudget(BudgetCopy {
            from: BudgetId(99),
            description: "Livros 2028".to_owned(),
            first_day: date(2028, 1, 1),
            last_day: date(2028, 12, 31),
            options: CopyOptions::default(),
            send: None,
        }),
    );
    assert_eq!(
        refusal(unknown),
        BudgetChangeRefusal::UnknownBudget(BudgetId(99))
    );
    assert_eq!(library.store.budgets().unwrap(), before);
}

#[test]
fn a_fund_amount_too_large_undoes_the_whole_copy() {
    let library = library();
    // The largest amount fits the original; ten times it does not. The budget row is
    // written before the funds, so the refusal must undo it too.
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "UPDATE funds SET allocated = ?1 WHERE code = 'PER'",
            [MAX_AMOUNT],
        )
        .unwrap();
    connection
        .execute("UPDATE budgets SET total = NULL", [])
        .unwrap();
    let before = library.store.budgets().unwrap();
    assert_eq!(
        refusal(library.copy(library.admin, changed("900", ""))),
        BudgetChangeRefusal::Copy(CopyRefusal::TooLarge)
    );
    assert_eq!(library.store.budgets().unwrap(), before);
}

#[test]
fn the_audit_log_names_the_copy() {
    let library = library();
    library.copy(library.admin, CopyOptions::default()).unwrap();
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let kind: String = connection
        .query_row(
            "SELECT kind FROM audit_log WHERE kind LIKE 'acquisitions.%' ORDER BY seq DESC",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kind, "acquisitions.copy_budget");
}

/// A double click on "Copy" (item 29; audit of the code, B4): one copy, and the second sending
/// is told which.
#[test]
fn a_copy_sent_twice_is_one_copy() {
    let library = library();
    let send = |word: &str| {
        library.store.change_budgets(
            library.admin,
            BudgetCommand::CopyBudget(BudgetCopy {
                from: library.budget,
                description: "Livros 2028".to_owned(),
                first_day: date(2028, 1, 1),
                last_day: date(2028, 12, 31),
                options: CopyOptions::default(),
                send: Some(SendId::of_terminal(&[word])),
            }),
        )
    };
    let before = library.store.budgets().unwrap().len();
    let Ok(BudgetOutput::Copied { id, .. }) = send("first") else {
        panic!("expected a copy")
    };
    assert_eq!(refusal(send("first")), BudgetChangeRefusal::AlreadySent(id));
    assert_eq!(library.store.budgets().unwrap().len(), before + 1);
    // Another form is another copy.
    send("second").unwrap();
    assert_eq!(library.store.budgets().unwrap().len(), before + 2);
}
