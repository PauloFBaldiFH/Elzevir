// SPDX-License-Identifier: GPL-3.0-or-later
//! Only the institution's login for who is linked to it, and the acts that ask again who the
//! person is, through the running server (docs/specs/operations/institutional-login.md, items
//! 33 to 38).

use elzevir_app::catalog::{ItemData, NewInstance, NewItem, NewRecord, RecordItems};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronId;

use super::*;

const CHOICES: &str = "/equipe/admin/escolhas";
const STAFF_ONLY: &str = "staff.accounts.staff_by_institution_only";
const PATRONS_ONLY: &str = "opac.account.patrons_by_institution_only";
const STAFF_DOOR: &str = "/equipe/entrar/1";
const PATRON_DOOR: &str = "/conta/entrar/1";
const OWN: &str = "/equipe/minha-entrada";
const PRIVACY: &str = "/conta/privacidade";

/// What the sign-in at `path` answers to a password kept here.
fn with_password(address: SocketAddr, path: &str, who: &str, password: &str) -> String {
    let mut browser = Browser::new(address);
    let page = browser.get(path);
    between(header(&page, "set-cookie").unwrap(), "", ';').clone_into(&mut browser.cookies);
    let csrf = between(&page, "name=\"csrf\" value=\"", '"');
    browser.post(path, &format!("csrf={csrf}&{who}&password={password}"))
}

/// `login` links their own account to the person of `subject`: their browser.
fn linked(address: SocketAddr, provider: &Provider, login: &str, subject: &str) -> Browser {
    let person = Person::of(address, login);
    let session = person.session.trim_end().trim_start_matches("Cookie: ");
    let mut browser = Browser {
        address,
        cookies: session.to_owned(),
    };
    status(
        &browser.enters(provider, &format!("{OWN}/1/ligar"), subject),
        303,
    );
    let confirm = format!("{STAFF_DOOR}/ligar");
    let page = browser.get(&confirm);
    let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
    let done = browser.post(&confirm, &format!("csrf={csrf}&password={PASSWORD}"));
    status(&done, 303);
    browser
}

fn choose(ana: &Person, choice: &str, action: &str) -> String {
    let fields = format!("row_version=1&choice={choice}&action={action}&value=yes");
    ana.post(CHOICES, &fields)
}

/// One Item that no rule lets lend without an exception, and `exc`, who may open one.
fn an_item_over_the_limit(store: &ElzevirStore) {
    let done = |command| store.submit(command).unwrap().wait().unwrap();
    done(WriteCommand::Staff(StaffCommand::Create {
        login: "exc".to_owned(),
        password_hash: hash_password(PASSWORD).unwrap(),
        permissions: [
            Permission::StaffInterface,
            Permission::OperateDesk,
            Permission::DeskException,
        ]
        .into(),
    }));
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Books"),
    ] {
        done(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            },
        ])));
    }
    let record = NewRecord {
        work_title: "Dom Casmurro".to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: "Dom Casmurro".to_owned(),
            ..NewInstance::default()
        },
    };
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = done(WriteCommand::Catalog(
        CatalogCommand::AddRecord(Box::new(record)),
    )) else {
        panic!("no record");
    };
    for barcode in ["0001", "0002"] {
        done(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem {
                instance,
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    ..ItemData::new("B1", "P1")
                },
            },
        ))));
    }
    done(WriteCommand::Circulation(CirculationCommand::SetRules(
        RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("maxissueqty".to_owned(), Some("0".to_owned())),
                ("issuelength".to_owned(), Some("7".to_owned())),
            ],
        },
    )));
}

