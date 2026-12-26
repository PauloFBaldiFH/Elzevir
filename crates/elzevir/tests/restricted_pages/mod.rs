// SPDX-License-Identifier: GPL-3.0-or-later
//! A page only for who signed in, on every address the public reaches
//! (docs/specs/opac/restricted-pages.md).

use elzevir_app::content_images::ImageBytes;
use elzevir_app::contents::ContentCommand;
use elzevir_app::staff::StaffId;

use super::*;

/// What only who signed in may read: its title and a word of its text.
const SECRETS: [&str; 2] = ["Bases assinadas", "senha-ficticia"];

/// Two pictures: the first only on the restricted page, the second on a public one too.
fn pictures(store: &ElzevirStore) {
    for side in [40, 41] {
        let image = DynamicImage::ImageRgb8(ImageBuffer::from_pixel(side, side, Rgb([9, 9, 9])));
        let mut bytes = Vec::new();
        image
            .write_with_encoder(PngEncoder::new(&mut bytes))
            .unwrap();
        submit(
            store,
            WriteCommand::Content(ContentCommand::AddImage {
                image: ImageBytes::new(bytes).unwrap(),
                author: StaffId(1),
                at: Timestamp::now(),
            }),
        );
    }
}

/// Sends the page form at `path` as the editor; the answer.
fn send(address: SocketAddr, editor: &(String, String), path: &str, more: &str) -> String {
    let (cookie, token) = editor;
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&kind=page&audience=opac&on_home=1&action=publish&{more}");
    request(address, "POST", path, &headers, &body)
}

fn answer(response: &str) -> (&str, Option<&str>) {
    let status = response.split(' ').nth(1).unwrap();
    (status, header(response, "location"))
}

#[test]
#[expect(clippy::too_many_lines, reason = "one story, told in order")]
fn a_restricted_page_is_read_only_by_who_signed_in() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    patron(&store, "000001");
    submit(
        &store,
        WriteCommand::Staff(elzevir_app::commands::StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                elzevir_app::staff::Permission::StaffInterface,
                elzevir_app::staff::Permission::NewsAndPages,
                elzevir_app::staff::Permission::Cataloguing,
            ]
            .into_iter()
            .collect(),
        }),
    );
    pictures(&store);
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let editor = running_server::sign_in(address, "ana", "synthetic-password");
    let insider = signed_in(address, "000001");

    let page = "title=Bases+assinadas&text=senha-ficticia+/media/1+/media/2+farol&restricted=1";
    // The footer is the same for everyone, so it does not take the page.
    let refused = send(
        address,
        &editor,
        "/equipe/conteudo",
        &format!("{page}&in_footer=1"),
    );
    assert_eq!(answer(&refused).0, "422", "{refused}");
    assert!(
        refused.contains("name=\"restricted\" value=\"1\" checked"),
        "{refused}"
    );
    let created = send(address, &editor, "/equipe/conteudo", page);
    assert_eq!(answer(&created).0, "303", "{created}");
    let public = "title=Visite+o+farol&text=/media/2+farol";
    let created = send(address, &editor, "/equipe/conteudo", public);
    assert_eq!(answer(&created).0, "303", "{created}");
    let list = request(address, "GET", "/equipe/conteudo?tab=pages", &editor.0, "");
    assert_eq!(list.matches("Only who signed in").count(), 1, "{list}");

    // Whoever signed in reads it, finds it, and no cache keeps it.
    for session in [&insider, &editor.0] {
        let read = request(address, "GET", "/page/bases-assinadas", session, "");
        assert!(read.contains("senha-ficticia"), "{read}");
        assert_eq!(header(&read, "cache-control"), Some("no-store"));
        let picture = request(address, "GET", "/media/1", session, "");
        assert_eq!(answer(&picture).0, "200");
        assert_eq!(header(&picture, "cache-control"), Some("no-store"));
    }
    assert!(request(address, "GET", "/", &insider, "").contains(SECRETS[0]));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !request(address, "GET", "/search?q=farol", &insider, "").contains(SECRETS[0]) {
        assert!(Instant::now() < deadline, "the index never caught up");
        std::thread::sleep(Duration::from_millis(50));
    }

    // Nobody else does, by any address, and the public page beside it is read by all.
    let mut asked = public_requests();
    asked.extend(["/page/bases-assinadas", "/search?q=farol", "/page/1"].map(str::to_owned));
    assert_eq!(said(address, "", &asked, &SECRETS), BTreeMap::new());
    assert!(said(address, "", &asked, &["Visite o farol"]).len() > 2);
    for path in ["/page/bases-assinadas", "/page/1"] {
        let sent = request(address, "GET", path, "", "");
        let way = format!("/conta/entrar?voltar={}", path.replace('/', "%2F"));
        assert_eq!(answer(&sent), ("303", Some(way.as_str())));
    }
    assert_eq!(answer(&request(address, "GET", "/page/3", "", "")).0, "404");
    assert_eq!(
        answer(&request(address, "GET", "/media/1", "", "")).0,
        "404"
    );
    let public = request(address, "GET", "/media/2", "", "");
    assert_eq!(answer(&public).0, "200");
    assert!(
        header(&public, "cache-control")
            .unwrap()
            .starts_with("public")
    );
    assert_eq!(
        answer(&request(
            address,
            "GET",
            "/cgi-bin/koha/opac-restrictedpage.pl",
            "",
            ""
        ))
        .0,
        "404"
    );

    // A copy stays restricted, and a page of the staff alone has nothing to restrict.
    let (cookie, token) = &editor;
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let copied = request(
        address,
        "POST",
        "/equipe/conteudo/1/duplicar",
        &headers,
        &format!("csrf={token}"),
    );
    let copy = header(&copied, "location").unwrap();
    let form = request(address, "GET", copy, cookie, "");
    assert!(
        form.contains("name=\"restricted\" value=\"1\" checked"),
        "{form}"
    );
    let staff = "title=Da+equipe&text=x&restricted=1&audience=staff";
    let body = format!("csrf={token}&kind=page&{staff}");
    let made = request(address, "POST", "/equipe/conteudo", &headers, &body);
    assert_eq!(answer(&made).0, "303", "{made}");
}

