// SPDX-License-Identifier: GPL-3.0-or-later
//! The rotations on their pages, what a branch sends, and how many Items each branch is for
//! (docs/specs/circulation/rotation.md).

use std::net::SocketAddr;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

use super::{Server, assert_status, csrf, library, request, sign_in, start, submit};

const PLANS: &str = "/equipe/admin/rodizios";
const SENDS: &str = "/equipe/circulacao/rodizio";
const LIMITS: &str = "/equipe/circulacao/limites";

struct Person {
    address: SocketAddr,
    cookie: String,
}

impl Person {
    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.cookie, "")
    }

    fn post(&self, path: &str, fields: &str) -> String {
        let form = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.cookie
        );
        let token = csrf(&self.get("/equipe/circulacao/devolucao")).to_owned();
        let body = format!("csrf={token}&{fields}");
        request(self.address, "POST", path, &form, &body)
    }

    /// Sends the form, which is done, and reads the page it leads to.
    fn done(&self, path: &str, fields: &str) -> String {
        let answer = self.post(path, fields);
        assert_status(&answer, 303);
        let to = answer
            .lines()
            .find_map(|line| line.strip_prefix("location: "));
        self.get(to.unwrap())
    }
}

/// A library of two branches, where `all` keeps the rotations and `cir` only works at the desk.
fn rotating(data: &std::path::Path, module: bool) -> (Server, Person, Person) {
    library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let north = NamedCode {
        table: CodeTable::Branch,
        code: "B2".to_owned(),
        name: "Norte".to_owned(),
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![north])),
    );
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "all".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into(),
        }),
    );
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch("DELETE FROM holds;").unwrap();
    if module {
        db.execute_batch("INSERT INTO module_settings VALUES ('rotation', 1, 1);")
            .unwrap();
    }
    drop(db);
    let (server, address) = start(data);
    let person = |login| Person {
        address,
        cookie: sign_in(address, login),
    };
    (server, person("all"), person("cir"))
}

fn says(page: &str, texts: &[&str]) {
    for text in texts {
        assert!(page.contains(text), "{text}\n{page}");
    }
}

/// The version a form of the page was made over.
fn version(page: &str) -> &str {
    let from = page.split_once("name=\"versao\" value=\"").unwrap().1;
    from.split_once('"').unwrap().0
}

#[test]
fn a_rotation_is_planned_switched_on_and_sends_its_items() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, desk) = rotating(data.path(), true);
    says(&all.get("/equipe/admin"), &[PLANS]);
    says(&all.get("/equipe/modulo/circulacao"), &[SENDS]);
    says(&all.get(PLANS), &["No rotation yet"]);
    assert_status(&desk.get(PLANS), 403);

    let refused = all.post(
        &format!("{PLANS}/novo"),
        "acao=salvar&nome=+&nota=Fictional",
    );
    assert_status(&refused, 422);
    says(
        &refused,
        &["The rotation needs a name", ">Fictional</textarea>"],
    );
    let page = all.done(
        &format!("{PLANS}/novo"),
        "acao=salvar&nome=Large+print&nota=&recomeca=1",
    );
    says(
        &page,
        &[
            "Rotation saved.",
            "Large print",
            "No item on this rotation yet",
        ],
    );

    let one = format!("{PLANS}/1");
    let none = all.post(&one, &format!("acao=ligar&versao={}", version(&page)));
    assert_status(&none, 422);
    says(&none, &["The rotation has no stage yet."]);
    // What was typed comes back with the refusal.
    let stages = |days: &str| {
        format!(
            "acao=etapas&versao={}&etapa=&ordem=2&unidade=1&dias=10&etapa=&ordem=1&unidade=2&dias={days}",
            version(&page)
        )
    };
    let refused = all.post(&one, &stages("x"));
    assert_status(&refused, 422);
    says(&refused, &["Each stage needs its days", "value=\"10\""]);
    let page = all.done(&one, &stages("20"));
    let (north, central) = (page.find("value=\"20\""), page.find("value=\"10\""));
    assert!(north.unwrap() < central.unwrap(), "{page}");
    let page = all.done(&one, &format!("acao=ligar&versao={}", version(&page)));
    says(&page, &["Switch it off"]);

    let added = all.done(&one, "acao=adicionar&codigos=0001%0D%0A0002%0D%0A9999");
    says(
        &added,
        &[
            "2 items added.",
            "<span>2 items</span> · <span data-order>by stage, then by title",
            "No item has these barcodes: 9999.",
            "Did not arrive yet",
        ],
    );
    let list = desk.get(SENDS);
    says(
        &list,
        &["2 items to send", "0001", "To its stage on the rotation"],
    );
    // The desk does not open the plan.
    assert!(!list.contains(PLANS), "{list}");
    let id = list.split_once("name=\"exemplar\" value=\"").unwrap().1;
    let id = id.split_once('"').unwrap().0;
    let sent = desk.post(SENDS, &format!("biblioteca=1&pagina=1&exemplar={id}"));
    assert_status(&sent, 200);
    says(&sent, &["One item sent.", "One item to send"]);
    let nothing = desk.post(SENDS, "biblioteca=1&pagina=1");
    assert_status(&nothing, 422);
    says(&nothing, &["No item was chosen."]);
    says(&all.get(&one), &["On its way"]);
    says(
        &all.get("/equipe/circulacao/transferencias?biblioteca=2"),
        &["To its stage on the rotation", "To send on a rotation"],
    );

    let history = all.get(&format!("{one}/historico"));
    assert_status(&history, 200);
    says(
        &history,
        &[
            "Left with 2 stages",
            "3 items added",
            "Sent on by the rotation",
        ],
    );
    let page = all.get(&one);
    says(&page, &["2 items are on it, and stay where they are."]);
    let list = all.done(&one, &format!("acao=remover&versao={}", version(&page)));
    says(&list, &["Rotation removed.", "No rotation yet"]);
    // Its History stays.
    says(
        &all.get(&format!("{one}/historico")),
        &["Rotation number 1, which no longer exists"],
    );
}

#[test]
fn with_the_module_off_there_is_no_page() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, _) = rotating(data.path(), false);
    for path in [PLANS, SENDS, "/equipe/admin/rodizios/novo"] {
        assert_status(&all.get(path), 404);
    }
    assert!(!all.get("/equipe/admin").contains(PLANS));
    assert!(!all.get("/equipe/circulacao/transferencias").contains(SENDS));
}

#[test]
fn each_branch_is_for_so_many_items_of_a_policy() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, desk) = rotating(data.path(), false);
    let page = all.get(LIMITS);
    says(
        &page,
        &[
            "How many items each branch is for",
            "does not follow these numbers yet",
        ],
    );
    let refused = all.post(LIMITS, "op=items&policy=1&most-1=40&most-2=many");
    assert_status(&refused, 422);
    says(
        &refused,
        &["Write whole numbers from 0 to 1000000", "value=\"40\""],
    );
    let saved = all.post(LIMITS, "op=items&policy=1&most-1=40&most-2=");
    assert_status(&saved, 200);
    says(&saved, &["Numbers saved.", "value=\"40\""]);
    // The limits between branches are another form, and stay as they were.
    says(&saved, &["value=\"1-2\" checked"]);
    assert_status(&desk.post(LIMITS, "op=items&policy=1&most-1=1"), 403);
}
