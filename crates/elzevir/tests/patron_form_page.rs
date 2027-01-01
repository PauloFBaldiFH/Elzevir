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
            preferred_name: None,
            second_email: None,
            external_id: None,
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

/// patrons.md, items 58 to 61: saving another category asks what to take from it, saves
/// nothing until answered, and follows the answer or what the library fixed.
#[test]
fn a_change_of_category_asks_what_to_take_from_the_new_one() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    // Fixed ends, so that no date here depends on the day the test runs.
    database
        .execute_batch(
            "INSERT INTO patron_categories (name, enrolment_until) VALUES
                 ('Estudante', '2031-06-30'), ('Docente', '2032-12-31');
             INSERT INTO due_notice_preferences (category_id, kind, digest, email, sms)
                 SELECT id, 'DUE', 0, 1, 0 FROM patron_categories WHERE name = 'Estudante';",
        )
        .unwrap();
    let category = |name: &str| -> i64 {
        database
            .query_row(
                "SELECT id FROM patron_categories WHERE name = ?1",
                [name],
                |row| row.get(0),
            )
            .unwrap()
    };
    let (students, teachers) = (category("Estudante"), category("Docente"));
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let edit = format!("/equipe/leitores/{}/editar", library.patron.0);
    let stored = || -> (String, i64, i64) {
        database
            .query_row(
                "SELECT expires, category_id,
                        (SELECT count(*) FROM due_notice_preferences d
                          WHERE d.patron_id = p.id AND d.kind = 'DUE')
                   FROM patrons p WHERE id = ?1",
                [library.patron.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
    };
    let save = |to: i64, expires: &str, answer: &str| {
        let page = request(address, "GET", &edit, &staff, "");
        let version = between(&page, "name=\"row_version\" value=\"", '"');
        let body = format!(
            "csrf={csrf}&row_version={version}&op=save&branch={}&category={to}\
             &cardnumber=00012345&surname=Souza&first_name=Bia&expires={expires}{answer}",
            library.branch
        );
        request(address, "POST", &edit, &format!("{staff}{FORM}"), &body)
    };

    // Koha's default asks both, with yes proposed; nothing is saved yet.
    let asked = save(students, "2027-01-20", "");
    assert!(asked.starts_with("HTTP/1.0 409 "), "{asked}");
    let expiry = field(&asked, "take_expiry").unwrap();
    assert!(expiry.contains(" checked") && expiry.contains(" autofocus"));
    assert!(field(&asked, "take_notices").unwrap().contains(" checked"));
    assert!(!field(&asked, "cardnumber").unwrap().contains(" autofocus"));
    assert!(asked.contains("End the enrolment on 2031-06-30"), "{asked}");
    assert_eq!(stored(), ("2027-01-20".to_owned(), library.category, 0));

    // An answer about another category asks again.
    let other = format!("&moved_to={students}&take_expiry=1&take_notices=1");
    let again = save(teachers, "2027-01-20", &other);
    assert!(again.starts_with("HTTP/1.0 409 "), "{again}");

    // The boxes are followed: here the date and not the notices, then the notices alone.
    let saved = save(
        teachers,
        "2027-01-20",
        &format!("&moved_to={teachers}&take_expiry=1"),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert_eq!(stored(), ("2032-12-31".to_owned(), teachers, 0));
    // A date typed in the same form stays, with no question about it.
    let asked = save(students, "2029-02-01", "");
    assert_eq!(field(&asked, "take_expiry"), None);
    let saved = save(
        students,
        "2029-02-01",
        &format!("&moved_to={students}&take_notices=1"),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert_eq!(stored(), ("2029-02-01".to_owned(), students, 1));
    let history = format!("/equipe/leitores/{}/historico", library.patron.0);
    let history = request(address, "GET", &history, &staff, "");
    assert!(
        history.contains("Notices, taken from the new category"),
        "{history}"
    );

    // A library that never asks: yes for the date, no for the notices.
    for (key, value) in [
        ("update_expiry_date_on_category_change", "yes"),
        ("update_messaging_prefs_on_category_change", "no"),
    ] {
        choose(address, (&staff, &csrf), key, &[value]);
    }
    let saved = save(teachers, "2029-02-01", "");
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert_eq!(stored(), ("2032-12-31".to_owned(), teachers, 1));
    drop(server);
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

/// Items 11 to 13: the desk form draws the folded fields once, closed under "More fields",
/// with how many are filled in; a required field stays out of it, a refused form opens it,
/// and saving with it closed keeps what the fields hold.
#[test]
fn the_desk_form_folds_the_fields_the_library_chose() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let new = "/equipe/leitores/novo";
    let page = |path: &str| request(address, "GET", path, &staff, "");
    let folded = |page: &str| {
        page.split_once("<details class=\"patron-more\"")
            .map(|(before, rest)| {
                let (inside, after) = rest.split_once("</details>").unwrap();
                (inside.to_owned(), format!("{before}{after}"))
            })
    };
    assert_eq!(folded(&page(new)), None);

    let choose = |key: &str, fields: &[&str]| choose(address, (&staff, &csrf), key, fields);
    let every = [
        "first_name",
        "preferred_name",
        "cpf",
        "external_id",
        "date_of_birth",
        "email",
        "second_email",
        "phone",
        "address",
        "staff_note",
    ];
    choose("patron_folded_fields", &every);
    choose("patron_required_fields", &["email"]);
    let (inside, outside) = folded(&page(new)).unwrap();
    assert!(inside.starts_with('>'), "it starts closed: {inside}");
    assert!(inside.contains("More fields</summary>"), "{inside}");
    for name in every {
        let kept = name != "email";
        assert_eq!(field(&inside, name).is_some(), kept, "{name}: {inside}");
        assert_eq!(field(&outside, name).is_some(), !kept, "{name}: {outside}");
    }
    assert!(field(&outside, "surname").is_some() && required(&outside, "email"));

    // A patron on file: the heading counts the first name, the phone and the note.
    let edit = format!("/equipe/leitores/{}/editar", library.patron.0);
    let (inside, _) = folded(&page(&edit)).unwrap();
    assert!(inside.contains("(3 fields filled in)</span>"), "{inside}");

    let body = format!(
        "csrf={csrf}&row_version=0&op=save&branch={}&category={}&cardnumber=2&surname=Lima\
         &address=Rua+Um&email=",
        library.branch, library.category
    );
    let refused = request(address, "POST", new, &format!("{staff}{FORM}"), &body);
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    let (inside, _) = folded(&refused).unwrap();
    assert!(inside.starts_with(" open>"), "{inside}");
    assert!(inside.contains("(1 field filled in)</span>"), "{inside}");
    assert!(inside.contains("Rua Um"), "{inside}");

    // The portal asks its fields as before.
    choose("patron_hidden_fields", &every);
    choose("patron_required_fields", &[]);
    assert_eq!(
        folded(&page(new)),
        None,
        "a field left out is not folded either"
    );
    drop(server);
}

/// patrons.md, items 53 and 54: the forms say the length of the card numbers once the
/// library chose one, and a scan cut short is refused with what was typed.
#[test]
fn the_forms_say_the_length_of_the_card_numbers() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let new = "/equipe/leitores/novo";
    let record = format!("/equipe/leitores/{}", library.patron.0);
    let page = |path: &str| request(address, "GET", path, &staff, "");
    let choose = |key: &str, length: u32| {
        let version = between(&page(CHOICES), "name=\"row_version\" value=\"", '"').to_owned();
        let body = format!(
            "csrf={csrf}&row_version={version}&action=save&value=number&amount={length}\
             &choice=circulation.enrolment.{key}"
        );
        let saved = request(address, "POST", CHOICES, &format!("{staff}{FORM}"), &body);
        assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    };
    let said = |text: &str| {
        for path in [new, &record] {
            let page = page(path);
            assert_eq!(
                page.contains("The library&#39;s card numbers have")
                    || page.contains("The library's card numbers have"),
                !text.is_empty(),
                "{path}: {page}"
            );
            assert!(page.contains(text), "{path}: {page}");
        }
    };
    said("");
    choose("cardnumber_shortest", 8);
    said("at least 8 characters");
    choose("cardnumber_longest", 10);
    said("from 8 to 10 characters");
    choose("cardnumber_shortest", 0);
    said("at most 10 characters");
    choose("cardnumber_shortest", 10);
    said("have 10 characters");

    let refused = request(
        address,
        "POST",
        new,
        &format!("{staff}{FORM}"),
        &format!(
            "csrf={csrf}&row_version=0&op=save&branch={}&category={}&cardnumber=2000&surname=Lima",
            library.branch, library.category
        ),
    );
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(
        refused.contains("Check that the scan is whole"),
        "{refused}"
    );
    assert!(refused.contains("value=\"2000\""), "{refused}");
    drop(server);
}

/// patrons.md, items 47 and 49: the external identifier on the form, on the record, in the
/// search and in the history, and the refusal of a number another patron has.
#[test]
fn the_external_identifier_is_kept_shown_and_found() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let post = |path: &str, version: &str, typed: &str| {
        let body = format!(
            "csrf={csrf}&row_version={version}&op=save&branch={}&category={}&{typed}",
            library.branch, library.category
        );
        request(address, "POST", path, &format!("{staff}{FORM}"), &body)
    };
    let record = format!("/equipe/leitores/{}", library.patron.0);
    let edit = format!("{record}/editar");
    let page = get(&edit);
    assert!(!required(&page, "external_id"), "{page}");
    assert!(page.contains("External identifier"), "{page}");
    let version = between(&page, "name=\"row_version\" value=\"", '"').to_owned();
    let saved = post(
        &edit,
        &version,
        "cardnumber=00012345&surname=Souza&first_name=Bia&external_id=RA+2026%2F7",
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    let page = get(&record);
    let identification = between(&page, "<dt>External identifier</dt><dd>", '<');
    assert_eq!(identification, "RA 2026/7");
    // One match opens the record or lists it: either way the page names the patron.
    let page = get("/equipe/leitores?q=RA+2026%2F7");
    assert!(page.contains(&record), "{page}");
    let page = get(&format!("{record}/historico"));
    assert!(page.contains("External identifier"), "{page}");

    let new = "/equipe/leitores/novo";
    let person = "cardnumber=2&surname=Lima&first_name=Ana&external_id=";
    let refused = post(new, "0", &format!("{person}RA+2026%2F7"));
    assert!(refused.starts_with("HTTP/1.0 409 "), "{refused}");
    assert!(
        refused.contains("already has this external identifier"),
        "{refused}"
    );
    assert!(refused.contains("value=\"RA 2026/7\""), "{refused}");
    let refused = post(new, "0", &format!("{person}{}", "9".repeat(65)));
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("up to 64 characters"), "{refused}");

    choose(
        address,
        (&staff, &csrf),
        "patron_required_fields",
        &["external_id"],
    );
    let refused = post(new, "0", person);
    assert!(
        refused.contains("requires the external identifier"),
        "{refused}"
    );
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

/// patrons.md, items 63 and 64: the form says the greatest age the library registers beside
/// the date of birth, and who is past it is refused with what was typed.
#[test]
fn the_form_says_the_greatest_age_and_refuses_who_is_past_it() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let new = "/equipe/leitores/novo";
    let page = |path: &str| request(address, "GET", path, &staff, "");
    assert!(!page(new).contains("The library registers people"));

    let version = between(&page(CHOICES), "name=\"row_version\" value=\"", '"').to_owned();
    let chosen = format!(
        "csrf={csrf}&row_version={version}&action=save&value=number&amount=17\
         &choice=circulation.enrolment.patron_age_restriction"
    );
    let saved = request(address, "POST", CHOICES, &format!("{staff}{FORM}"), &chosen);
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    let form = page(new);
    assert!(form.contains("up to 17 years old"), "{form}");
    assert!(form.contains("aria-describedby=\"age-limit\""), "{form}");

    let enrol = |cardnumber: &str, born: &str| {
        let body = format!(
            "csrf={csrf}&row_version=0&op=save&branch={}&category={}&cardnumber={cardnumber}\
             &surname=Lima&date_of_birth={born}",
            library.branch, library.category
        );
        request(address, "POST", new, &format!("{staff}{FORM}"), &body)
    };
    // A birth long past the limit on any day the test runs, and no date at all.
    let refused = enrol("2000", "1950-04-02");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(
        refused.contains("older than the library registers"),
        "{refused}"
    );
    assert!(refused.contains("value=\"1950-04-02\""), "{refused}");
    let taken = enrol("2000", "");
    assert!(taken.starts_with("HTTP/1.0 303 "), "{taken}");
    drop(server);
}

/// docs/specs/circulation/patrons.md, items 68 to 73: the form keeps it, the pages call the
/// person by it, and the search shows the first name only when the library says so.
#[test]
fn the_pages_call_the_person_by_the_preferred_name() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let record = format!("/equipe/leitores/{}", library.patron.0);
    let edit = format!("{record}/editar");
    let page = get(&edit);
    assert!(page.contains("Preferred name"), "{page}");
    let version = between(&page, "name=\"row_version\" value=\"", '"').to_owned();
    let body = format!(
        "csrf={csrf}&row_version={version}&op=save&branch={}&category={}\
         &cardnumber=00012345&surname=Souza&first_name=Jonas&preferred_name=Bia",
        library.branch, library.category
    );
    let saved = request(address, "POST", &edit, &format!("{staff}{FORM}"), &body);
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    let page = get(&edit);
    let shown = field(&page, "preferred_name").unwrap();
    assert!(
        shown.contains("value=\"Bia\"") && !required(&page, "preferred_name"),
        "{shown}"
    );
    let page = get(&record);
    assert!(page.contains("Bia Souza"), "{page}");
    assert!(
        !page.contains("Jonas Souza") && !page.contains("Souza, Jonas"),
        "{page}"
    );
    let registered = between(&page, "<dt>First name</dt><dd>", '<');
    assert_eq!(registered, "Jonas", "in Identification");
    let page = get(&format!("{record}/historico"));
    assert!(page.contains("Preferred name"), "{page}");

    // Either name finds the person.
    let page = get("/equipe/leitores?q=Jonas");
    assert!(page.contains("Souza, Bia"), "{page}");
    assert!(!page.contains("first name: "), "{page}");
    choose(address, (&staff, &csrf), "show_patron_first_name", &["yes"]);
    let page = get("/equipe/leitores?q=Souza");
    assert!(page.contains("<small>first name: Jonas</small>"), "{page}");

    // Left out of the form, it stays and is still used.
    choose(
        address,
        (&staff, &csrf),
        "patron_hidden_fields",
        &["preferred_name"],
    );
    let page = get(&edit);
    assert!(!page.contains("name=\"preferred_name\""), "{page}");
    let next = between(&page, "name=\"row_version\" value=\"", '"');
    let body = body.replace("&preferred_name=Bia", "").replace(
        &format!("row_version={version}&"),
        &format!("row_version={next}&"),
    );
    let saved = request(address, "POST", &edit, &format!("{staff}{FORM}"), &body);
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert!(get(&record).contains("Bia Souza"));
    drop(server);
}