/// The library's computers, by the address the server sees, and whether the catalog is open.
fn choose(data: &Path, networks: &str, open_catalog: bool) {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    };
    let store = open(data);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![
                (
                    Choice(ChoiceKey::LibraryNetworks),
                    ChoiceValue::Text(networks.to_owned()),
                ),
                (
                    Choice(ChoiceKey::PublicCatalog),
                    ChoiceValue::Boolean(open_catalog),
                ),
            ],
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn the_computers_of_the_library_read_a_restricted_page_and_nothing_else_opens() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(elzevir_app::commands::StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                elzevir_app::staff::Permission::StaffInterface,
                elzevir_app::staff::Permission::NewsAndPages,
            ]
            .into_iter()
            .collect(),
        }),
    );
    pictures(&store);
    store.shutdown().unwrap();
    {
        let (_server, address) = start(data.path());
        let editor = running_server::sign_in(address, "ana", "synthetic-password");
        for page in [
            "title=Bases+assinadas&text=senha-ficticia+/media/1&restricted=1",
            "title=Visite+o+farol&text=/media/2+farol",
        ] {
            let created = send(address, &editor, "/equipe/conteudo", page);
            assert_eq!(answer(&created).0, "303", "{created}");
        }
    }
    let secret = "/page/bases-assinadas";

    choose(data.path(), "127.0.0.1", true);
    {
        let (_server, address) = start(data.path());
        let read = request(address, "GET", secret, "", "");
        assert!(read.contains("senha-ficticia"), "{read}");
        assert_eq!(header(&read, "cache-control"), Some("no-store"));
        let picture = request(address, "GET", "/media/1", "", "");
        assert_eq!(answer(&picture).0, "200");
        assert_eq!(header(&picture, "cache-control"), Some("no-store"));
        assert!(request(address, "GET", "/", "", "").contains(SECRETS[0]));
        // A visit another server passes on comes from that server's address, not its own.
        for passed_on in [
            "X-Forwarded-For: 127.0.0.1\r\n",
            "X-Real-IP: 127.0.0.1\r\n",
            "Forwarded: for=127.0.0.1\r\n",
            "Via: 1.1 example\r\n",
        ] {
            let sent = request(address, "GET", secret, passed_on, "");
            assert_eq!(answer(&sent).0, "303", "{passed_on}{sent}");
            let picture = request(address, "GET", "/media/1", passed_on, "");
            assert_eq!(answer(&picture).0, "404", "{passed_on}");
        }
    }

    // With the catalog closed, they read that page and the rest still asks for the sign-in.
    choose(data.path(), "127.0.0.1", false);
    {
        let (_server, address) = start(data.path());
        assert!(request(address, "GET", secret, "", "").contains("senha-ficticia"));
        for path in ["/", "/search?q=farol", "/page/visite-o-farol"] {
            let sent = request(address, "GET", path, "Accept: text/html\r\n", "");
            assert_eq!(answer(&sent).0, "303", "{path}: {sent}");
        }
        let asked = public_requests();
        assert_eq!(said(address, "", &asked, &SECRETS), BTreeMap::new());
    }

    // Nobody says by hand that they are in the library.
    choose(data.path(), "192.0.2.0/24", true);
    let (_server, address) = start(data.path());
    let forged = "X-Elzevir-In-Library: 1\r\n";
    assert_eq!(
        answer(&request(address, "GET", secret, forged, "")).0,
        "303"
    );
    assert_eq!(
        answer(&request(address, "GET", "/media/1", forged, "")).0,
        "404"
    );
}
