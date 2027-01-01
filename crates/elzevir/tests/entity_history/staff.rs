// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a staff account, a staff profile, a branch and a circulation policy
//! (docs/specs/catalog/history.md, section 10; evolution roadmap item W1-15).

use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList};
use elzevir_app::staff::{Permission, StaffId, hash_password, with_split_out};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileId, ProfileName};
use elzevir_domain::catalog::BranchId;

use crate::{assert_status, library, open, request, sign_in, start, submit};

/// What the changes below touched.
struct Ids {
    account: i64,
    profile: i64,
    branch: i64,
    policy: i64,
}

fn row(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

/// A manager of staff who also catalogues, a profile given to the circulation account
/// and then that account disabled, the library's branch renamed and given the reports of
/// that account, and a circulation policy added and renamed.
fn changed(data: &Path) -> Ids {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "boss".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::StaffAccounts,
                    Permission::Cataloguing,
                ]
                .into(),
            ),
        }),
    );
    let account = row(data, "SELECT id FROM staff_accounts WHERE login = 'cir'");
    let branch = row(
        data,
        "SELECT id FROM branches WHERE name = 'Biblioteca Central'",
    );
    let WriteOutput::Profile(saved) = submit(
        &store,
        WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
            profile: None,
            name: ProfileName::new("Balcão").unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
            read: None,
            second_factor: None,
        })),
    ) else {
        panic!("no profile");
    };
    let ProfileId(profile) = saved.created.unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
            profile: Some(ProfileId(profile)),
            name: ProfileName::new("Balcão").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
            read: None,
            second_factor: None,
        })),
    );
    for command in [
        ProfileCommand::Give {
            staff: StaffId(account),
            profile: ProfileId(profile),
        },
        ProfileCommand::SetActive {
            staff: StaffId(account),
            active: false,
        },
    ] {
        submit(&store, WriteCommand::Staff(StaffCommand::Profile(command)));
    }
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Rename {
            entry: RegistryEntry::Branch(BranchId(branch)),
            name: "Biblioteca Norte".to_owned(),
        })),
    );
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::SetReportBranch {
            login: "cir".to_owned(),
            branch,
            grant: true,
        }),
    );
    let WriteOutput::Catalog(CatalogOutput::RegistryChanged(Some(RegistryEntry::Policy(policy)))) =
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Create {
                list: RegistryList::Policies,
                name: "Livros".to_owned(),
            })),
        )
    else {
        panic!("no policy");
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Rename {
            entry: RegistryEntry::Policy(policy),
            name: "Livros gerais".to_owned(),
        })),
    );
    store.shutdown().unwrap();
    Ids {
        account,
        profile,
        branch,
        policy: policy.0,
    }
}

fn assert_says(page: &str, said: &[&str]) {
    assert_status(page, 200);
    for said in said {
        assert!(page.contains(said), "{said}: {page}");
    }
}

#[test]
fn staff_accounts_profiles_branches_and_policies_each_have_a_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let ids = changed(data.path());
    let account = format!("/equipe/admin/perfis/contas/{}/historico", ids.account);
    let profile = format!("/equipe/admin/perfis/{}/historico", ids.profile);
    let branch = format!(
        "/equipe/admin/cadastros/bibliotecas/{}/historico",
        ids.branch
    );
    let policy = format!("/equipe/admin/cadastros/politicas/{}/historico", ids.policy);
    let (server, address) = start(data.path());
    let boss = sign_in(address, "boss");
    let get = |path: &str| request(address, "GET", path, &boss, "");
    assert_says(
        &get(&account),
        &[
            "Staff account cir",
            "4 entries",
            "Account created",
            "Profile given to an account",
            "Account deactivated",
            "cir now sees the loan reports of Biblioteca Norte",
            // The way back is the account's own page.
            &format!("href=\"/equipe/admin/perfis/contas/{}\"", ids.account),
        ],
    );
    assert_says(
        &get(&profile),
        &[
            "Staff profile Balcão",
            "3 entries",
            // What it allowed at first, and what the second save took away and gave.
            "Profile saved with these permissions: ",
            "Operate the desk: lend, take back and renew",
            "Cataloging",
            "Profile given to an account",
        ],
    );
    assert_says(
        &get(&branch),
        &[
            "Branch Biblioteca Norte",
            "3 entries",
            "Branch added: Biblioteca Central",
            "Renamed to Biblioteca Norte",
            "cir now sees the loan reports of Biblioteca Norte",
            "href=\"/equipe/admin/cadastros\"",
        ],
    );
    assert_says(
        &get(&policy),
        &[
            "Circulation policy Livros gerais",
            "2 entries",
            "Added: Livros",
            "Renamed to Livros gerais",
        ],
    );
    // Their own pages lead to them.
    let profiles = get("/equipe/admin/perfis");
    for link in [&account, &profile] {
        assert!(
            profiles.contains(&format!("href=\"{link}\"")),
            "{link}: {profiles}"
        );
    }
    let registries = get("/equipe/admin/cadastros");
    for link in [&branch, &policy] {
        assert!(
            registries.contains(&format!("href=\"{link}\"")),
            "{link}: {registries}"
        );
    }
    // A cataloguer does not manage staff, and a patrons account does not catalogue.
    let cat = sign_in(address, "cat");
    assert_status(&request(address, "GET", &account, &cat, ""), 403);
    assert_status(&request(address, "GET", &profile, &cat, ""), 403);
    let lei = sign_in(address, "lei");
    assert_status(&request(address, "GET", &branch, &lei, ""), 403);
    assert_status(&request(address, "GET", &policy, &lei, ""), 403);
    drop(server);
}