/// docs/specs/circulation/patrons.md, items 75 to 78: the form keeps the second address, the
/// record shows it, and the notices say why they do not go out.
#[test]
fn the_pages_show_the_second_address_and_the_choice_of_the_notices() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let record = format!("/equipe/leitores/{}", library.patron.0);
    let edit = format!("{record}/editar");
    let save = |extra: &str| {
        let page = get(&edit);
        let body = format!(
            "csrf={csrf}&row_version={}&op=save&branch={}&category={}\
             &cardnumber=00012345&surname=Souza&first_name=Ana{extra}",
            between(&page, "name=\"row_version\" value=\"", '"'),
            library.branch,
            library.category
        );
        request(address, "POST", &edit, &format!("{staff}{FORM}"), &body)
    };
    let refused = save("&email=ana%40home.example&second_email=ana");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(
        refused.contains("Give a second e-mail address"),
        "{refused}"
    );
    assert!(
        field(&refused, "second_email")
            .unwrap()
            .contains("value=\"ana\""),
        "{refused}"
    );
    let saved = save("&email=ana%40home.example&second_email=ana%40work.example");
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    let page = get(&record);
    assert!(
        page.contains("Second e-mail") && page.contains("ana@work.example"),
        "{page}"
    );
    assert!(!get(&edit).contains("do not go out"));

    // Without the second address, and with the notices only to it.
    let saved = save("&email=ana%40home.example&second_email=");
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert!(!get(&record).contains("Second e-mail"));
    choose(address, (&staff, &csrf), "notice_email", &["second"]);
    let page = get(&edit);
    assert!(page.contains("to the other e-mail address"), "{page}");
    choose(address, (&staff, &csrf), "notice_email", &["both"]);
    assert!(!get(&edit).contains("do not go out"));

    choose(
        address,
        (&staff, &csrf),
        "patron_required_fields",
        &["second_email"],
    );
    let page = get(&edit);
    assert!(required(&page, "second_email"), "{page}");
    let refused = save("&email=ana%40home.example");
    assert!(
        refused.contains("requires a second e-mail address"),
        "{refused}"
    );
    drop(server);
}

