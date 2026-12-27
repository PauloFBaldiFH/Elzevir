// SPDX-License-Identifier: GPL-3.0-or-later
//! Content warnings, from the file to who reads the record, and the page that explains a
//! field of the form, through the running server (docs/specs/catalog/editing.md, items 69 and
//! 70; marc21-mapping.md, section 1.6; evolution roadmap item W3-09).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogReader as _;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Limits, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const CHOICES: &str = "/equipe/admin/escolhas";
const FORM: &str = "application/x-www-form-urlencoded";
const PASSWORD: &str = "synthetic-password";
const WARNING_FIELD: &str = "technical.cataloging.content_warning_field";
const HELP: &str = "technical.cataloging.field_help_address";

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// The account that catalogs and chooses.
fn account(data: &Path) {
    let store = open(data);
    let permissions = [
        Permission::StaffInterface,
        Permission::Cataloguing,
        Permission::CatalogPolicy,
    ];
    store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "chefe".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: permissions.into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

fn field(tag: [u8; 3], indicators: [u8; 2], text: &str) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: vec![Subfield {
            code: b'a',
            value: text.as_bytes().to_vec(),
        }],
    }
}

/// A fictional record with a warning in `590`, the field its library uses.
fn file() -> Vec<u8> {
    let record = Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: vec![
            field(*b"245", *b"00", "O farol de vidro"),
            field(*b"520", *b"  ", "Dois irmãos e um farol."),
            field(*b"590", *b"  ", "Cenas de afogamento."),
        ],
    };
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    bytes
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    /// Saves the text of a choice, read at its version in the page.
    fn choose(&self, choice: &str, text: &str) -> String {
        let page = self.get(CHOICES);
        let (_, form) = page
            .split_once(&format!("name=\"choice\" value=\"{choice}\""))
            .unwrap_or_else(|| panic!("{choice}: {page}"));
        let (_, rest) = form.split_once("name=\"row_version\" value=\"").unwrap();
        let version = rest.split('"').next().unwrap();
        let headers = format!("{}Content-Type: {FORM}\r\n", self.session);
        let body = format!(
            "csrf={}&choice={choice}&row_version={version}&action=save&value=text&amount={text}",
            self.csrf
        );
        request(self.address, "POST", CHOICES, &headers, &body)
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

#[test]
fn a_warning_in_the_librarys_field_reaches_who_reads_the_record() {
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    {
        let (_server, address) = start(data.path());
        let (session, csrf) = sign_in(address, "chefe", PASSWORD);
        let desk = Desk {
            address,
            session,
            csrf,
        };
        let refused = desk.choose(WARNING_FIELD, "008");
        assert!(has_status(&refused, 422), "{refused}");
        assert!(refused.contains("three digits of a field"), "{refused}");
        assert!(has_status(&desk.choose(WARNING_FIELD, "590"), 303));
    }

    // Two files: as the library chose, and as before it chose.
    let store = open(data.path());
    let options = ImportOptions {
        warning_field: store.warning_field().unwrap(),
        ..ImportOptions::default()
    };
    assert!(options.warning_field.is_some());
    for options in [&options, &ImportOptions::default()] {
        let report = import_marc21(file().as_slice(), &store, options).unwrap();
        assert_eq!((report.read, report.imported), (1, 1), "{report:?}");
    }
    let warned = store
        .content_warnings(&[InstanceId(1), InstanceId(2)])
        .unwrap();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[&InstanceId(1)], ["Cenas de afogamento."]);
    // What came is what leaves.
    let out = export_record(
        &store,
        InstanceId(1),
        RecordFormat::Marc21,
        &Limits::default(),
    )
    .unwrap()
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert_eq!(out.matches("Cenas de afogamento.").count(), 1, "{out}");
    store.shutdown().unwrap();

    let (_server, address) = start(data.path());
    let row = "<span class=\"field-label\">Content warning</span>";
    let page = request(address, "GET", "/record/1", "", "");
    let (before, after) = page.split_once(row).unwrap_or_else(|| panic!("{page}"));
    assert!(after.contains("Cenas de afogamento."), "{page}");
    assert!(!before.contains("Dois irmãos e um farol.</"), "{page}");
    assert!(!request(address, "GET", "/record/2", "", "").contains(row));

    // The search finds its words, and the line of the results says it.
    let deadline = Instant::now() + Duration::from_secs(20);
    let results = loop {
        let results = request(address, "GET", "/search?q=afogamento", "", "");
        if results.contains("opac-hit-warning") || Instant::now() > deadline {
            break results;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(results.matches("opac-hit-warning").count(), 1, "{results}");
    assert!(results.contains("Content warning:</strong> Cenas de afogamento."));

    let (session, _) = sign_in(address, "chefe", PASSWORD);
    let card = request(
        address,
        "GET",
        "/equipe/acervo/instancia/1/resumo?level=work",
        &session,
        "",
    );
    assert!(card.contains("Content warning"), "{card}");
}

#[test]
fn the_term_of_a_field_leads_to_the_page_that_explains_it() {
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (_server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };
    let form = desk.get("/equipe/acervo/nova");
    assert!(
        form.contains("href=\"https://id.loc.gov/ontologies/bibframe/summary\""),
        "{form}"
    );
    assert!(form.contains("<option value=\"content warning\">"));

    let koha = desk.choose(HELP, "https://help.example/%7BMARC%7D?%7BFIELD%7D");
    assert!(has_status(&koha, 422), "{koha}");
    assert!(koha.contains("with only TERM and LANG in braces"), "{koha}");
    let saved = desk.choose(HELP, "https://help.example/%7BLANG%7D/%7BTERM%7D.html");
    assert!(has_status(&saved, 303), "{saved}");
    let form = desk.get("/equipe/acervo/nova");
    assert!(
        form.contains("href=\"https://help.example/en/summary.html\""),
        "{form}"
    );
    // It is out of the way of who goes through the form by Tab.
    let (_, link) = form.split_once("https://help.example/en/summary").unwrap();
    assert!(link.split('>').next().unwrap().contains("tabindex=\"-1\""));
}
