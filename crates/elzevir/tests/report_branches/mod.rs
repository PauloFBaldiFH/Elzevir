// SPDX-License-Identifier: GPL-3.0-or-later
//! Report branches on the staff account's page (docs/specs/operations/staff-profiles.md,
//! items 31 to 37; reports.md, "Report branches").

use super::{
    Path, Permission, SocketAddr, StaffCommand, WriteCommand, accounts, assert_status, csrf,
    request, sign_in, staff_id, start, submit,
};
use elzevir_app::catalog::CatalogCommand;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// Two branches, and `admin` able to manage staff accounts with circulation too.
fn branches(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for name in ["Central", "Norte"] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }),
        );
    }
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO staff_permissions SELECT id, ?1 FROM staff_accounts WHERE login = 'admin'",
        [Permission::OperateDesk.as_str()],
    )
    .unwrap();
}

fn account_page(address: SocketAddr, cookie: &str, login: &str) -> (String, String) {
    let list = request(address, "GET", "/equipe/admin/perfis", cookie, "");
    let id = staff_id(&list, login);
    let path = format!("/equipe/admin/perfis/contas/{id}");
    let page = request(address, "GET", &path, cookie, "");
    (path, page)
}

fn save(address: SocketAddr, cookie: &str, path: &str, ticked: &[&str], confirm: bool) -> String {
    let page = request(address, "GET", path, cookie, "");
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let branches: Vec<String> = ticked
        .iter()
        .map(|branch| format!("branch={branch}"))
        .collect();
    let branches = branches
        .iter()
        .fold(String::new(), |body, branch| body + "&" + branch);
    let confirm = if confirm { "&confirm=1" } else { "" };
    let body = format!("csrf={}{branches}{confirm}", csrf(&page));
    request(address, "POST", path, &headers, &body)
}

fn branch_id(page: &str, name: &str) -> String {
    let label = page
        .split("<label>")
        .find(|label| label.contains(&format!("> {name}</label>")))
        .unwrap();
    label
        .split_once("value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

#[test]
fn report_branches_are_granted_revoked_with_confirmation_and_never_self_granted() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    branches(dir.path());
    let (_server, address) = start(dir.path());
    let admin = sign_in(address, "admin");
    let cir = sign_in(address, "cir");

    // Without the staff accounts permission: the refusal page, as for the profiles page.
    let (path, page) = account_page(address, &admin, "cir");
    assert_status(&request(address, "GET", &path, &cir, ""), 403);
    assert_status(&page, 200);
    assert!(page.contains("cache-control: no-store"), "{page}");
    assert!(page.contains("Granted now: 0."), "{page}");
    assert!(page.contains("href=\"/equipe/admin/perfis\""), "{page}");
    let (central, norte) = (branch_id(&page, "Central"), branch_id(&page, "Norte"));

    // Before: the open loans page says the account has none and who grants them.
    let loans = request(address, "GET", "/equipe/relatorios/emprestimos", &cir, "");
    assert!(loans.contains("has no report branches"), "{loans}");

    // Granting needs no confirmation.
    let granted = save(address, &admin, &path, &[&central, &norte], false);
    assert_status(&granted, 303);
    assert!(granted.contains("concedidas=2&revogadas=0"), "{granted}");
    let page = request(address, "GET", &path, &admin, "");
    assert!(page.contains("Granted now: 2."), "{page}");
    let loans = request(address, "GET", "/equipe/relatorios/emprestimos", &cir, "");
    assert!(
        loans.contains("You see individual loans and returns at: Central, Norte."),
        "{loans}"
    );

    // Revoking asks first, names the branch, and changes nothing until confirmed.
    let asked = save(address, &admin, &path, &[&central], false);
    assert_status(&asked, 200);
    assert!(asked.contains("Revoke these report branches?"), "{asked}");
    assert!(asked.contains("Norte</p>"), "{asked}");
    assert!(asked.contains("name=\"confirm\" value=\"1\""), "{asked}");
    let page = request(address, "GET", &path, &admin, "");
    assert!(page.contains("Granted now: 2."), "{page}");
    let revoked = save(address, &admin, &path, &[&central], true);
    assert!(revoked.contains("concedidas=0&revogadas=1"), "{revoked}");
    let loans = request(address, "GET", "/equipe/relatorios/emprestimos", &cir, "");
    assert!(loans.contains("at: Central."), "{loans}");

    // The last one goes too, and the pages say so.
    let none = save(address, &admin, &path, &[], true);
    assert!(none.contains("revogadas=1"), "{none}");
    let returns = request(address, "GET", "/equipe/relatorios/devolucoes", &cir, "");
    assert!(returns.contains("has no report branches"), "{returns}");

    // Every grant and revocation is in the account's History, naming who did it (item 35),
    // and that History leads back to the account's page.
    let history = request(address, "GET", &format!("{path}/historico"), &admin, "");
    assert_status(&history, 200);
    for line in [
        "cir now sees the loan reports of Central",
        "cir now sees the loan reports of Norte",
        "cir no longer sees the loan reports of Norte",
        "cir no longer sees the loan reports of Central",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
    assert!(history.contains("admin"), "{history}");
    assert!(history.contains(&format!("href=\"{path}\"")), "{history}");

    // Nobody widens their own access: the page says why and the writer refuses.
    let (own, page) = account_page(address, &admin, "admin");
    assert!(page.contains("This is your own account"), "{page}");
    let refused = save(address, &admin, &own, &[&central], false);
    assert_status(&refused, 409);
    assert!(
        refused.contains("cannot grant a report branch to itself"),
        "{refused}"
    );
    assert!(refused.contains("Granted now: 0."), "{refused}");

    // A forged form without the token, and a form with something else, are refused.
    let headers = format!("{admin}Content-Type: application/x-www-form-urlencoded\r\n");
    let forged = request(
        address,
        "POST",
        &path,
        &headers,
        &format!("csrf=x&branch={central}"),
    );
    assert_status(&forged, 403);
    assert_status(
        &request(address, "POST", &path, &headers, "csrf=x&other=1"),
        400,
    );
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/admin/perfis/contas/99999",
            &admin,
            "",
        ),
        404,
    );
}

#[test]
fn the_command_line_grants_to_anyone_and_an_account_may_revoke_its_own() {
    let dir = tempfile::tempdir().unwrap();
    accounts(dir.path());
    branches(dir.path());
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // No account sends the command line's commands (item 34).
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::SetReportBranch {
            login: "admin".to_owned(),
            branch: 1,
            grant: true,
        }),
    );
    store.shutdown().unwrap();
    let held: i64 = db
        .query_row("SELECT count(*) FROM report_branch_grants", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(held, 1);
    let (_server, address) = start(dir.path());
    let admin = sign_in(address, "admin");
    let (own, page) = account_page(address, &admin, "admin");
    assert!(page.contains("Granted now: 1."), "{page}");
    let revoked = save(address, &admin, &own, &[], true);
    assert!(revoked.contains("revogadas=1"), "{revoked}");
    let held: i64 = db
        .query_row("SELECT count(*) FROM report_branch_grants", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(held, 0);
}