const TEMPLATE: &str = "/equipe/leitores/modelo";

/// The page of the template, its versions, and every field it posts but the buttons.
struct Template<'a> {
    address: SocketAddr,
    staff: &'a str,
}

impl Template<'_> {
    fn page(&self) -> String {
        request(self.address, "GET", TEMPLATE, self.staff, "")
    }

    /// Posts `rows`, as the form writes them, with the versions of `page`.
    fn post(&self, page: &str, rows: &str) -> String {
        let of = |name: &str| between(page, &format!("name=\"{name}\" value=\""), '"').to_owned();
        let body = format!(
            "csrf={}&row_version={}&escolhas={}&{rows}",
            of("csrf"),
            of("row_version"),
            of("escolhas")
        );
        let headers = format!("{}{FORM}", self.staff);
        request(self.address, "POST", TEMPLATE, &headers, &body)
    }
}

/// The places of `names` on `page`, which must be in this order.
fn in_order(page: &str, names: &[&str]) {
    let places: Vec<_> = names
        .iter()
        .map(|name| page.find(&format!("name=\"{name}\"")))
        .collect();
    let all_there = places.iter().all(Option::is_some);
    assert!(all_there && places.is_sorted(), "{names:?} {places:?}");
}

/// Items 15 to 21: the desk form follows the template, and only a new patron gets a
/// starting value.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one template, and every form that follows it"
)]
fn the_desk_form_follows_the_template_of_the_library() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let template = Template {
        address,
        staff: &staff,
    };
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let new = "/equipe/leitores/novo";

    // Before anybody saves, the form is the original one.
    let before = get(new);
    let original = [
        "cardnumber",
        "surname",
        "first_name",
        "preferred_name",
        "cpf",
        "external_id",
        "date_of_birth",
        "email",
        "second_email",
        "phone",
        "address",
        "branch",
        "category",
        "expires",
        "staff_note",
        "history_kept",
    ];
    in_order(&before, &original);
    assert!(field(&before, "cardnumber").unwrap().contains(" autofocus"));
    assert!(!before.contains("patron-section") && !before.contains("patron-field"));
    let page = template.page();
    assert!(
        !page.contains("value=\"original\""),
        "nothing to go back from"
    );

    let rows = "secao=Contato&campo=phone&exigencia=required&rotulo=WhatsApp\
                &ajuda=Com+o+DDD&inicio_valor=(77)+&secao=Quem+%C3%A9&campo=surname\
                &campo=cardnumber&campo=address&exigencia=folded\
                &campo=staff_note&exigencia=optional&inicio_valor=Conferir&acao=salvar";
    let saved = template.post(&page, rows);
    assert_eq!(
        header(&saved, "location"),
        Some("/equipe/leitores/modelo?feito=salvo"),
        "{saved}"
    );

    let page = get(new);
    in_order(
        &page,
        &["phone", "surname", "cardnumber", "staff_note", "first_name"],
    );
    for (text, times) in [
        ("<legend>Contato</legend>", 1),
        ("<label>WhatsApp <input", 1),
        ("id=\"phone-hint\">Com o DDD</p>", 1),
        (" autofocus", before.matches(" autofocus").count()),
    ] {
        assert_eq!(page.matches(text).count(), times, "{text}");
    }
    let phone = field(&page, "phone").unwrap();
    for part in [
        "value=\"(77)\"",
        " required",
        " autofocus",
        "aria-describedby=\"phone-hint\"",
    ] {
        assert!(phone.contains(part), "{part}: {phone}");
    }
    assert!(page.contains(">Conferir</textarea>"));
    let (_, folded) = page.split_once("<details class=\"patron-more\"").unwrap();
    assert!(field(folded, "address").is_some());

    // The choice itself changed, and its screen says so.
    let choices = get(CHOICES);
    let (_, choice) = choices.split_once("patron_required_fields").unwrap();
    assert!(choice.contains("value=\"phone\" checked"), "{choice}");

    // A patron on file holds what they held.
    let edit = get(&format!("/equipe/leitores/{}/editar", library.patron.0));
    assert!(
        field(&edit, "phone")
            .unwrap()
            .contains("value=\"3333-4444\"")
    );
    assert!(!edit.contains("Conferir"));

    // A refusal keeps what was typed, and does not put the starting value back.
    let body = format!(
        "csrf={csrf}&row_version=0&op=save&branch={}&category={}&cardnumber=2&surname=Lima\
         &phone=&staff_note=",
        library.branch, library.category
    );
    let refused = request(address, "POST", new, &format!("{staff}{FORM}"), &body);
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(!refused.contains("(77)") && !refused.contains("Conferir"));

    // The portal takes the name and the help, and no starting value.
    let portal = request(address, "GET", "/conta/cadastro", "", "");
    assert!(portal.contains("<label>WhatsApp"), "{portal}");
    assert!(portal.contains("<small id=\"phone-help\">Com o DDD</small>"));
    assert!(required_and_empty(&portal, "phone"), "{portal}");

    let page = template.page();
    let reset = template.post(&page, "acao=original");
    assert_eq!(
        header(&reset, "location"),
        Some("/equipe/leitores/modelo?feito=original")
    );
    let after = get(new);
    in_order(
        &after,
        &["cardnumber", "surname", "first_name", "phone", "staff_note"],
    );
    assert!(required(&after, "phone"), "the choices stay");
    drop(server);
}

