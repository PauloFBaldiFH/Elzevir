// SPDX-License-Identifier: GPL-3.0-or-later
//! Books taken to patrons at home, on their pages
//! (docs/specs/circulation/home-delivery.md). Every person is invented.

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::Date;

use super::edi_pages::{Person, says, version};
use super::{Server, assert_status, library, sign_in, start, submit};

const ROUNDS: &str = "/equipe/circulacao/entrega-em-casa";
const HELPERS: &str = "/equipe/circulacao/entrega-em-casa/ajudantes";

/// A library where `vis` only works with the visits and `cir` only at the desk.
fn visiting(data: &std::path::Path) -> (Server, Person, Person, String) {
    let patron = library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "vis".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::HomeDelivery].into(),
        }),
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch("INSERT INTO module_settings VALUES ('home_delivery', 1, 1);")
        .unwrap();
    let (server, address) = start(data);
    let person = |login| Person {
        address,
        cookie: sign_in(address, login),
    };
    let page = format!("/equipe/leitores/{patron}/entrega-em-casa");
    (server, person("vis"), person("cir"), page)
}

fn day(days: i64) -> Date {
    jiff::Zoned::now().date().saturating_add(days.days())
}

#[test]
fn a_patron_agrees_gets_visits_and_leaves_with_everything_erased() {
    let data = tempfile::tempdir().unwrap();
    let (_server, visits, _, one) = visiting(data.path());
    let page = visits.get(&one);
    says(
        &page,
        &[
            "This patron does not get books at home.",
            "Do not write why the patron gets books at home",
            "for 12 months",
        ],
    );
    let plan = "dia=5&semanas=2&materiais=Letra+grande&assuntos=&autores=&observacao=%3Cb%3Eazul";
    let refused = visits.post(&one, &format!("acao=entrar&{plan}"));
    assert_status(&refused, 422);
    says(
        &refused,
        &["mark that they agreed", "Letra grande", "&#60;b&#62;azul"],
    );
    let page = visits.done(&one, &format!("acao=entrar&{plan}&concorda=1"));
    says(
        &page,
        &["The patron gets books at home from now on.", "New visit"],
    );

    let helper = visits.post(HELPERS, "acao=salvar&carteirinha=NOBODY&leva=1");
    assert_status(&helper, 422);
    says(
        &helper,
        &["value=\"NOBODY\"", "Nobody has this card number."],
    );
    says(
        &visits.done(HELPERS, "acao=salvar&carteirinha=000123&leva=1"),
        &["Saved.", "000123", "1 person"],
    );

    let patron = one.split('/').nth(3).unwrap();
    let visit = |days: i64| format!("data={}&parte=morning&escolhe=&leva={patron}", day(days));
    let refused = visits.post(&one, &format!("acao=nova-visita&{}", visit(-90)));
    assert_status(&refused, 422);
    says(&refused, &[&day(-90).to_string()]);
    let page = visits.done(&one, &format!("acao=nova-visita&{}", visit(2)));
    says(&page, &["Visit added.", "Takes: Ana Silva."]);
    says(
        &visits.get(ROUNDS),
        &["1 visit", "Ana Silva", "&#60;b&#62;azul"],
    );
    let later = format!("{ROUNDS}?de={}&ate={}", day(3), day(9));
    says(&visits.get(&later), &["No visit<"]);
    let wrong = format!("{ROUNDS}?de={}&ate={}", day(3), day(1));
    says(&visits.get(&wrong), &["The days were not used."]);

    let of_visit = page.split_once("name=\"visita\"").unwrap().1;
    let change = format!("acao=mudar-visita&visita=1&versao={}", version(of_visit));
    let page = visits.done(&one, &format!("{change}&{}", visit(3)));
    says(&page, &["Saved."]);
    let stale = visits.post(&one, &format!("{change}&{}", visit(4)));
    assert_status(&stale, 422);
    says(&stale, &["somebody else changed it meanwhile"]);

    let trail = visits.get(&format!("{one}/historico"));
    assert_status(&trail, 200);
    says(&trail, &["Ana Silva"]);
    assert!(!trail.contains("azul"), "{trail}");
    assert_status(&visits.get(&format!("{HELPERS}/historico")), 200);

    let page = visits.get(&one);
    let end = format!("acao=encerrar&versao={}", version(&page));
    says(&visits.done(&one, &end), &["with 1 visit ahead."]);
    says(&visits.get(ROUNDS), &["No visit<"]);
}

#[test]
fn only_who_has_the_permission_reaches_it_and_only_with_the_module() {
    let data = tempfile::tempdir().unwrap();
    let (server, visits, desk, one) = visiting(data.path());
    let record = one.trim_end_matches("/entrega-em-casa").to_owned();
    for path in [ROUNDS, HELPERS, &one] {
        assert_status(&desk.get(path), 403);
        assert_status(&visits.get(path), 200);
    }
    // The desk does not even learn that there is such a page.
    assert!(!desk.get(&record).contains("entrega-em-casa"));
    assert_status(&visits.get("/equipe/leitores/999/entrega-em-casa"), 404);
    assert_status(&visits.post(&one, "acao=outra"), 400);

    drop(server);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("UPDATE module_settings SET is_on = 0;")
        .unwrap();
    let (_server, address) = start(data.path());
    let visits = Person {
        address,
        cookie: sign_in(address, "vis"),
    };
    for path in [ROUNDS, HELPERS, &one] {
        assert!(!visits.get(path).starts_with("HTTP/1.1 200"), "{path}");
    }
}
