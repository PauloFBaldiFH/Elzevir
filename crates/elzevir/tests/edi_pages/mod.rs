// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of vendors, the connections with them and the codes of the library, on their
//! pages (docs/specs/acquisitions/edifact.md, items 23 to 48). Every file is invented.

use std::net::SocketAddr;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::vendors::VendorCommand;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

use super::{Server, assert_status, csrf, library, request, sign_in, start, submit};

mod files;
mod marc;
mod purchases;
mod servers;
#[expect(
    dead_code,
    reason = "the unit tests of the program use the rest of these servers"
)]
#[path = "../vendor_server/mod.rs"]
mod vendor_server;

const MESSAGES: &str = "/equipe/aquisicao/edi";
const CONNECTIONS: &str = "/equipe/aquisicao/edi/conexoes";
const CODES: &str = "/equipe/aquisicao/edi/codigos";
const BOUNDARY: &str = "elzevir-edi-boundary";
/// A response to an order of two lines: one is coming, the other was cancelled.
const RESPONSE: &str = "UNB+UNOC:3+LIV:91+BIB:92+270105:1849+R1'\
    UNH+M1+ORDRSP:D:96A:UN:EAN005'BGM+231+R<1>+4'DTM+137:20270105:102'\
    LIN+1+5'IMD+L+050+:::A <b>casa</b>'QTY+21:2'FTX+LIN++IB:8B:28'RFF+LI:41'\
    LIN+2+2'IMD+L+050+:::O jardim'QTY+21:1'FTX+LIN++OP:8B:28'RFF+LI:42'\
    UNS+S'CNT+2:2'UNT+16+M1'UNZ+1+R1'";

pub(super) struct Person {
    pub(super) address: SocketAddr,
    pub(super) cookie: String,
}

impl Person {
    pub(super) fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.cookie, "")
    }

    /// The token of the session, from a page every account opens.
    fn token(&self) -> String {
        csrf(&self.get("/equipe/minha-senha")).to_owned()
    }

    pub(super) fn post(&self, path: &str, fields: &str) -> String {
        let form = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.cookie
        );
        let body = format!("csrf={}&{fields}", self.token());
        request(self.address, "POST", path, &form, &body)
    }

    pub(super) fn done(&self, path: &str, fields: &str) -> String {
        self.follow(&self.post(path, fields))
    }

    /// The page an answer leads to.
    fn follow(&self, answer: &str) -> String {
        assert_status(answer, 303);
        let to = answer
            .lines()
            .find_map(|line| line.strip_prefix("location: "));
        self.get(to.unwrap())
    }

    fn sends(&self, name: &str, file: &str) -> String {
        self.sends_of(None, name, file)
    }

    /// Sends a file, saying the connection it is of.
    fn sends_of(&self, connection: Option<&str>, name: &str, file: &str) -> String {
        let form = format!(
            "{}Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n",
            self.cookie
        );
        let part = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=");
        let of = connection.map_or_else(String::new, |connection| {
            format!("{part}\"conexao\"\r\n\r\n{connection}\r\n")
        });
        let body = format!(
            "{part}\"csrf\"\r\n\r\n{}\r\n{of}{part}\"arquivo\"; filename=\"{name}\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n{file}\r\n--{BOUNDARY}--\r\n",
            self.token()
        );
        request(self.address, "POST", MESSAGES, &form, &body)
    }
}