fn required_and_empty(page: &str, name: &str) -> bool {
    let tag = field(page, name).unwrap();
    tag.contains(" required") && tag.contains("value=\"\"")
}

/// Items 17, 22 and 24: the buttons change only the page, a stale page overwrites nothing,
/// and a template that is refused keeps what was typed.
#[test]
fn the_page_of_the_template_writes_only_when_it_is_saved() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (staff, _) = sign_in(address, "ana", PASSWORD);
    let template = Template {
        address,
        staff: &staff,
    };
    let first = template.page();
    assert!(first.contains("data-unsaved=\"false\""));

    let rows = "secao=&campo=cardnumber&campo=surname&campo=phone&exigencia=optional";
    let moved = template.post(&first, &format!("{rows}&acao=campo-sobe/surname"));
    assert!(moved.starts_with("HTTP/1.0 200 "), "{moved}");
    assert!(moved.contains("data-unsaved=\"true\""));
    let button = moved.split("campo-sobe/surname\"").nth(1).unwrap();
    assert!(button.split_once('>').unwrap().0.contains(" autofocus"));
    let added = template.post(&first, &format!("{rows}&secao_nova=Escola&acao=secao-nova"));
    assert!(added.contains("name=\"secao\" value=\"Escola\""), "{added}");
    let kept = template.post(&first, rows);
    assert!(kept.starts_with("HTTP/1.0 200 "), "{kept}");
    assert!(
        template.page().contains("data-unsaved=\"false\""),
        "nothing was written"
    );

    let long = "a".repeat(81);
    let refused = template.post(
        &first,
        &format!("secao=&campo=surname&rotulo={long}&acao=salvar"),
    );
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains(&long) && refused.contains("“Surname”"));

    let named = |name: &str| format!("secao={name}&campo=surname&acao=salvar");
    let saved = template.post(&first, &named("Um"));
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    let stale = template.post(&first, &named("Dois"));
    assert!(stale.starts_with("HTTP/1.0 422 "), "{stale}");
    assert!(stale.contains("meanwhile") && stale.contains("value=\"Dois\""));
    assert!(template.page().contains("value=\"Um\""));

    // The choices changed since the page was read: the template is kept and the page says
    // what was not.
    let now = template.page();
    let demand = "secao=Um&campo=surname&campo=email&exigencia=required&acao=salvar";
    assert!(template.post(&now, demand).starts_with("HTTP/1.0 303 "));
    let other = "secao=Tres&campo=email&exigencia=folded&acao=salvar";
    let fresh = template.page();
    let mixed = fresh.replacen(
        &format!(
            "name=\"escolhas\" value=\"{}\"",
            between(&fresh, "name=\"escolhas\" value=\"", '"')
        ),
        &format!(
            "name=\"escolhas\" value=\"{}\"",
            between(&now, "name=\"escolhas\" value=\"", '"')
        ),
        1,
    );
    let half = template.post(&mixed, other);
    assert!(half.starts_with("HTTP/1.0 422 "), "{half}");
    assert!(
        half.contains("The order, the names and the helps were saved"),
        "{half}"
    );
    assert!(template.page().contains("value=\"Tres\""));

    for bad in ["campo=surname&acao=salvar", "secao=&campo=245&acao=salvar"] {
        assert!(template.post(&first, bad).starts_with("HTTP/1.0 400 "));
    }
    let headers = format!("{staff}{FORM}");
    let forged = request(address, "POST", TEMPLATE, &headers, "csrf=x&acao=salvar");
    assert!(forged.starts_with("HTTP/1.0 403 "), "{forged}");
    drop(server);
}

