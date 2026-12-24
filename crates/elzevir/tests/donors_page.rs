// SPDX-License-Identifier: GPL-3.0-or-later
//! The donor pages through the running server (docs/specs/acquisitions/gifts.md, items 15
//! and 16), with fictitious people.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod gift_entries;
mod running_server;
mod sru_stand_in;

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{header, request, sign_in, start};

const LIST: &str = "/equipe/aquisicao/doadores";
const PASSWORD: &str = "synthetic-password";

/// Someone who keeps gifts and may see patrons, someone who only keeps gifts, someone who
/// does not, and the patron Zebedeu Quintanilha, card FIC100.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let run = |command| store.submit(command).unwrap().wait().unwrap();
    for (login, permissions) in [
        ("both", vec![Permission::Gifts, Permission::SeePatrons]),
        ("gifts", vec![Permission::Gifts]),
        ("cat", vec![Permission::Cataloguing]),
    ] {
        run(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: permissions
                .into_iter()
                .chain([Permission::StaffInterface])
                .collect(),
        }));
    }
    run(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
        NamedCode {
            table: CodeTable::Branch,
            code: "B1".to_owned(),
            name: "Central".to_owned(),
        },
    ])));
    let created = run(WriteCommand::Patrons(PatronCommand::ChangeCategory(
        CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        },
    )));
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = created else {
        panic!("no category");
    };
    run(WriteCommand::Patrons(PatronCommand::Add(Box::new(
        PatronFields {
            external_id: None,
            cardnumber: "FIC100".to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: Some("Zebedeu".to_owned()),
            preferred_name: None,
            cpf: None,
            date_of_birth: None,
            email: Some("zebedeu@example.org".to_owned()),
            second_email: None,
            phone: None,
            mobile_number: None,
            address: Some("Rua das Flores, 1".to_owned()),
            branch: store.codes().unwrap().branches.first().unwrap().id,
            category,
            enrolled: date(2026, 1, 1),
            expires: Some(date(2099, 1, 1)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        },
    ))));
    store.shutdown().unwrap();
}

/// Names a circulation policy, which every Item needs.
fn with_policy(data: &Path, name: &str) {
    let policy = NamedCode {
        table: CodeTable::ItemType,
        code: "LIV".to_owned(),
        name: name.to_owned(),
    };
    run_on(data, CatalogCommand::NameCodes(vec![policy]));
}

/// Stores `record` in the library of `data`.
fn with_record(data: &Path, record: elzevir_app::catalog::NewRecord) {
    run_on(data, CatalogCommand::AddRecord(Box::new(record)));
}