/// A library with a vendor, where `all` has every permission and `cir` only works at the desk.
fn buying(data: &std::path::Path, module: bool) -> (Server, Person, Person) {
    library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    submit(
        &store,
        WriteCommand::Vendors(VendorCommand::Add(Vendor {
            name: "Livraria Fictícia".to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::default(),
        })),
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
    if module {
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch("INSERT INTO module_settings VALUES ('edi', 1, 1);")
            .unwrap();
    }
    let (server, address) = start(data);
    let person = |login| Person {
        address,
        cookie: sign_in(address, login),
    };
    (server, person("all"), person("cir"))
}

pub(super) fn says(page: &str, texts: &[&str]) {
    for text in texts {
        assert!(page.contains(text), "{text}\n{page}");
    }
}

/// The version a form of the page was made over.
pub(super) fn version(page: &str) -> &str {
    let from = page.split_once("name=\"versao\" value=\"").unwrap().1;
    from.split_once('"').unwrap().0
}

/// The form of the codes as `page` shows it, with this one for the whole library.
fn codes(page: &str, code: &str) -> String {
    let read = page.split_once("name=\"lido\" value=\"").unwrap().1;
    let read = read.split_once('"').unwrap().0;
    format!("lido={read}&unidade=&codigo={code}&dado_por=14&unidade=1&codigo=&dado_por=14")
}

#[test]
fn a_response_is_received_read_and_dealt_with() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, desk) = buying(data.path(), true);
    says(&all.get("/equipe/modulo/aquisicoes"), &[MESSAGES]);
    says(&all.get(MESSAGES), &["0 messages", "type=\"file\""]);
    assert_status(&desk.get(MESSAGES), 403);
    assert_status(&desk.get(CONNECTIONS), 403);

    // Nobody knows the sender yet.
    let refused = all.sends("resposta.edi", RESPONSE);
    assert_status(&refused, 422);
    says(&refused, &["Nothing was kept.", "LIV"]);

    let new = format!("{CONNECTIONS}/nova");
    let typed = "acao=salvar&descricao=Ficticia&codigo=LIV&dado_por=91&vem=response&ligada=1";
    let refused = all.post(&new, &format!("{typed}&fornecedor="));
    assert_status(&refused, 422);
    says(&refused, &["value=\"LIV\"", "value=\"Ficticia\""]);
    let page = all.done(&new, &format!("{typed}&fornecedor=1"));
    says(&page, &["Connection saved."]);

    // The library has another code: the message may be somebody else's.
    let page = all.get(CODES);
    all.done(CODES, &codes(&page, "OUTRA"));

    let page = all.follow(&all.sends("resposta.edi", RESPONSE));
    says(
        &page,
        &[
            "One message received. It waits below.",
            "Response R&#60;1&#62;",
            "Livraria Fictícia",
        ],
    );
    assert_status(&all.sends("outra.edi", RESPONSE), 422);

    let one = format!("{MESSAGES}/mensagens/1");
    let page = all.get(&one);
    says(
        &page,
        &[
            "It is for the code BIB",
            "2 lines",
            "A &#60;b&#62;casa&#60;/b&#62;",
            "In stock",
            "O jardim",
            "Cancelled",
            "Out of print",
            "Order line 42",
        ],
    );
    let file = all.get(&format!("{one}/arquivo"));
    assert_status(&file, 200);
    says(&file, &[RESPONSE, "edifact-1.edi", "attachment"]);

    let refused = all.post(
        &one,
        &format!("acao=separar&versao={}&motivo=+", version(&page)),
    );
    assert_status(&refused, 422);
    let page = all.done(&one, &format!("acao=feito&versao={}", version(&page)));
    says(&page, &["The message was dealt with.", "Let it wait again"]);
    assert_status(&all.post(&one, "acao=feito&versao=1"), 422);
    let page = all.done(&one, &format!("acao=voltar&versao={}", version(&page)));
    let aside = format!("acao=separar&versao={}&motivo=digitada", version(&page));
    says(&all.done(&one, &aside), &["Set aside: digitada"]);
    says(
        &all.get(&format!("{one}/historico")),
        &["Received", "digitada"],
    );
    assert_status(&all.get(&format!("{MESSAGES}/mensagens/9")), 404);
}