/// One more category, created before the server starts.
fn category(data: &Path, name: &str) -> i64 {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = CategoryChange::Create {
        name: name.to_owned(),
        enrolment: Enrolment::Months(12),
    };
    let created = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(created)),
    );
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(id))) = created else {
        panic!("no category");
    };
    store.shutdown().unwrap();
    id.0
}

/// Items 25 to 30: a category with its own form, chosen first, with what was typed kept.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one category with its form, and every form that follows it"
)]
fn the_desk_form_follows_the_template_of_the_category() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (adult, school) = (library.category, category(data.path(), "Estudante"));
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let template = Template {
        address,
        staff: &staff,
    };
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let new = "/equipe/leitores/novo";
    assert!(
        !get(new).contains("drawn_for"),
        "no category has a form yet"
    );

    let own = format!("{TEMPLATE}?categoria={school}");
    assert!(template.page().contains(&format!("href=\"{own}\"")));
    assert!(get("/equipe/leitores/categorias").contains(&format!("href=\"{own}\"")));
    let page = get(&own);
    assert!(
        page.contains("uses the Standard form, copied below"),
        "{page}"
    );
    assert!(page.contains("value=\"standard\" selected>As in the Standard (Optional)"));
    let rows = format!(
        "categoria={school}&secao=Escola&campo=date_of_birth&exigencia=required\
         &campo=phone&exigencia=hidden&campo=staff_note&exigencia=standard\
         &inicio_valor=Turma&acao=salvar"
    );
    let saved = template.post(&page, &rows);
    assert_eq!(
        header(&saved, "location"),
        Some(format!("{own}&feito=salvo").as_str()),
        "{saved}"
    );
    assert!(template.page().contains("has its own form"));
    assert!(get(&format!("{TEMPLATE}?categoria=99")).starts_with("HTTP/1.0 404 "));

    // The category comes first; the first one is the Standard form.
    let page = get(new);
    in_order(&page, &["category", "cardnumber", "surname", "phone"]);
    assert!(field(&page, "category").unwrap().contains(" autofocus"));
    assert!(page.contains(&format!("name=\"drawn_for\" value=\"{adult}\"")));
    assert!(!page.contains("Turma"));

    let post = |path: &str, fields: &str| {
        let body = format!("csrf={csrf}&branch={}&{fields}", library.branch);
        request(address, "POST", path, &format!("{staff}{FORM}"), &body)
    };
    let typed = "cardnumber=7&surname=Lima&phone=9999-0000&staff_note=";
    for (op, warned) in [("choose-category", false), ("save", true)] {
        let fields = format!("op={op}&drawn_for={adult}&category={school}&{typed}");
        let chosen = post(new, &fields);
        assert!(chosen.starts_with("HTTP/1.0 200 "), "{chosen}");
        assert_eq!(chosen.contains("Nothing was saved yet"), warned);
        in_order(
            &chosen,
            &["category", "date_of_birth", "staff_note", "cardnumber"],
        );
        assert!(required(&chosen, "date_of_birth"));
        assert!(
            field(&chosen, "date_of_birth")
                .unwrap()
                .contains(" autofocus")
        );
        assert!(field(&chosen, "phone").is_none());
        assert!(chosen.contains("name=\"carried.phone\" value=\"9999-0000\""));
        assert!(chosen.contains(">Turma</textarea>"));
    }
    let back = post(
        new,
        &format!(
            "op=choose-category&drawn_for={school}&category={adult}&cardnumber=7\
             &surname=Lima&carried.phone=9999-0000&staff_note=Turma"
        ),
    );
    assert!(
        field(&back, "phone")
            .unwrap()
            .contains("value=\"9999-0000\"")
    );
    assert!(!back.contains("Turma") && !back.contains("carried."));

    // What the form does not show is not written, and comes back with a refusal.
    let save = |birth: &str| {
        post(
            new,
            &format!(
                "op=save&drawn_for={school}&category={school}&cardnumber=7&surname=Lima\
                 &carried.phone=9999-0000&date_of_birth={birth}"
            ),
        )
    };
    let refused = save("");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("name=\"carried.phone\" value=\"9999-0000\""));
    let saved = save("2012-05-06");
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert!(!get(header(&saved, "location").unwrap()).contains("9999-0000"));

    a_patron_on_file_changes_category(&library, school, &get, &post);

    // The portal registers in a category, and follows its form.
    let page = get(&format!("{TEMPLATE}?categoria={adult}"));
    let rows = format!(
        "categoria={adult}&secao=&campo=phone&exigencia=required&rotulo=WhatsApp&acao=salvar"
    );
    assert!(template.post(&page, &rows).starts_with("HTTP/1.0 303 "));
    let portal = request(address, "GET", "/conta/cadastro", "", "");
    assert!(portal.contains("<label>WhatsApp"), "{portal}");
    assert!(required_and_empty(&portal, "phone"));

    let page = get(&own);
    let reset = template.post(&page, &format!("categoria={school}&acao=original"));
    assert_eq!(
        header(&reset, "location"),
        Some(format!("{own}&feito=original").as_str())
    );
    assert!(get(&own).contains("uses the Standard form, copied below"));
    drop(server);
}