#[test]
fn the_password_of_who_is_linked_stops_opening_and_the_emergency_account_enters() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    offered(&ana, &provider);
    let mut rui = linked(address, &provider, "rui", "f3a1");

    // Nobody would have a way in if the provider failed: the choice is not saved.
    let refused = choose(&ana, STAFF_ONLY, "save");
    status(&refused, 422);
    assert!(
        refused.contains("no account is marked as an emergency access"),
        "{refused}"
    );
    let _ = Person::of(address, "rui");
    let account = "/equipe/admin/perfis/contas/1/emergencia";
    status(&ana.post(account, "action=mark"), 303);
    let preview = choose(&ana, STAFF_ONLY, "preview");
    assert!(
        preview.contains("The password of one account, linked to the institution"),
        "{preview}"
    );
    status(&choose(&ana, STAFF_ONLY, "save"), 303);

    // The right password is refused in words, and a wrong one says nothing of the account.
    let only = "enters only by the institution";
    let door = "/equipe/login";
    let right = with_password(address, door, "login=rui", PASSWORD);
    status(&right, 401);
    assert!(right.contains(only), "{right}");
    let wrong = with_password(address, door, "login=rui", "wrong");
    status(&wrong, 401);
    assert!(!wrong.contains(only), "{wrong}");
    // Who has the emergency account and who is not linked go on as before.
    for login in ["ana", "eva"] {
        let _ = Person::of(address, login);
    }

    // "My password" says that it is changed at the institution, and changes nothing here.
    let own = "/equipe/minha-senha";
    let page = ana.get(own);
    assert!(page.contains("name=\"atual\""), "{page}");
    let mut browser = Browser::new(address);
    let way = format!("{STAFF_DOOR}/ir?daqui=1");
    status(&browser.enters(&provider, &way, "f3a1"), 303);
    let page = browser.get(own);
    assert!(
        page.contains("its password is changed there") && !page.contains("name=\"atual\""),
        "{page}"
    );
    let page = browser.get(OWN);
    let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
    let new = "a-new-synthetic-password";
    let sent = format!("csrf={csrf}&atual={PASSWORD}&senha={new}&repetir={new}");
    let kept = browser.post(own, &sent);
    status(&kept, 422);
    assert!(kept.contains("its password is changed there"), "{kept}");

    // The link is now the only way in, so its owner does not undo it.
    let mut browser = Browser::new(address);
    let way = format!("{STAFF_DOOR}/ir?daqui=1");
    status(&browser.enters(&provider, &way, "f3a1"), 303);
    let page = rui.get(OWN);
    let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
    let kept = rui.post(OWN, &format!("csrf={csrf}&provider=1"));
    status(&kept, 409);
    assert!(
        kept.contains("the only way your account enters by"),
        "{kept}"
    );
    // Whoever keeps the accounts does, and the password opens again.
    let undone = ana.post(
        "/equipe/admin/perfis/contas/2/entrada",
        "action=desligar&provider=1",
    );
    status(&undone, 303);
    rui.cookies.clear();
    let _ = Person::of(address, "rui");
}

#[test]
fn an_exception_is_authorized_at_the_provider_with_the_password_typed_now() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library_with(data.path(), an_item_over_the_limit);
    let ana = Person::of(address, "ana");
    offered(&ana, &provider);
    let _exc = linked(address, &provider, "exc", "e5");
    let _eva = linked(address, &provider, "eva", "b7");
    status(
        &ana.post("/equipe/admin/perfis/contas/1/emergencia", "action=mark"),
        303,
    );
    status(&choose(&ana, STAFF_ONLY, "save"), 303);

    let desk = Person::of(address, "desk");
    let record = desk.get("/equipe/leitores/1");
    let branch = between(&record, "name=\"desk\" value=\"", '"').to_owned();
    let lend = |op: &str, more: &str| {
        let fields = format!("op={op}&barcode=&desk={branch}&exception_note=Coursework{more}");
        desk.post("/equipe/leitores/1/circulacao", &fields)
    };
    let way = format!("{STAFF_DOOR}/autorizar");
    let asked = desk.post(
        "/equipe/leitores/1/circulacao",
        &format!("op=lend&barcode=0001&desk={branch}"),
    );
    assert!(
        asked.contains("Authorize by University") && asked.contains(&way),
        "{asked}"
    );
    // The password of who enters only by the provider authorizes nothing either.
    let typed = format!("&authorizer_login=exc&authorizer_password={PASSWORD}");
    let refused = lend("except%3A0001", &typed);
    assert!(
        refused.contains("enters only by the institution") && !refused.contains("Lent until"),
        "{refused}"
    );

    let session = desk.session.trim_end().trim_start_matches("Cookie: ");
    let mut beside = Browser {
        address,
        cookies: session.to_owned(),
    };
    let mut comes = |says: &[(&str, Value)]| beside.comes_by(&provider, &way, STAFF_DOOR, says);
    let before = Timestamp::now().as_second() - 3600;
    for (says, why) in [
        (
            [("sub", json!("e5")), ("auth_time", json!(before))],
            "did not ask for the password again",
        ),
        (
            [("sub", json!("e5")), ("auth_time", Value::Null)],
            "does not say when the password was typed",
        ),
        (
            [("sub", json!("x1")), ("name", json!("Nobody"))],
            "no account of the library is linked",
        ),
        (
            [("sub", json!("b7")), ("name", json!("Eva"))],
            "eva does not have the Desk exceptions permission",
        ),
    ] {
        let page = comes(&says);
        status(&page, 422);
        assert!(page.contains(why), "{why}: {page}");
        let still = lend("except%3A0001", "");
        assert!(!still.contains("Lent until"), "{why}: {still}");
    }

    let page = comes(&[("sub", json!("e5"))]);
    status(&page, 200);
    assert!(
        page.contains("exc authorized the next exception at this desk"),
        "{page}"
    );
    // Their sign-in does not stay at the computer of the desk.
    let leave = format!("8; url={}/leave?client_id=library", provider.issuer);
    assert_eq!(header(&page, "refresh"), Some(leave.as_str()));

    // It is good for one operation, of the desk that asked, which stays signed in.
    let first = lend("except%3A0001", "");
    assert!(first.contains("Lent until"), "{first}");
    let next = lend("except%3A0002", "");
    assert!(!next.contains("Lent until"), "{next}");
    assert!(desk.get("/equipe").contains("desk"));
    let history = Person::of(address, "desk").get("/equipe/leitores/1/historico");
    assert!(history.contains("Authorized by exc."), "{history}");
}