fn run_on(data: &Path, command: CatalogCommand) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let command = WriteCommand::Catalog(command);
    store.submit(command).unwrap().wait().unwrap();
    store.shutdown().unwrap();
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let encoded = |text: &str| {
        text.bytes().fold(String::new(), |mut encoded, byte| {
            write!(encoded, "%{byte:02X}").unwrap();
            encoded
        })
    };
    fields
        .iter()
        .map(|(name, value)| format!("{name}={}", encoded(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// One signed-in member of the staff.
struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn sign_in(address: SocketAddr, login: &str) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, path: &str, fields: &[(&str, &str)]) -> String {
        let mut fields = fields.to_vec();
        fields.push(("csrf", &self.csrf));
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        request(self.address, "POST", path, &headers, &encoded(&fields))
    }

    /// Registers a person and returns the page.
    fn add(&self, name: &str) -> String {
        let done = self.post(
            &format!("{LIST}/novo"),
            &[("kind", "person"), ("name", name)],
        );
        assert_status(&done, 303);
        header(&done, "location")
            .unwrap()
            .split('?')
            .next()
            .unwrap()
            .to_owned()
    }
}

#[test]
fn a_donor_is_registered_changed_erased_and_deleted_on_the_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    let empty = desk.get(LIST);
    assert!(empty.contains("There are no donors yet"), "{empty}");
    let form = desk.get(&format!("{LIST}/novo"));
    assert_status(&form, 200);
    assert!(form.contains("Do not write the number of an identity document"));

    // What was typed stays on a refusal, and the field to correct is marked.
    let refused = desk.post(
        &format!("{LIST}/novo"),
        &[
            ("kind", "institution"),
            ("name", "Escola Fictícia"),
            ("email", "sem arroba"),
        ],
    );
    assert_status(&refused, 422);
    assert!(refused.contains("Escola Fictícia"));
    assert!(refused.contains(r#"value="institution" checked"#));
    assert!(refused.contains(r#"value="sem arroba" maxlength="254" inputmode="email" autocomplete="off" aria-invalid="true" autofocus"#));

    let page = desk.add("Ágata Fictícia");
    let shown = desk.get(&format!("{page}?salvo=1"));
    assert!(shown.contains("The donor was saved."), "{shown}");
    let edited = desk.post(
        &page,
        &[
            ("row_version", "1"),
            ("kind", "person"),
            ("name", "Ágata Fictícia"),
            ("phone", "1133330000"),
        ],
    );
    assert_status(&edited, 303);
    let stale = desk.post(
        &page,
        &[("row_version", "1"), ("kind", "person"), ("name", "Outra")],
    );
    assert_status(&stale, 422);
    assert!(stale.contains("changed by someone else"), "{stale}");
    assert!(stale.contains(r#"value="Outra""#));
    assert!(stale.contains(r#"name="row_version" value="1""#));

    // A second donor with the name asks first, and points to the first.
    let twice = [("kind", "person"), ("name", "agata ficticia")];
    let asked = desk.post(&format!("{LIST}/novo"), &twice);
    assert_status(&asked, 422);
    assert!(asked.contains("Register anyway"), "{asked}");
    assert!(asked.contains(&format!(r#"<a href="{page}">Open that donor</a>"#)));
    let mut anyway = twice.to_vec();
    anyway.push(("same_name", "1"));
    assert_status(&desk.post(&format!("{LIST}/novo"), &anyway), 303);
    let found = desk.get(&format!("{LIST}?busca=AGATA"));
    assert!(found.contains("2 donors."), "{found}");

    // Erasing needs the box, and leaves only the number.
    let erase = format!("{page}/apagar-dados");
    let unticked = desk.post(&erase, &[("row_version", "2")]);
    assert_status(&unticked, 422);
    assert!(unticked.contains("Nothing was erased"));
    let erased = desk.post(&erase, &[("row_version", "2"), ("confirmed", "1")]);
    assert_status(&erased, 303);
    let after = desk.get(&page);
    assert!(after.contains("Donor 1, data erased"), "{after}");
    assert!(!after.contains("Fictícia") && !after.contains("1133330000"));
    assert!(!after.contains(r#"name="notes""#));
    let history = desk.get(&format!("{page}/historico"));
    assert_status(&history, 200);
    for line in [
        "Donor registered",
        "Donor changed",
        "Data of the donor erased",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
    assert!(!history.contains("gata"));

    let deleted = desk.post(&format!("{page}/apagar"), &[("row_version", "3")]);
    assert_eq!(
        header(&deleted, "location"),
        Some(format!("{LIST}?apagado=1").as_str())
    );
    assert_status(&desk.get(&page), 404);
    let gone = desk.get(&format!("{page}/historico"));
    assert!(gone.contains("Donor number 1, deleted"), "{gone}");
}

#[test]
fn a_patron_who_is_a_donor_is_named_only_to_who_may_see_patrons() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let both = Desk::sign_in(address, "both");
    let gifts = Desk::sign_in(address, "gifts");
    let new = format!("{LIST}/novo");
    let card = |number| [("kind", "person"), ("cardnumber", number)];
    let unknown = both.post(&new, &card("FIC999"));
    assert_status(&unknown, 422);
    assert!(unknown.contains("No patron has this card number"));
    let page = {
        let done = both.post(&new, &card("FIC100"));
        assert_status(&done, 303);
        format!("{LIST}/1")
    };
    let seen = both.get(&page);
    assert!(seen.contains("Zebedeu Quintanilha</a>"), "{seen}");
    assert!(seen.contains(r#"href="/equipe/leitores/1""#));
    // The address and the contacts are read in the record, whose opening is logged.
    assert!(!seen.contains("Rua das Flores") && !seen.contains("zebedeu@example.org"));

    for path in [
        LIST.to_owned(),
        format!("{LIST}?busca=quintanilha"),
        page.clone(),
    ] {
        let withheld = gifts.get(&path);
        assert_status(&withheld, 200);
        assert!(!withheld.contains("Zebedeu"), "{withheld}");
        assert!(!withheld.contains("FIC100"), "{withheld}");
    }
    assert!(
        gifts
            .get(LIST)
            .contains("A patron of the library (donor 1)")
    );
    let own = gifts.get(&page);
    assert!(own.contains(r#"name="notes""#) && !own.contains(r#"name="cardnumber""#));
    let noted = gifts.post(&page, &[("row_version", "1"), ("notes", "Prefere sábado")]);
    assert_status(&noted, 303);
    // A whole form does not write over a patron the operator may not see.
    let whole = [("row_version", "2"), ("kind", "person"), ("name", "Outro")];
    assert_status(&gifts.post(&page, &whole), 422);
    let kept = both.get(&page);
    assert!(kept.contains("Prefere sábado") && kept.contains("Zebedeu"));
}

#[test]
fn the_pages_need_the_gifts_permission_and_the_hub_leads_to_them() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let gifts = Desk::sign_in(address, "gifts");
    let hub = gifts.get("/equipe/modulo/aquisicoes");
    assert!(hub.contains(&format!(r#"href="{LIST}""#)), "{hub}");
    let cat = Desk::sign_in(address, "cat");
    for path in [LIST.to_owned(), format!("{LIST}/novo"), format!("{LIST}/1")] {
        assert_status(&cat.get(&path), 403);
    }
    let new = format!("{LIST}/novo");
    assert_status(&cat.post(&new, &[("kind", "person"), ("name", "Ana")]), 403);
    let forged = Desk {
        csrf: "forged".to_owned(),
        ..gifts
    };
    assert_status(
        &forged.post(&new, &[("kind", "person"), ("name", "Ana")]),
        403,
    );
    assert!(forged.get(LIST).contains("There are no donors yet"));
}

#[test]
fn a_long_list_has_pages_and_a_page_past_the_end_shows_the_last() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    for number in 1..=51 {
        desk.add(&format!("Doadora {number:02}"));
    }
    let first = desk.get(&format!("{LIST}?busca=doadora"));
    assert!(first.contains("51 donors. Page 1 of 2."), "{first}");
    assert!(first.contains("Doadora 50") && !first.contains("Doadora 51"));
    assert!(first.contains("?busca=doadora&#38;pagina=2") || first.contains("&amp;pagina=2"));
    for page in ["2", "9"] {
        let last = desk.get(&format!("{LIST}?busca=doadora&pagina={page}"));
        assert!(last.contains("Page 2 of 2."), "{last}");
        assert!(last.contains("Doadora 51") && !last.contains("Doadora 50"));
    }
}