/// Item 29: Bia, who has a phone, goes to the category whose form has none, and back.
fn a_patron_on_file_changes_category(
    library: &Library,
    school: i64,
    get: &dyn Fn(&str) -> String,
    post: &dyn Fn(&str, &str) -> String,
) {
    let edit = format!("/equipe/leitores/{}/editar", library.patron.0);
    let save = |category: i64, fields: &str| {
        let version = between(&get(&edit), "name=\"row_version\" value=\"", '"').to_owned();
        post(
            &edit,
            &format!(
                "op=save&row_version={version}&category={category}&cardnumber=00012345\
                 &surname=Souza&first_name=Bia&date_of_birth=2010-01-01&{fields}"
            ),
        )
    };
    let typed = "phone=3333-5555";
    for (answer, left) in [("keep", "3333-5555"), ("erase", "")] {
        let asked = save(school, typed);
        // As every question of a change of category: nothing was saved yet.
        assert!(asked.starts_with("HTTP/1.0 409 "), "{asked}");
        assert!(asked.contains("does not have: Phone."), "{asked}");
        assert!(field(&asked, "phone").is_none());
        let fields = format!("moved_to={school}&left_out={answer}&carried.{typed}");
        let saved = save(school, &fields);
        assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
        assert!(field(&get(&edit), "phone").is_none(), "out of sight");

        // The form that has the field shows what is on the record before it is saved.
        let asked = save(library.category, "");
        assert!(!asked.contains("does not have"), "{asked}");
        let phone = field(&asked, "phone").unwrap();
        assert!(phone.contains(&format!("value=\"{left}\"")), "{phone}");
        let fields = format!("moved_to={}&phone={left}", library.category);
        let saved = save(library.category, &fields);
        assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    }
}