#[test]
fn a_connection_is_changed_and_one_with_no_message_is_removed() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, _) = buying(data.path(), true);
    says(&all.get(CONNECTIONS), &["0 connections"]);
    let typed = "acao=salvar&descricao=Ficticia&fornecedor=1&dado_por=91&vem=response";
    let new = format!("{CONNECTIONS}/nova");
    all.done(&new, &format!("{typed}&codigo=LIV&ligada=1"));
    let taken = all.post(&new, &format!("{typed}&codigo=liv"));
    assert_status(&taken, 422);
    says(&taken, &["Ficticia"]);
    let one = format!("{CONNECTIONS}/1");
    let page = all.get(&one);
    let changed = format!("{typed}&codigo=LIV2&versao={}", version(&page));
    says(&all.done(&one, &changed), &["Connection saved."]);
    // Somebody had it open from before.
    let stale = all.post(&one, &changed);
    assert_status(&stale, 422);
    says(&stale, &["value=\"LIV2\""]);
    says(&all.get(CONNECTIONS), &["LIV2", "Off"]);
    let page = all.get(&one);
    let gone = all.done(&one, &format!("acao=remover&versao={}", version(&page)));
    says(&gone, &["Connection removed.", "0 connections"]);
    assert_status(&all.get(&format!("{one}/historico")), 200);
}

#[test]
fn the_codes_of_the_library_are_one_form() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, _) = buying(data.path(), true);
    let page = all.get(CODES);
    says(&page, &["The whole library", "Central"]);
    let typed = |code: &str| codes(&page, code);
    let refused = all.post(CODES, &typed("A+B"));
    assert_status(&refused, 422);
    says(&refused, &["A B"]);
    says(
        &all.done(CODES, &typed("BIB")),
        &["Codes saved.", "value=\"BIB\""],
    );
    assert_status(&all.post(CODES, &typed("OUTRO")), 422);
    assert_status(&all.get(&format!("{CODES}/historico")), 200);
}

#[test]
fn with_the_module_off_there_is_no_page() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, _) = buying(data.path(), false);
    for path in [MESSAGES, CONNECTIONS, CODES] {
        assert_status(&all.get(path), 404);
    }
    assert!(!all.get("/equipe/modulo/aquisicoes").contains(MESSAGES));
}

/// A basket of the vendor with one title, still open.
const BASKET: &str = "
    INSERT INTO budgets (id, description, first_day, last_day, active, locked)
        VALUES (1, 'Verba', '2026-01-01', '2099-12-31', 1, 0);
    INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
        VALUES (1, 1, 'F1', 'f1', 'Fundo', 100000, 'anyone');
    INSERT INTO baskets (id, vendor_id, name, creator_id, created_on, items_made)
        VALUES (1, 1, 'Livros <1>', 1, '2026-01-05', 'receiving');
    INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, rate,
            list_includes_tax, list_price, discount, tax_rate, retail, replacement, estimated,
            unit, retail_tax_included, retail_tax_excluded, estimated_tax_included,
            estimated_tax_excluded, unit_tax_included, unit_tax_excluded, tax_value, status,
            creator_id, created_on)
        SELECT 1, 1, min(id), 1, 2, 100000000, 1, 1000, 0, 0, 1000, 1000, 1000, 0, 1000, 1000,
            1000, 1000, 0, 0, 0, 'new', 1, '2026-01-05' FROM instances;";

