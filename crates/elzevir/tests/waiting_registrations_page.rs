// SPDX-License-Identifier: GPL-3.0-or-later
//! The registrations made on the OPAC in the list of entries waiting for staff, and
//! accepting one, through the running server
//! (docs/specs/opac/patron-account.md, items 40a to 40c).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{CategoryChange, PatronCommand, PatronOutput};
use elzevir_app::self_registration::{SelfRegistration, SelfRegistrations};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const LIST: &str = "/equipe/leitores/alteracoes";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

struct Library {
    adults: PatronCategoryId,
    waiting: PatronCategoryId,
    /// The patrons who registered, by surname `Souza1`, `Souza2` and so on.
    registered: Vec<PatronId>,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` manages patrons and circulates, `pat` only manages patrons and `cir` only
/// circulates; `registrations` people registered on the OPAC.
fn library(data: &Path, registrations: usize) -> Library {
    std::fs::write(
        data.join("elzevir.toml"),
        "[opac]\nself_registration = true\nself_registration_category = \"Portal\"\n",
    )
    .unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        (
            "ana",
            &[Permission::EditPatrons, Permission::OperateDesk][..],
        ),
        ("pat", &[Permission::EditPatrons]),
        ("cir", &[Permission::OperateDesk]),
        ("lgpd", &[Permission::AnonymizePatrons]),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: permissions
                    .iter()
                    .copied()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let [adults, waiting] = ["Adulto", "Portal"].map(|name| {
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: name.to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        category
    });
    let registered = (1..=registrations)
        .map(|number| {
            store
                .register(SelfRegistration {
                    surname: format!("Souza{number}"),
                    first_name: "Bia".to_owned(),
                    preferred_name: None,
                    date_of_birth: None,
                    email: None,
                    phone: None,
                    address: None,
                    branch,
                    category: waiting,
                    enrolled: date(2026, 12, 5),
                    password_hash: "$argon2id$synthetic".to_owned(),
                    accepted_policy: None,
                })
                .unwrap()
                .unwrap()
                .patron
        })
        .collect();
    store.shutdown().unwrap();
    Library {
        adults,
        waiting,
        registered,
    }
}

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap()
}

fn accept(
    address: SocketAddr,
    session: &str,
    csrf: &str,
    patron: PatronId,
    category: PatronCategoryId,
) -> String {
    request(
        address,
        "POST",
        &format!("/equipe/leitores/{}/autocadastro", patron.0),
        &format!("{session}{FORM}"),
        &format!("csrf={csrf}&pagina=1&category={}", category.0),
    )
}

#[test]
fn staff_find_the_registrations_and_confirm_one() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path(), 3);
    let [first, second, _] = library.registered[..] else {
        panic!("three registrations");
    };
    let (_server, address) = start(data.path());
    let signed = |login| sign_in(address, login, PASSWORD);
    let get = |session: &str, path: &str| request(address, "GET", path, session, "");
    let (ana, csrf) = signed("ana");

    // The counts agree with the list, wherever they show (item 40b), and name nobody.
    let list = get(&ana, LIST);
    assert_eq!(status(&list), "200", "{list}");
    assert_eq!(list.matches("/autocadastro\"").count(), 3, "{list}");
    assert!(list.contains("3 registrations wait."), "{list}");
    let line = format!("<a href=\"{LIST}\">3 registrations from the public catalog</a>");
    let hub = get(&ana, "/equipe/modulo/leitores");
    assert!(hub.contains(&line), "{hub}");
    let home = get(&ana, "/equipe");
    let chip = format!(
        "<a class=\"pending-chip\" href=\"{LIST}\">3 registrations from the public catalog</a>"
    );
    assert!(home.contains(&chip), "{home}");
    assert!(!hub.contains("Souza1") && !home.contains("Souza1"));
    let patrons = get(&ana, "/equipe/leitores");
    assert!(
        patrons.contains("3 registrations from the public catalog wait."),
        "{patrons}"
    );

    // The waiting category is not offered, and none is chosen (item 40c).
    let choices = list
        .split_once("<select name=\"category\"")
        .unwrap()
        .1
        .split_once("</select>")
        .unwrap()
        .0;
    assert!(choices.contains("<option value=\"\">Choose a category</option>"));
    assert!(choices.contains(">Adulto<") && !choices.contains(">Portal<"));

    // Without the token, or with the waiting category, nothing changes.
    let forged = accept(address, &ana, "x", first, library.adults);
    assert_eq!(status(&forged), "403", "{forged}");
    let same = accept(address, &ana, &csrf, first, library.waiting);
    assert_eq!(status(&same), "422", "{same}");
    assert!(same.contains("3 registrations wait."), "{same}");

    // Confirmed, the patron's record opens, ready to lend.
    let done = accept(address, &ana, &csrf, first, library.adults);
    assert_eq!(status(&done), "303", "{done}");
    let record = format!("/equipe/leitores/{}", first.0);
    assert_eq!(
        header(&done, "location"),
        Some(format!("{record}?novo=1").as_str())
    );
    let list = get(&ana, LIST);
    assert!(list.contains("2 registrations wait."), "{list}");
    assert!(!list.contains("Souza1"), "{list}");
    let history = get(&ana, &format!("{record}/historico"));
    assert!(
        history.contains("Registration on the OPAC accepted by staff"),
        "{history}"
    );
    let again = accept(address, &ana, &csrf, first, library.adults);
    assert_eq!(status(&again), "422", "{again}");
    assert!(
        again.contains("someone has already confirmed it"),
        "{again}"
    );

    // An account that does not open records goes to the edit form instead.
    let (pat, csrf) = signed("pat");
    let list = get(&pat, LIST);
    assert!(
        list.contains(&format!("href=\"/equipe/leitores/{}/editar\"", second.0)),
        "{list}"
    );
    let done = accept(address, &pat, &csrf, second, library.adults);
    assert_eq!(
        header(&done, "location"),
        Some(format!("/equipe/leitores/{}/editar?saved=1", second.0).as_str())
    );
    let hub = get(&pat, "/equipe/modulo/leitores");
    assert!(
        hub.contains("1 registration from the public catalog"),
        "{hub}"
    );

    // Circulation alone neither reads nor answers the list, nor counts it.
    let (cir, csrf) = signed("cir");
    assert_eq!(status(&get(&cir, LIST)), "403");
    let refused = accept(address, &cir, &csrf, second, library.adults);
    assert_eq!(status(&refused), "403", "{refused}");
    assert!(!get(&cir, "/equipe").contains("from the public catalog"));

    // Who only anonymizes patrons opens the list for the requests to erase data, and sees
    // no registration there or in a count (item 51).
    let (lgpd, _) = signed("lgpd");
    let list = get(&lgpd, LIST);
    assert_eq!(status(&list), "200", "{list}");
    assert!(list.contains("Requests to erase data"), "{list}");
    assert!(!list.contains("Souza"), "{list}");
    assert!(!list.contains("Requests to change details"), "{list}");
    for page in ["/equipe", "/equipe/modulo/leitores"] {
        let page = get(&lgpd, page);
        assert!(!page.contains("from the public catalog"), "{page}");
    }
}

#[test]
fn a_long_list_is_paged_and_says_its_total() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), 52);
    let (_server, address) = start(data.path());
    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &ana, "");
    let first = get(LIST);
    assert_eq!(first.matches("/autocadastro\"").count(), 50);
    assert!(
        first.contains("Registrations 1 to 50 of 52, the oldest first."),
        "{first}"
    );
    let next = format!("href=\"{LIST}?pagina=2\" rel=\"next\"");
    assert!(first.contains(&next), "{first}");
    let second = get(&format!("{LIST}?pagina=2"));
    assert_eq!(second.matches("/autocadastro\"").count(), 2);
    assert!(second.contains("Registrations 51 to 52 of 52"), "{second}");
    let past = get(&format!("{LIST}?pagina=9"));
    assert!(past.contains("Registrations 51 to 52 of 52"), "{past}");
}

/// The category is marked on its own form, and the list, the portal and the History follow
/// without the server's file and without a restart (patron-account.md, item 35).
#[test]
fn a_category_marked_on_its_form_is_where_new_patrons_wait() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path(), 1);
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[opac]\nself_registration = true\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let (ana, csrf) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str, session: &str| request(address, "GET", path, session, "");
    assert_eq!(status(&get("/conta/cadastro", "")), "404");
    let save = |category: PatronCategoryId, name: &str, more: &str| {
        let saved = request(
            address,
            "POST",
            "/equipe/leitores/categorias",
            &format!("{ana}{FORM}"),
            &format!(
                "csrf={csrf}&action=update&id={}&name={name}&months=12&until=&guarantee=never{more}",
                category.0
            ),
        );
        assert_eq!(status(&saved), "303", "{saved}");
    };
    save(library.waiting, "Portal", "&registration_waits=1");
    let page = get("/equipe/leitores/categorias", &ana);
    let ticked = "name=\"registration_waits\" value=\"1\" checked>";
    assert_eq!(page.matches(ticked).count(), 1, "{page}");
    assert!(get(LIST, &ana).contains("Registrations from the public catalog"));
    let form = get("/conta/cadastro", "");
    assert_eq!(status(&form), "200", "{form}");
    let history = get(
        &format!(
            "/equipe/leitores/categorias/{}/historico",
            library.waiting.0
        ),
        &ana,
    );
    assert!(
        history.contains("Whether who enrols on the OPAC waits in this category changed"),
        "{history}"
    );
    // The mark goes to another category and leaves this one.
    save(library.adults, "Adulto", "&registration_waits=1");
    let page = get("/equipe/leitores/categorias", &ana);
    assert_eq!(page.matches(ticked).count(), 1, "{page}");
    save(library.adults, "Adulto", "");
    assert_eq!(status(&get("/conta/cadastro", "")), "404");
}

#[test]
fn without_self_registration_the_list_has_only_the_requests() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path(), 1);
    std::fs::write(data.path().join("elzevir.toml"), "").unwrap();
    let (_server, address) = start(data.path());
    let (ana, csrf) = sign_in(address, "ana", PASSWORD);
    let list = request(address, "GET", LIST, &ana, "");
    assert_eq!(status(&list), "200", "{list}");
    assert!(
        !list.contains("Registrations from the public catalog"),
        "{list}"
    );
    assert!(list.contains("Requests to change details"), "{list}");
    let [patron] = library.registered[..] else {
        panic!("one registration");
    };
    let refused = accept(address, &ana, &csrf, patron, library.adults);
    assert_eq!(status(&refused), "404", "{refused}");
}