/// `rui` edits patrons as `ana` does, and may see sensitive data too. "Needs", a field of
/// sensitive data, has "Wheelchair" for the patron.
fn with_sensitive_data(data: &Path, library: &Library) -> i64 {
    use elzevir_app::patron_fields::{FieldChange, FieldKind, PatronFieldSpec};
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "rui".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::EditPatrons,
                Permission::OperateDesk,
                Permission::PatronPrivacy,
                Permission::SensitivePatronData,
            ]
            .into(),
        }),
    );
    let needs = FieldChange::Create(PatronFieldSpec {
        name: "Needs".to_owned(),
        kind: FieldKind::TEXT,
        repeatable: false,
        unique: false,
        required: false,
        categories: Vec::new(),
        opac_shown: false,
        searchable: false,
        printed_on_cards: false,
        purpose: Some("To keep the ground floor free".to_owned()),
    });
    let WriteOutput::Patrons(PatronOutput::FieldChanged(Some(field))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeField(Box::new(needs))),
    ) else {
        panic!("no field");
    };
    store.shutdown().unwrap();
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    database
        .execute(
            "INSERT INTO patron_field_values (patron_id, field_id, text) VALUES (?1, ?2, ?3)",
            rusqlite::params![library.patron.0, field.0, "Wheelchair"],
        )
        .unwrap();
    field.0
}

/// docs/specs/circulation/patron-attributes.md, items 27 to 29 and 32.
#[test]
fn sensitive_data_shows_only_to_who_may_and_asks() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let needs = with_sensitive_data(data.path(), &library);
    let (server, address) = start(data.path());
    let record = format!("/equipe/leitores/{}", library.patron.0);
    let edit = format!("{record}/editar");
    let purpose = "To keep the ground floor free";
    let (ana, rui) = (
        sign_in(address, "ana", PASSWORD),
        sign_in(address, "rui", PASSWORD),
    );
    let get = |who: &(String, String), path: &str| request(address, "GET", path, &who.0, "");
    let post = |who: &(String, String), path: &str, fields: &str| {
        let headers = format!("{}{FORM}", who.0);
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={}&{fields}", who.1),
        )
    };
    let typed = |who: &(String, String), surname: &str, more: &str| {
        let version = between(&get(who, &edit), "name=\"row_version\" value=\"", '"').to_owned();
        let form = format!(
            "row_version={version}&branch={}&category={}&cardnumber=00012345&surname={surname}\
             &first_name=Bia&{more}",
            library.branch, library.category
        );
        post(who, &edit, &form)
    };

    // Nobody sees the value without asking, and who may not see it has nothing to ask with.
    for who in [&ana, &rui] {
        for path in [&record, &edit] {
            let page = get(who, path);
            assert!(!page.contains("Wheelchair"), "{path}: {page}");
            assert!(page.contains("There is a value, covered"), "{path}: {page}");
        }
    }
    let button = format!("name=\"show_field\" value=\"{needs}\"");
    let (of_ana, of_rui) = (get(&ana, &edit), get(&rui, &edit));
    assert!(of_ana.contains(purpose) && !of_ana.contains(&button));
    assert!(of_rui.contains(purpose) && of_rui.contains(&button));
    let save = of_rui.find("name=\"op\" value=\"save\"").unwrap();
    assert!(save < of_rui.find(&button).unwrap(), "Enter saves");
    let refused = typed(&ana, "Souza", &format!("show_field={needs}"));
    assert!(refused.starts_with("HTTP/1.0 403 "), "{refused}");

    // Ana saves without losing it, even if her form says that it was shown.
    let forged = format!("op=save&shown_field={needs}&extra.{needs}.0=Nothing");
    for more in ["op=save", forged.as_str()] {
        let saved = typed(&ana, "Lima", more);
        assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    }

    // Rui asks, sees it with what was typed, and changes it.
    let asked = typed(&rui, "Ramos", &format!("show_field={needs}"));
    assert!(asked.starts_with("HTTP/1.0 200 "), "{asked}");
    let value = field(&asked, &format!("extra.{needs}.0")).unwrap();
    assert!(
        value.contains("value=\"Wheelchair\"") && value.contains(" autofocus"),
        "{value}"
    );
    assert!(
        field(&asked, "surname")
            .unwrap()
            .contains("value=\"Ramos\"")
    );
    assert!(asked.contains(&format!("name=\"shown_field\" value=\"{needs}\"")));
    assert!(get(&rui, &edit).contains("value=\"Lima\""), "not saved yet");
    let changed = format!("op=save&shown_field={needs}&extra.{needs}.0=Cane");
    let saved = typed(&rui, "Lima", &changed);
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");

    // The History says who saw which field, and that it changed once, without any value.
    let history = get(&rui, &format!("{record}/historico"));
    assert_eq!(
        history.matches("Sensitive data shown").count(),
        1,
        "{history}"
    );
    assert_eq!(history.matches("Needs").count(), 2, "{history}");
    assert!(!history.contains("Wheelchair") && !history.contains("Cane"));

    // The mark leaves with the permission and a confirmation.
    let unmark = format!("action=update&id={needs}&name=Needs&kind=text");
    let fields = "/equipe/leitores/campos";
    assert!(post(&ana, fields, &unmark).starts_with("HTTP/1.0 409 "));
    let confirmed = format!("{unmark}&uncover=1");
    assert!(post(&ana, fields, &confirmed).starts_with("HTTP/1.0 403 "));
    assert!(!get(&ana, &record).contains("Cane"));
    assert!(post(&rui, fields, &confirmed).starts_with("HTTP/1.0 303 "));
    assert!(get(&ana, &record).contains("Cane"));
    drop(server);
}

