// SPDX-License-Identifier: GPL-3.0-or-later
//! The news, pages and site areas written in the languages the OPAC offers, through the
//! running server (docs/specs/opac/language.md, items 16 to 21).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::fmt::Write as _;
use std::net::SocketAddr;

use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{Server, header, request, sign_in, start_with};

const PASSWORD: &str = "synthetic-password";
const HOURS: &str = "/equipe/conteudo/1/idioma/en";

struct Library {
    _data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    session: String,
    token: String,
    /// Who catalogs, and may not write news and pages.
    other: String,
}

impl Library {
    /// A library whose own language is Portuguese and whose OPAC offers English too.
    fn open() -> Self {
        let data = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &data.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let submit = |command| store.submit(command).unwrap().wait().unwrap();
        for (login, permissions) in [
            ("editor", vec![Permission::NewsAndPages]),
            ("cat", vec![Permission::Cataloguing]),
        ] {
            let created = submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: permissions
                    .into_iter()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }));
            assert!(matches!(created, WriteOutput::StaffCreated(_)));
        }
        submit(WriteCommand::Appearance(AppearanceCommand::Languages {
            languages: OpacLanguages::of(&[Language::Portuguese, Language::English]).unwrap(),
            selector: LanguageSelector::Both,
            row_version: 1,
        }));
        store.shutdown().unwrap();
        let (server, address) = start_with(data.path(), &["--lang", "pt-BR"]);
        let (session, token) = sign_in(address, "editor", PASSWORD);
        let (other, _) = sign_in(address, "cat", PASSWORD);
        Self {
            _data: data,
            _server: server,
            address,
            session,
            token,
            other,
        }
    }

    fn staff(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn read(&self, path: &str, language: &str) -> String {
        let headers = format!("Accept-Language: {language}\r\n");
        request(self.address, "GET", path, &headers, "")
    }

    fn post_as(&self, session: &str, path: &str, token: &str, fields: &[(&str, &str)]) -> String {
        let mut all = vec![("csrf", token)];
        all.extend_from_slice(fields);
        let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = encoded(&all);
        request(self.address, "POST", path, &headers, &body)
    }

    fn post(&self, path: &str, fields: &[(&str, &str)]) -> String {
        self.post_as(&self.session, path, &self.token, fields)
    }

    /// The published page "Horário", content 1.
    fn with_page(self) -> Self {
        let saved = self.post(
            "/equipe/conteudo",
            &[
                ("kind", "page"),
                ("title", "Horário"),
                ("text", "Das 8 às 18."),
                ("audience", "opac"),
                ("on_home", "1"),
                ("in_footer", "1"),
                ("action", "publish"),
            ],
        );
        assert_status(&saved, 303);
        self
    }

    fn translate(&self, row_version: &str, title: &str, text: &str) -> String {
        self.post(
            HOURS,
            &[
                ("kind", "page"),
                ("row_version", row_version),
                ("title", title),
                ("text", text),
            ],
        )
    }
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        write!(body, "{name}=").unwrap();
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                body.push(char::from(byte));
            } else {
                write!(body, "%{byte:02X}").unwrap();
            }
        }
        body.push('&');
    }
    body
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

#[test]
fn a_page_is_read_in_the_visitor_s_language_once_it_is_written_there() {
    let library = Library::open().with_page();
    // Not written yet: whoever reads English gets the library's words, marked as such.
    let page = library.read("/page/horario", "en");
    assert_status(&page, 200);
    assert!(page.contains("<html lang=\"en\""), "{page}");
    assert!(
        page.contains("<article class=\"content-body content-read\" lang=\"pt-BR\">"),
        "{page}"
    );
    assert!(page.contains("Das 8 às 18."), "{page}");
    // The form leads to the other language, which starts from the main text.
    let own = library.staff("/equipe/conteudo/1");
    assert!(own.contains(&format!("href=\"{HOURS}\"")), "{own}");
    assert!(own.contains("não escrito"), "{own}");
    let form = library.staff(HOURS);
    assert_status(&form, 200);
    assert!(form.contains("value=\"Horário\" lang=\"en\""), "{form}");
    assert!(form.contains("Texto principal, para traduzir"), "{form}");
    // What does not change with the language is not in this form.
    for field in [
        "name=\"slug\"",
        "name=\"branch\"",
        "name=\"on_home\"",
        "/estado\"",
    ] {
        assert!(!form.contains(field), "{field}");
    }
    let saved = library.translate("0", "Opening hours", "From **8** to 18.");
    assert_status(&saved, 303);
    assert_eq!(
        header(&saved, "location"),
        Some("/equipe/conteudo/1?feito=traduzido")
    );
    // The same address, the home's list and the foot, each reader in their own.
    for path in ["/page/horario", "/"] {
        let (en, pt) = (library.read(path, "en"), library.read(path, "pt"));
        assert!(
            en.contains("Opening hours") && !en.contains("Horário<"),
            "{en}"
        );
        assert!(
            pt.contains("Horário") && !pt.contains("Opening hours"),
            "{pt}"
        );
    }
    let page = library.read("/page/horario", "en");
    assert!(page.contains("From <strong>8</strong> to 18."), "{page}");
    assert!(!page.contains("lang=\"pt-BR\">Horário"), "{page}");
    // The list says so, and the main text saved later asks for a review.
    let list = library.staff("/equipe/conteudo?tab=pages");
    assert!(list.contains(&format!("href=\"{HOURS}\"")), "{list}");
    assert!(!list.contains("a rever"), "{list}");
}