#[test]
fn a_closed_basket_makes_its_order_once_until_it_changes() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, desk) = buying(data.path(), true);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    let basket = "/equipe/aquisicao/cestas/1";
    let make = format!("{basket}/edifact");
    assert!(!all.get(basket).contains("Order by EDIFACT"));
    let refused = all.post(&make, "");
    assert_status(&refused, 422);
    says(&refused, &["No connection that is on takes the orders"]);

    // A connection where nothing comes and only orders go.
    let new = format!("{CONNECTIONS}/nova");
    let typed = "acao=salvar&descricao=Ficticia&fornecedor=1&codigo=LIV&dado_por=91&ligada=1";
    let orders = "numero=name&sequencia=&sublocal=collection";
    let refused = all.post(&new, &format!("{typed}&pedidos=no&{orders}"));
    assert_status(&refused, 422);
    says(&refused, &["<option value=\"name\" selected>"]);
    all.done(&new, &format!("{typed}&pedidos=test&{orders}"));
    says(
        &all.get(&format!("{CONNECTIONS}/1")),
        &[
            "<option value=\"test\" selected>",
            "<option value=\"collection\" selected>",
        ],
    );
    says(
        &all.get(basket),
        &["Order by EDIFACT", "To make the order, close the basket"],
    );
    assert_status(&all.post(&make, ""), 422);

    db.execute_batch(
        "UPDATE baskets SET closed_on = '2026-01-06', row_version = row_version + 1;
         UPDATE order_lines SET status = 'ordered';",
    )
    .unwrap();
    let refused = all.post(&make, "");
    assert_status(&refused, 422);
    says(&refused, &["Fill one in on the codes of the library."]);
    all.done(CODES, &codes(&all.get(CODES), "BIB"));
    assert_status(&desk.post(&make, ""), 403);

    let page = all.done(&make, "");
    says(
        &page,
        &["Order made.", "Order Livros &#60;1&#62;, made on", "A test"],
    );
    let file = all.get(&format!("{make}/1"));
    assert_status(&file, 200);
    says(
        &file,
        &[
            "ordr1-1.CEP",
            "attachment",
            "UNB+UNOC:3+BIB:14+LIV:91+",
            "++ORDERS++++1'",
            "BGM+220+Livros <1>+9'",
            "QTY+21:2'",
        ],
    );
    assert_status(&desk.get(&format!("{make}/1")), 403);
    assert_status(&all.get(&format!("{make}/2")), 404);
    says(&all.done(&make, ""), &["The order was made before"]);

    db.execute_batch("UPDATE order_lines SET quantity = 3;")
        .unwrap();
    says(&all.get(basket), &["Make another order anyway"]);
    let refused = all.post(&make, "");
    assert_status(&refused, 422);
    says(&refused, &["Confirm that you want another one."]);
    says(&all.done(&make, "outro=1"), &["Order made."]);
    says(&all.get(&format!("{make}/2")), &["QTY+21:3'"]);
    says(
        &all.get(&format!("{basket}/historico")),
        &["Order by EDIFACT made"],
    );
}

/// A response to the basket: its line was cancelled, and another is of no order.
const ANSWER: &str = "UNB+UNOC:3+LIV:91+BIB:92+270105:1849+R2'\
    UNH+M1+ORDRSP:D:96A:UN:EAN005'BGM+231+R2+29'\
    LIN+1+2'QTY+21:2'FTX+LIN++OP:8B:28'RFF+LI:1'\
    LIN+2+5'QTY+21:1'RFF+LI:99'\
    UNS+S'CNT+2:2'UNT+12+M1'UNZ+1+R2'";

#[test]
fn a_response_is_looked_over_and_applied_to_the_order() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, _) = buying(data.path(), true);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    db.execute_batch(
        "UPDATE baskets SET closed_on = '2026-01-06'; UPDATE order_lines SET status = 'ordered';",
    )
    .unwrap();
    let typed = "acao=salvar&descricao=Ficticia&codigo=LIV&dado_por=91&vem=response&ligada=1";
    all.done(
        &format!("{CONNECTIONS}/nova"),
        &format!("{typed}&fornecedor=1"),
    );
    all.follow(&all.sends("resposta.edi", ANSWER));
    let one = format!("{MESSAGES}/mensagens/1");
    let page = all.get(&one);
    says(
        &page,
        &[
            "Cancels the order line.",
            "href=\"/equipe/aquisicao/cestas/1\"",
            "Changes nothing: it names no order line",
            "Apply to the orders",
        ],
    );
    let apply = |page: &str| format!("acao=aplicar&versao={}", version(page));
    let page = all.done(&one, &apply(&page));
    says(
        &page,
        &[
            "Response applied to the orders. One order line cancelled.",
            "One line of the response changed nothing.",
            "The response was applied to the orders, and is not applied again.",
        ],
    );
    assert!(!page.contains("value=\"voltar\"") && !page.contains("value=\"aplicar\""));
    let again = all.post(&one, "acao=aplicar&versao=2");
    assert_status(&again, 422);
    says(&again, &["was already applied"]);
    says(
        &all.get("/equipe/aquisicao/cestas/1"),
        &["The vendor said: Cancelled · Out of print"],
    );
    for history in [
        format!("{one}/historico"),
        "/equipe/aquisicao/cestas/1/historico".to_owned(),
    ] {
        says(&all.get(&history), &["Response applied to the orders"]);
    }
}