/// The cookie of the patron signed in to the portal.
fn patron_session(address: SocketAddr) -> String {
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
    format!("Cookie: {session}\r\n")
}

/// docs/specs/circulation/patron-attributes.md, items 27 and 28: what the patron reads.
#[test]
fn the_portal_says_what_sensitive_data_is_for() {
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    with_sensitive_data(data.path(), &library);
    let (server, address) = start(data.path());
    let cookie = patron_session(address);
    let page = request(address, "GET", "/conta/privacidade", &cookie, "");
    assert!(
        page.contains("<dt>Needs</dt><dd>To keep the ground floor free</dd>"),
        "{page}"
    );
    assert!(!page.contains("Wheelchair"));
    drop(server);
}

/// Items 21 to 24 of the additional fields: the registry says what a field accepts, the
/// form says it under the field, and only a new value has to fit.
#[test]
fn a_field_says_what_it_accepts_and_an_old_value_stays() {
    const FIELDS: &str = "/equipe/leitores/campos";
    let data = tempfile::tempdir().unwrap();
    let library = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let headers = format!("{staff}{FORM}");
    let post = |path: &str, body: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={csrf}&{body}"),
        )
    };
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let badge = "name=Badge&kind=text&category=0&searchable=1";
    let created = post(FIELDS, &format!("action=create&{badge}"));
    assert!(created.starts_with("HTTP/1.0 303 "), "{created}");
    assert!(!get(FIELDS).contains("does not fit."));
    let page = get("/equipe/leitores/novo");
    let name = page
        .split("name=\"extra.")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .map(|name| format!("extra.{name}"))
        .unwrap();
    let id = name.split('.').nth(1).unwrap().to_owned();
    let described = format!("aria-describedby=\"extra-{id}-format\"");
    assert!(!page.contains(&described), "it takes anything");

    let edit = format!("/equipe/leitores/{}/editar", library.patron.0);
    let save = |value: &str| {
        let page = get(&edit);
        let version = between(&page, "name=\"row_version\" value=\"", '"');
        let body = format!(
            "row_version={version}&op=save&branch={}&category={}&cardnumber=00012345&surname=Lima\
             &{name}={value}",
            library.branch, library.category
        );
        post(&edit, &body)
    };
    let saved = save("A-7");
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");

    // No text has these lengths, and nothing was saved.
    let digits = format!("action=update&id={id}&{badge}&format=digits");
    let refused = post(FIELDS, &format!("{digits}&shortest=6&longest=5"));
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("no value fits these limits"));
    let limited = post(FIELDS, &format!("{digits}&shortest=3&longest=5"));
    assert!(limited.starts_with("HTTP/1.0 303 "), "{limited}");
    let registry = get(FIELDS);
    assert!(registry.contains("1 patron has a value that does not fit."));
    assert!(registry.contains("<option value=\"digits\" selected>"));

    let page = get(&edit);
    assert!(page.contains(&described), "{page}");
    assert!(page.contains(&format!(
        "<small id=\"extra-{id}-format\">Only digits. From 3 to 5 characters.</small>"
    )));
    assert!(page.contains("value=\"A-7\""));
    let saved = save("A-7");
    assert!(saved.starts_with("HTTP/1.0 303 "), "untouched: {saved}");
    let refused = save("A-8");
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("a value that it does not accept"));
    assert!(refused.contains("value=\"A-8\"") && refused.contains(" aria-invalid=\"true\""));
    let saved = save("00123");
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert!(!get(FIELDS).contains("does not fit."));
    drop(server);
}
