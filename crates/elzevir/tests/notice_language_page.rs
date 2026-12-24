// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of the library's messages on the screens and on paper, through the running
//! server (docs/specs/circulation/notice-language.md; evolution roadmap item W4-10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{Server, between, header, request, sign_in, start_with};

const PASSWORD: &str = "synthetic-password";
const NOTICES: &str = "/equipe/admin/avisos";
const PRINTS: &str = "/equipe/circulacao/avisos";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const SELECT: &str = "name=\"idioma_avisos\"";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library in English, with `ana` of the staff and the fictitious patron Bia Souza, card
/// 00012345, who has no e-mail address and a printed notice of an enrolment that ends.
fn library(data: &Path, languages: &[Language]) -> PatronId {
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
                Permission::NoticesPolicy,
            ]
            .into(),
        }),
    );
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adult".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            preferred_name: None,
            second_email: None,
            external_id: None,
            cardnumber: "00012345".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Bia".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 20),
            expires: Some(date(2099, 1, 20)),
            staff_note: None,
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
    submit(
        &store,
        WriteCommand::Appearance(AppearanceCommand::Languages {
            languages: OpacLanguages::of(languages).unwrap(),
            selector: LanguageSelector::Both,
            row_version: 1,
        }),
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO notices (patron_id, kind, branch_id, transport, day, created_at, expires)
             VALUES (?1, 'MEMBERSHIP_EXPIRY', ?2, 'print', '2026-12-10',
                     '2026-12-10T10:00:00-03:00[America/Sao_Paulo]', '2099-01-20')",
            [patron.0, branch.0],
        )
        .unwrap();
    patron
}

struct Desk {
    _data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    patron: PatronId,
    staff: String,
    csrf: String,
}

impl Desk {
    fn open(languages: &[Language]) -> Self {
        let data = tempfile::tempdir().unwrap();
        let patron = library(data.path(), languages);
        let (server, address) = start_with(data.path(), &["--lang", "en"]);
        let (staff, csrf) = sign_in(address, "ana", PASSWORD);
        Self {
            _data: data,
            _server: server,
            address,
            patron,
            staff,
            csrf,
        }
    }

    fn get(&self, path: &str, session: &str) -> String {
        let page = request(self.address, "GET", path, session, "");
        assert!(page.starts_with("HTTP/1.0 200 "), "{path}: {page}");
        page
    }

    fn post(&self, path: &str, body: &str) -> String {
        request(
            self.address,
            "POST",
            path,
            &format!("{}{FORM}", self.staff),
            &format!("csrf={}&{body}", self.csrf),
        )
    }

