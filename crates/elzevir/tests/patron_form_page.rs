// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's patron form on the desk form and on the portal, through the running server
//! (docs/specs/circulation/patron-form.md).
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
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const CHOICES: &str = "/equipe/admin/escolhas";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

struct Library {
    branch: i64,
    category: i64,
    patron: PatronId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` edits patrons and the choices; the fictitious patron Bia Souza, card 00012345,
/// has a phone and a staff note. The portal takes registrations.
fn library(data: &Path) -> Library {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::EditPatrons,
                Permission::OperateDesk,
                Permission::CirculationPolicy,
            ]
            .into(),
        }),
    );
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Bia".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: Some("3333-4444".to_owned()),
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 20),
            expires: Some(date(2027, 1, 20)),
            staff_note: Some("Prefere contato por telefone".to_owned()),
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(PASSWORD).unwrap()),
        }),
    );
    store.shutdown().unwrap();
    std::fs::write(
        data.join("elzevir.toml"),
        "[opac]\nself_registration = true\nself_registration_category = \"Adulto\"\n",
    )
    .unwrap();
    Library {
        branch: branch.0,
        category: category.0,
        patron,
    }
}

/// Saves the set choice `key` with the boxes of `fields` checked.
fn choose(address: SocketAddr, (session, csrf): (&str, &str), key: &str, fields: &[&str]) {
    let page = request(address, "GET", CHOICES, session, "");
    let version = between(&page, "name=\"row_version\" value=\"", '"');
    let checked = fields
        .iter()
        .fold(String::new(), |body, name| body + "&value=" + name);
    let saved = request(
        address,
        "POST",
        CHOICES,
        &format!("{session}{FORM}"),
        &format!(
            "csrf={csrf}&row_version={version}&action=save{checked}\
             &choice=circulation.enrolment.{key}"
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
}

/// The `<input>` or `<textarea>` tag of the field `name`, if the page draws it.
fn field<'a>(page: &'a str, name: &str) -> Option<&'a str> {
    let at = page.find(&format!("name=\"{name}\""))?;
    let from = page.get(..at)?.rfind('<')?;
    page.get(from..)?.split_once('>').map(|(tag, _)| tag)
}

fn required(page: &str, name: &str) -> bool {
    field(page, name).unwrap().contains(" required")
}

/// Items 1, 3 and 5: the desk form marks the fields the library requires and refuses an
/// empty one with the reason, keeping what was typed; it leaves out the hidden ones, and
/// saving it keeps what they hold.
#[test]
fn the_desk_form_follows_the_library() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let new = "/equipe/leitores/novo";
    let page = request(address, "GET", new, &staff, "");
    assert!(!required(&page, "email") && field(&page, "staff_note").is_some());

    choose(
        address,
        (&staff, &csrf),
        "patron_required_fields",
        &["email"],
    );
    choose(
        address,
        (&staff, &csrf),
        "patron_hidden_fields",
        &["phone", "staff_note"],
    );
    let choices = request(address, "GET", CHOICES, &staff, "");
    assert!(
        choices.contains("In force: Phone, Staff note, saved by the library"),
        "{choices}"
    );
    let page = request(address, "GET", new, &staff, "");
    assert!(required(&page, "email") && !required(&page, "address"));
    assert_eq!(
        [field(&page, "phone"), field(&page, "staff_note")],
        [None, None]
    );
    let post = |path: &str, version: i64, typed: &str| {
        let body = format!(
            "csrf={csrf}&row_version={version}&op=save&branch={}&category={}&{typed}",
            library.branch, library.category
        );
        request(address, "POST", path, &format!("{staff}{FORM}"), &body)
    };
    let refused = post(new, 0, "cardnumber=2&surname=Lima&first_name=Ana&email=");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("requires an e-mail address"), "{refused}");
    assert!(refused.contains("value=\"Lima\""), "{refused}");

    // The form of a patron on file, sent without the fields it does not show.
    let edit = format!("/equipe/leitores/{}/editar", library.patron.0);
    let page = request(address, "GET", &edit, &staff, "");
    assert!(!page.contains("3333-4444"), "{page}");
    let version = between(&page, "name=\"row_version\" value=\"", '"')
        .parse()
        .unwrap();
    let saved = post(
        &edit,
        version,
        "cardnumber=00012345&surname=Souza&first_name=Bia&cpf=&date_of_birth=&address=\
         &email=bia%40example.org",
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    choose(address, (&staff, &csrf), "patron_hidden_fields", &[]);
    let page = request(address, "GET", &edit, &staff, "");
    assert!(page.contains("value=\"3333-4444\""), "{page}");
    assert!(page.contains("Prefere contato por telefone"), "{page}");
    assert!(page.contains("value=\"bia@example.org\""), "{page}");
    drop(server);
}

/// Items 6 and 7: the registration and the details on the portal follow the same choice.
#[test]
fn the_portal_follows_the_library() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let register = "/conta/cadastro";
    let page = request(address, "GET", register, "", "");
    assert!(required(&page, "first_name") && !required(&page, "phone"));

    choose(
        address,
        (&staff, &csrf),
        "patron_required_fields",
        &["cpf", "phone"],
    );
    choose(
        address,
        (&staff, &csrf),
        "patron_hidden_fields",
        &["first_name", "address"],
    );
    let page = request(address, "GET", register, "", "");
    assert!(required(&page, "phone"));
    assert_eq!(
        [field(&page, "first_name"), field(&page, "address")],
        [None, None]
    );
    let send = |phone: &str| {
        let page = request(address, "GET", register, "", "");
        let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
        request(
            address,
            "POST",
            register,
            &format!("Cookie: {cookie}\r\n{FORM}"),
            &format!(
                "csrf={}&surname=Lima&phone={phone}&branch={}&senha=leitura-segura\
                 &repetir=leitura-segura&site=",
                between(&page, "name=\"csrf\" value=\"", '"'),
                library.branch
            ),
        )
    };
    let refused = send("");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("requires a phone number"), "{refused}");
    let done = send("3333-5555");
    assert!(done.starts_with("HTTP/1.0 200 "), "{done}");

    let page = request(address, "GET", "/conta/entrar", "", "");
    let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
    let signed = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("Cookie: {cookie}\r\n{FORM}"),
        &format!(
            "csrf={}&card=00012345&password={PASSWORD}",
            between(&page, "name=\"csrf\" value=\"", '"')
        ),
    );
    let session = signed
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .starts_with("set-cookie: elzevir_patron=")
                .then(|| between(line, ": ", ';').to_owned())
        })
        .unwrap();
    let reader = format!("Cookie: {session}\r\n");
    let page = request(address, "GET", "/conta/dados", &reader, "");
    assert!(required(&page, "phone") && !required(&page, "email"));
    assert_eq!(field(&page, "address"), None);
    let emptied = request(
        address,
        "POST",
        "/conta/dados",
        &format!("{reader}{FORM}"),
        &format!(
            "csrf={}&surname=Souza&phone=&email=",
            between(&page, "name=\"csrf\" value=\"", '"')
        ),
    );
    assert!(emptied.starts_with("HTTP/1.0 422 "), "{emptied}");
    assert!(emptied.contains("requires a phone number"), "{emptied}");
    drop(server);
}
