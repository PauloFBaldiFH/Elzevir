// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of a notice's text on the "Notices" screen, through the running server
//! (docs/specs/circulation/notices.md, items 51 to 55).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

mod running_server;

use running_server::{request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const MAIL: &str = "/equipe/admin/avisos/textos/previa";
const SHORT: &str = "/equipe/admin/avisos/textos-curtos/previa";

/// One who keeps the notices, a cataloguer and a branch, with a `WhatsApp` gateway and an SMS
/// provider nobody listens at: a preview sends nothing.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("avisos", Permission::NoticesPolicy),
        ("cat", Permission::Cataloguing),
    ] {
        let command = WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        });
        store.submit(command).unwrap().wait().unwrap();
    }
    let branch = WriteCommand::Catalog(CatalogCommand::CreateBranch {
        name: "Biblioteca Montanha".to_owned(),
    });
    store.submit(branch).unwrap().wait().unwrap();
    store.shutdown().unwrap();
    // `PATH` is always set; its value stands in for the tokens.
    std::fs::write(
        data.join("elzevir.toml"),
        "[notices.whatsapp]\nurl = \"http://127.0.0.1:9\"\ngateway = \"json\"\n\
         token_env = \"PATH\"\n[notices.sms]\nurl = \"http://127.0.0.1:9\"\n\
         token_env = \"PATH\"\nmax_chars = 40\n",
    )
    .unwrap();
}

fn count(data: &Path, query: &str) -> i64 {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection.query_row(query, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_text_is_previewed_for_a_fictional_reader_and_nothing_is_stored() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (adm, csrf) = sign_in(address, "avisos", PASSWORD);
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |path: &str, fields: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={csrf}&{fields}"),
        )
    };

    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(page.contains(&format!("formaction=\"{MAIL}#notice-preview\"")));
    assert!(page.contains(&format!("formaction=\"{SHORT}#notice-preview\"")));
    assert!(!page.contains("id=\"notice-preview\""));

    // The text of the form, not saved, filled in; the form keeps it.
    let shown = post(
        MAIL,
        "kind=HOLD&subject=Chegou+na+%7Blibrary%7D&body=Oi%2C+%7Bname%7D%3Cb%3E%0D%0A%7Bitems%7D",
    );
    assert!(shown.starts_with("HTTP/1.0 200 "), "{shown}");
    assert_eq!(shown.matches("id=\"notice-preview\"").count(), 1);
    // The button's address ends at this title, which takes the focus.
    assert!(shown.contains("<h4 id=\"notice-preview\" tabindex=\"-1\">"));
    let (_, after) = shown.split_once("id=\"notice-preview\"").unwrap();
    let (preview, _) = after.split_once("</section>").unwrap();
    assert!(
        preview.contains("Chegou na Biblioteca Montanha"),
        "{preview}"
    );
    assert!(
        preview.contains("Oi, Beatriz Fictícia Andrade&#60;b&#62;\n- "),
        "{preview}"
    );
    assert!(preview.contains("E-mail and paper"), "{preview}");
    assert!(shown.contains("value=\"Chegou na {library}\""), "{shown}");

    // The short text by each channel: SMS cuts it, `WhatsApp` does not.
    let shown = post(
        SHORT,
        "kind=CHECKIN&text=%7Blibrary%7D+recebeu+%7Bitems%7D+de+volta",
    );
    assert!(shown.starts_with("HTTP/1.0 200 "), "{shown}");
    assert!(shown.contains("<h5>WhatsApp") && shown.contains("de volta</p>"));
    assert!(
        shown.contains("this channel takes 40.") && shown.contains("...</p>"),
        "{shown}"
    );

    // What the save refuses, the preview refuses, with the text as typed.
    let refused = post(
        MAIL,
        "kind=OVERDUE1&subject=Atraso&body=At%C3%A9+%7Bdate%7D",
    );
    assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
    assert!(refused.contains("{date} is not a placeholder of this notice."));
    assert!(
        refused.contains("Até {date}</textarea>") && !refused.contains("id=\"notice-preview\"")
    );
    assert!(post(SHORT, "kind=CHECKIN&text=a%0Ab").starts_with("HTTP/1.0 422 "));
    // A vendor's notice has no text for the phone, and an unknown one has none at all.
    assert!(post(SHORT, "kind=CLAIM&text=x").starts_with("HTTP/1.0 400 "));
    assert!(post(MAIL, "kind=NONE&subject=x&body=y").starts_with("HTTP/1.0 400 "));

    // Without the permission of the screen or the form's token there is no preview.
    let fields = "kind=HOLD&subject=x&body=y";
    let forged = request(address, "POST", MAIL, &headers, &format!("csrf=x&{fields}"));
    assert!(forged.starts_with("HTTP/1.0 403 "), "{forged}");
    let (cat, token) = sign_in(address, "cat", PASSWORD);
    let headers = format!("{cat}Content-Type: application/x-www-form-urlencoded\r\n");
    let lacking = request(
        address,
        "POST",
        MAIL,
        &headers,
        &format!("csrf={token}&{fields}"),
    );
    assert!(lacking.starts_with("HTTP/1.0 403 "), "{lacking}");
    drop(server);

    for query in [
        "SELECT count(*) FROM notice_texts",
        "SELECT count(*) FROM notice_short_texts",
        "SELECT count(*) FROM notices",
        "SELECT count(*) FROM audit_log WHERE kind LIKE 'circ.set%'",
    ] {
        assert_eq!(count(data.path(), query), 0, "{query}");
    }
}

#[test]
fn without_a_channel_the_phone_text_has_no_preview() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::remove_file(data.path().join("elzevir.toml")).unwrap();
    let (server, address) = start(data.path());
    let (adm, csrf) = sign_in(address, "avisos", PASSWORD);
    let page = request(address, "GET", "/equipe/admin/avisos", &adm, "");
    assert!(page.contains(MAIL) && !page.contains(SHORT));
    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let fields = format!("csrf={csrf}&kind=CHECKIN&text=x");
    let answer = request(address, "POST", SHORT, &headers, &fields);
    assert!(answer.starts_with("HTTP/1.0 400 "), "{answer}");
    drop(server);
}