/// Bia and Caio with a password kept here.
fn passwords(store: &ElzevirStore) {
    for patron in [1, 2] {
        let password = PatronCommand::SetPassword {
            patron: PatronId(patron),
            password_hash: Some(hash_password(PASSWORD).unwrap()),
        };
        let sent = store.submit(WriteCommand::Patrons(password));
        sent.unwrap().wait().unwrap();
    }
}

#[test]
fn a_linked_patron_enters_and_confirms_only_at_the_provider() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library_with(data.path(), passwords);
    let ana = Person::of(address, "ana");
    offered(&ana, &provider);
    let offer = "row_version=2&leitores=sim&achar=external_id&campo=matricula";
    status(&ana.post(&format!("{LIST}/1/leitores"), offer), 303);
    status(&choose(&ana, PATRONS_ONLY, "save"), 303);

    // Not linked yet: the password opens, until the first time by the provider.
    let door = "/conta/entrar";
    status(&with_password(address, door, "card=70", PASSWORD), 303);
    let mut bia = Browser::new(address);
    let way = format!("{PATRON_DOOR}/ir?daqui=1");
    status(&bia.comes_by(&provider, &way, PATRON_DOOR, &[]), 303);
    let only = "now opens only by the institution";
    let refused = with_password(address, door, "card=70", PASSWORD);
    status(&refused, 401);
    assert!(refused.contains(only), "{refused}");
    let wrong = with_password(address, door, "card=70", "wrong");
    assert!(!wrong.contains(only), "{wrong}");
    status(&with_password(address, door, "card=71", PASSWORD), 303);

    // Neither act takes the password: both send the patron there.
    let page = bia.get(PRIVACY);
    let to = |act: &str| format!("{PATRON_DOOR}/confirmar?para={act}");
    assert!(!page.contains("type=\"password\""), "{page}");
    assert!(
        page.contains("Confirm that it is you, by University") && page.contains(&to("baixar")),
        "{page}"
    );
    let csrf = between(&page, "name=\"csrf\" value=\"", '"').to_owned();
    let download = format!("{PRIVACY}/exportar");
    let with = format!("csrf={csrf}&senha={PASSWORD}");
    let refused = bia.post(&download, &with);
    assert!(!refused.starts_with("HTTP/1.0 200 "), "{refused}");
    assert!(refused.contains("Confirm at the institution"), "{refused}");

    let there = format!("{}&daqui=1", to("baixar"));
    let before = Timestamp::now().as_second() - 3600;
    for (name, value, code) in [
        ("sub", json!("other"), "outra"),
        ("auth_time", json!(before), "antes"),
        ("auth_time", Value::Null, "sem_hora"),
    ] {
        let came = bia.comes_by(&provider, &there, PATRON_DOOR, &[(name, value)]);
        let back = format!("{PRIVACY}?confirma=baixar&nao={code}#privacy-download-title");
        assert_eq!(header(&came, "location"), Some(back.as_str()));
        let page = bia.get(back.split('#').next().unwrap());
        assert!(page.contains("role=\"alert\""), "{code}: {page}");
        let still = bia.post(&download, &with);
        assert!(!still.starts_with("HTTP/1.0 200 "), "{code}: {still}");
    }

    let came = bia.comes_by(&provider, &there, PATRON_DOOR, &[]);
    let back = format!("{PRIVACY}?confirma=baixar#privacy-download-title");
    assert_eq!(header(&came, "location"), Some(back.as_str()));
    assert!(
        bia.get(PRIVACY)
            .contains("The institution confirmed that it is you")
    );
    // What was confirmed for one act does not do for the other.
    let erase = format!("{PRIVACY}/apagar");
    let other = bia.post(&erase, &format!("csrf={csrf}&confirmo=1"));
    assert!(other.contains("Confirm at the institution"), "{other}");
    let given = bia.post(&download, &format!("csrf={csrf}"));
    status(&given, 200);
    assert!(
        given.contains("Bia") && given.contains("attachment"),
        "{given}"
    );
    let again = bia.post(&download, &format!("csrf={csrf}"));
    assert!(!again.starts_with("HTTP/1.0 200 "), "{again}");

    // The box left blank does not spend the confirmation of the erasure.
    let there = format!("{}&daqui=1", to("apagar"));
    status(&bia.comes_by(&provider, &there, PATRON_DOOR, &[]), 303);
    let blank = bia.post(&erase, &format!("csrf={csrf}"));
    assert!(!blank.starts_with("HTTP/1.0 303 "), "{blank}");
    let sent = bia.post(&erase, &format!("csrf={csrf}&confirmo=1"));
    status(&sent, 303);
    assert!(bia.get(PRIVACY).contains("privacidade/apagar/desistir"));
}