#[test]
fn a_stale_text_a_strange_language_and_who_may_not_write_are_refused() {
    let library = Library::open().with_page();
    assert_status(&library.translate("0", "Hours", "From 8."), 303);
    // Somebody else wrote it first: the form keeps what was typed and may be saved again.
    let stale = library.translate("0", "Opening hours", "From 8 to 18.");
    assert_status(&stale, 422);
    assert!(stale.contains("value=\"Opening hours\""), "{stale}");
    assert!(
        stale.contains("name=\"row_version\" value=\"1\""),
        "{stale}"
    );
    let empty = library.translate("1", "", "From 8 to 18.");
    assert_status(&empty, 422);
    for path in [
        "/equipe/conteudo/1/idioma/pt-BR",
        "/equipe/conteudo/1/idioma/fr",
        "/equipe/conteudo/9/idioma/en",
    ] {
        assert_status(&library.staff(path), 404);
    }
    let fields = [("title", "X"), ("text", "X"), ("row_version", "1")];
    let forged = library.post_as(&library.session, HOURS, "forged", &fields);
    assert_status(&forged, 403);
    let denied = library.post_as(&library.other, HOURS, &library.token, &fields);
    assert_status(&denied, 403);
    assert_status(
        &request(library.address, "GET", HOURS, &library.other, ""),
        403,
    );
    assert!(library.read("/page/horario", "en").contains("From 8."));
    // Taken away, the main text is read again.
    let removal = format!("{HOURS}/remover");
    let stale = library.post(&removal, &[("row_version", "7")]);
    assert_eq!(header(&stale, "location"), Some(HOURS));
    let removed = library.post(&removal, &[("row_version", "1")]);
    assert_status(&removed, 303);
    assert!(library.read("/page/horario", "en").contains("Das 8 às 18."));
}

#[test]
fn a_content_only_the_staff_reads_has_one_language() {
    let library = Library::open();
    let saved = library.post(
        "/equipe/conteudo",
        &[
            ("kind", "page"),
            ("title", "Procedimentos"),
            ("text", "Abra o caixa."),
            ("audience", "staff"),
        ],
    );
    assert_status(&saved, 303);
    let form = library.staff("/equipe/conteudo/1");
    assert!(!form.contains("/idioma/"), "{form}");
    assert_status(&library.staff(HOURS), 404);
}

#[test]
fn a_duplicate_takes_the_texts_of_every_language_and_blocks_are_written_too() {
    let library = Library::open().with_page();
    // A button of the editor turns this language's text into blocks and saves nothing.
    let converted = library.post(
        HOURS,
        &[
            ("kind", "page"),
            ("row_version", "0"),
            ("title", "Hours"),
            ("text", "From 8."),
            ("op", "convert"),
        ],
    );
    assert_status(&converted, 200);
    assert!(converted.contains("name=\"block-1-text\""), "{converted}");
    assert!(
        converted.contains(&format!("action=\"{HOURS}\"")),
        "{converted}"
    );
    let saved = library.post(
        HOURS,
        &[
            ("kind", "page"),
            ("row_version", "0"),
            ("title", "Hours"),
            ("format", "blocks"),
            ("block-1-type", "text"),
            ("block-1-text", "From 8."),
        ],
    );
    assert_status(&saved, 303);
    assert!(library.read("/page/horario", "en").contains("pb-text"));
    let copied = library.post("/equipe/conteudo/1/duplicar", &[]);
    assert_status(&copied, 303);
    let form = library.staff("/equipe/conteudo/2/idioma/en");
    assert!(form.contains("value=\"Hours (copy)\""), "{form}");
    assert!(form.contains("From 8."), "{form}");
}