    /// The patron's session on the OPAC, in English.
    fn reader(&self) -> String {
        let page = request(self.address, "GET", "/conta/entrar", "", "");
        let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
        let signed = request(
            self.address,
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

    /// The printed notice waiting: its language, when marked, and its text.
    fn printed(&self) -> (bool, String) {
        let page = self.get(PRINTS, &self.staff);
        let (_, notice) = page
            .split_once("<article class=\"printed-notice\"")
            .unwrap();
        let notice = notice.split_once("</article>").unwrap().0;
        (
            notice.starts_with(" lang=\"pt-BR\">"),
            notice.split_once('>').unwrap().1.to_owned(),
        )
    }
}

#[test]
fn a_library_with_one_language_has_no_choice_to_show() {
    let desk = Desk::open(&[Language::English]);
    let edit = format!("/equipe/leitores/{}/editar", desk.patron.0);
    assert!(!desk.get(&edit, &desk.staff).contains(SELECT));
    assert!(!desk.get("/conta", &desk.reader()).contains(SELECT));
    let texts = desk.get(NOTICES, &desk.staff);
    assert!(!texts.contains("Language of the texts"));
    // A strange address shows the library's texts, and a strange form writes nothing.
    assert!(
        !desk
            .get(&format!("{NOTICES}?idioma=pt-BR"), &desk.staff)
            .contains("name=\"idioma\"")
    );
    let refused = desk.post(
        &format!("{NOTICES}/textos"),
        "kind=MEMBERSHIP_EXPIRY&idioma=pt-BR&subject=S&body=B",
    );
    assert!(refused.starts_with("HTTP/1.0 400 "), "{refused}");
    let refused = desk.post(
        &format!("/equipe/leitores/{}/avisos", desk.patron.0),
        "dias=3&idioma_avisos=pt-BR",
    );
    assert!(refused.starts_with("HTTP/1.0 400 "), "{refused}");
}

/// Items 1, 3 and 4: the patron chooses on the account, the staff see it, and the notice
/// already waiting comes out in that language with its dates.
#[test]
fn the_patron_chooses_the_language_and_the_waiting_notice_follows() {
    let desk = Desk::open(&[Language::English, Language::Portuguese]);
    let (marked, notice) = desk.printed();
    assert!(!marked && notice.contains("ends on 2099-01-20"), "{notice}");

    let reader = desk.reader();
    let account = desk.get("/conta", &reader);
    assert!(account.contains("<option value=\"\" lang=\"en\" selected>English</option>"));
    let token = between(&account, "name=\"csrf\" value=\"", '"').to_owned();
    let ask = |tag: &str| {
        request(
            desk.address,
            "POST",
            "/conta/avisos",
            &format!("{reader}{FORM}"),
            &format!("csrf={token}&dias=3&idioma_avisos={tag}"),
        )
    };
    assert!(ask("xx").starts_with("HTTP/1.0 400 "));
    assert!(ask("pt-BR").starts_with("HTTP/1.0 303 "));
    let chosen = "<option value=\"pt-BR\" lang=\"pt-BR\" selected>Português</option>";
    assert!(desk.get("/conta", &reader).contains(chosen));
    let edit = format!("/equipe/leitores/{}/editar", desk.patron.0);
    assert!(desk.get(&edit, &desk.staff).contains(chosen));
    let (marked, notice) = desk.printed();
    assert!(
        marked && notice.contains("termina em 20/01/2099"),
        "{notice}"
    );
    let history = desk.get(
        &format!("/equipe/leitores/{}/historico", desk.patron.0),
        &desk.staff,
    );
    assert!(history.contains("Language of the messages changed"));

    // Back at the desk to the library's.
    let saved = desk.post(
        &format!("/equipe/leitores/{}/avisos", desk.patron.0),
        "dias=3&idioma_avisos=",
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert!(!desk.printed().0);
}

/// Items 3 and 5: the library's text in its own language goes whole until it is written in
/// the patron's, and each text says where it comes from.
#[test]
fn the_library_writes_the_text_in_each_language() {
    let desk = Desk::open(&[Language::English, Language::Portuguese]);
    let chosen = desk.post(
        &format!("/equipe/leitores/{}/avisos", desk.patron.0),
        "dias=3&idioma_avisos=pt-BR",
    );
    assert!(chosen.starts_with("HTTP/1.0 303 "), "{chosen}");
    let texts = format!("{NOTICES}/textos");
    let written = desk.post(
        &texts,
        "kind=MEMBERSHIP_EXPIRY&subject=Renew&body=Ask+at+window+2+by+%7Bdate%7D.",
    );
    assert!(written.starts_with("HTTP/1.0 303 "), "{written}");
    let (marked, notice) = desk.printed();
    assert!(
        !marked && notice.contains("Ask at window 2 by 2099-01-20."),
        "{notice}"
    );

    let screen = format!("{NOTICES}?idioma=pt-BR");
    let page = desk.get(&screen, &desk.staff);
    assert!(
        page.contains("the text in the library&#39;s language")
            || page.contains("the text in the library's language")
    );
    assert!(
        page.contains("Ask at window 2 by {date}."),
        "offered to be translated"
    );
    // Saved as offered, it is no text of its own.
    let same = desk.post(
        &texts,
        "kind=MEMBERSHIP_EXPIRY&idioma=pt-BR&subject=Renew&body=Ask+at+window+2+by+%7Bdate%7D.",
    );
    assert!(same.starts_with("HTTP/1.0 303 "), "{same}");
    let own_text = || desk.get(&screen, &desk.staff).contains("Remove this text");
    assert!(!own_text());
    let written = desk.post(
        &texts,
        "kind=MEMBERSHIP_EXPIRY&idioma=pt-BR&subject=Renove&body=Pe%C3%A7a+no+guich%C3%AA+2+at%C3%A9+%7Bdate%7D.",
    );
    assert!(written.starts_with("HTTP/1.0 303 "), "{written}");
    assert!(own_text());
    let (marked, notice) = desk.printed();
    assert!(
        marked && notice.contains("Peça no guichê 2 até 20/01/2099."),
        "{notice}"
    );
    assert!(
        desk.get(NOTICES, &desk.staff)
            .contains("Ask at window 2 by {date}.")
    );

    // The preview is of a reader of that language, and says so in the staff's.
    let preview = desk.post(
        &format!("{texts}/previa"),
        "kind=MEMBERSHIP_EXPIRY&idioma=pt-BR&subject=S&body=At%C3%A9+%7Bdate%7D",
    );
    let (_, shown) = preview.split_once("notice-preview\"").unwrap();
    assert!(
        shown.contains("Até ") && !shown.contains("Até 20"),
        "{shown}"
    );
    // What goes to a vendor or to a branch has the library's language alone.
    assert!(!page.contains("value=\"HOLD_PLACED_LIBRARY\"") && !page.contains("value=\"CLAIM\""));
    let refused = desk.post(&texts, "kind=CLAIM&idioma=pt-BR&subject=S&body=B");
    assert!(refused.starts_with("HTTP/1.0 400 "), "{refused}");

    let removed = desk.post(
        &texts,
        "kind=MEMBERSHIP_EXPIRY&idioma=pt-BR&subject=S&body=B&default=1",
    );
    assert!(removed.starts_with("HTTP/1.0 303 "), "{removed}");
    assert!(!own_text());
    assert!(desk.printed().1.contains("Ask at window 2"));
}
