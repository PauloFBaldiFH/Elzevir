// SPDX-License-Identifier: GPL-3.0-or-later
//! The server of a vendor and the orders of a group, on their pages
//! (docs/specs/acquisitions/edifact.md, items 91 to 99). The server and its files are invented.

use russh::keys::Algorithm;

use super::files::quote;
use super::vendor_server::{Asks, PASSWORD, USER, VendorServer};
use super::*;

const TASKS: &str = "/equipe/admin/tarefas";
const CONNECTION: &str = "descricao=Ficticia&fornecedor=1&codigo=LIV&dado_por=91&ligada=1\
    &vem=quote&pedidos=real&numero=basket&sequencia=&sublocal=&aplica=quote&encomenda=1";

/// A runtime for the server of the vendor, away from the thread of the test.
fn vendor() -> (tokio::runtime::Runtime, VendorServer) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(VendorServer::start(Asks::Password, Algorithm::Ed25519));
    (runtime, server)
}

fn first_policy(db: &rusqlite::Connection) -> String {
    let first = "SELECT name FROM circulation_policies ORDER BY id LIMIT 1";
    db.query_row(first, [], |row| row.get(0)).unwrap()
}

/// The form of the server over what `page` shows.
fn fields(page: &str, port: u16, rest: &str) -> String {
    format!(
        "acao=salvar&versao={}&tipo=sftp&endereco=127.0.0.1&porta={port}&usuario={USER}\
         &por=password&busca=entrada&entrega=%2Fsaida&{rest}",
        version(page)
    )
}

#[test]
fn a_server_is_said_known_by_its_key_and_gives_and_takes_files() {
    let (_runtime, vendor) = vendor();
    let data = tempfile::tempdir().unwrap();
    let (_server, all, desk) = buying(data.path(), true);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    all.done(CODES, &codes(&all.get(CODES), "BIB"));
    let new = format!("{CONNECTIONS}/nova");
    all.done(&new, &format!("acao=salvar&{CONNECTION}"));
    let one = format!("{CONNECTIONS}/1");
    let at = format!("{one}/servidor");
    assert_status(&desk.get(&at), 403);
    says(&all.get(&one), &[&format!("href=\"{at}\"")]);
    let page = all.get(&at);
    says(&page, &["Prefer SFTP", "in the open"]);
    assert!(!page.contains("value=\"tentar\""));

    // What is wrong is told, and what was typed is there, but never the password.
    let wrong = fields(&page, vendor.port, "senha=segredo&chave=").replace("127.0.0.1", "a%2Fb");
    let refused = all.post(&at, &wrong);
    assert_status(&refused, 422);
    says(
        &refused,
        &["Nothing was saved. The address", "value=\"a/b\""],
    );
    assert!(!refused.contains("segredo"));

    let page = all.done(&at, &fields(&page, vendor.port, "senha=outra&chave="));
    says(&page, &["Server saved", "One is saved"]);
    let does = |act: &str| format!("acao={act}&versao={}", version(&all.get(&at)));
    let seen = all.post(&at, &does("tentar"));
    assert_status(&seen, 200);
    says(
        &seen,
        &[&vendor.host_key, "Ask the vendor for the fingerprint"],
    );
    assert!(vendor.shelf.lock().unwrap().came.is_empty());
    let key = vendor.host_key.replace('+', "%2B");
    let page = all.done(&at, &format!("{}&impressao={key}", does("confirmar")));
    says(&page, &["Key confirmed.", &vendor.host_key]);
    says(
        &all.post(&at, &does("tentar")),
        &["did not take the login, the password or the key"],
    );

    // Another password over the same server keeps its key; an empty one keeps the password.
    let typed = format!("senha={PASSWORD}&chave=");
    let older = all.get(&at);
    all.done(&at, &fields(&older, vendor.port, &typed));
    // Who saves over what somebody else changed is told, and nothing is lost.
    let late = fields(&older, vendor.port, "senha=segredo&chave=").replace("entrada", "outra");
    let refused = all.post(&at, &late);
    assert_status(&refused, 422);
    says(
        &refused,
        &[
            "Somebody changed this after you opened the page",
            "value=\"outra\"",
        ],
    );
    assert!(!refused.contains("segredo"));
    all.done(&at, &fields(&all.get(&at), vendor.port, "senha=&chave="));
    let policy = first_policy(&db);
    vendor.put("/entrada/Q1.CEQ", quote(&policy).as_bytes());
    vendor.put("/entrada/corte.CEQ", &quote(&policy).as_bytes()[..90]);
    says(
        &all.post(&at, &does("tentar")),
        &["It works. 2 files wait there"],
    );

    all.post(TASKS, "tarefa=30");
    assert_eq!(
        vendor.names(),
        [
            "/entrada/Q1.EEQ",
            "/entrada/corte.CEQ",
            "/saida/ordr2-1.CEP"
        ]
    );
    says(
        &all.get(&one),
        &[
            "corte.CEQ: the file is not whole",
            "by the server of the vendor",
        ],
    );
    says(
        &all.get("/equipe/aquisicao/cestas/2"),
        &["It went to the vendor on"],
    );
    let history = all.get(&format!("{one}/historico"));
    says(&history, &["Server of the vendor saved: 127.0.0.1"]);
    assert!(!history.contains(PASSWORD));

    // The folder and the server exclude each other, and with the server goes its secret.
    let both = format!(
        "acao=salvar&versao={}&{CONNECTION}&pasta=livraria",
        version(&all.get(&one))
    );
    says(
        &all.post(&one, &both),
        &["by a folder or by the server of the vendor, not both"],
    );
    let secrets = data.path().join("edi-secrets");
    assert_eq!(std::fs::read_dir(&secrets).unwrap().count(), 1);
    all.done(&at, &does("remover"));
    assert_eq!(std::fs::read_dir(&secrets).unwrap().count(), 0);
}

#[test]
fn a_closed_group_makes_the_order_of_each_basket_or_of_none() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, _) = buying(data.path(), true);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    db.execute_batch(
        "UPDATE baskets SET closed_on = '2026-01-06' WHERE id = 1;
         UPDATE order_lines SET status = 'ordered';
         INSERT INTO basket_groups (id, vendor_id, name, closed) VALUES (1, 1, 'Janeiro', 1);
         INSERT INTO basket_group_baskets (basket_id, group_id) VALUES (1, 1);",
    )
    .unwrap();
    let group = "/equipe/aquisicao/grupos/1";
    let action = format!("{group}/edifact");
    assert!(!all.get(group).contains(&action));
    all.done(
        &format!("{CONNECTIONS}/nova"),
        &format!("acao=salvar&{CONNECTION}"),
    );
    says(&all.get(group), &[&action, "Make the EDIFACT orders"]);
    let refused = all.post(&action, "");
    assert_status(&refused, 422);
    says(&refused, &["Basket 1: No order was made."]);
    all.done(CODES, &codes(&all.get(CODES), "BIB"));
    let made = all.post(&action, "");
    assert_status(&made, 200);
    says(&made, &["One order made."]);
    says(
        &all.post(&action, ""),
        &["The orders had been made before, and nothing changed since."],
    );
}
