// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own style through the running server
//! (docs/specs/interface/library-style.md).
use super::{assert_status, csrf, post, request, sign_in, start};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use std::net::SocketAddr;
use std::path::Path;

const PAGE: &str = "/equipe/admin/estilo";
const SHEET: &str = "/library-style.css";

/// Who writes the style, and who sets the appearance and does not write it.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let pages = Permission::NewsAndPages;
    for (login, permissions) in [
        ("stylist", vec![Permission::OpacStyle, pages]),
        ("admin", vec![Permission::OpacAppearance]),
        ("editor", vec![pages]),
    ] {
        let created = store.submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: permissions
                .into_iter()
                .chain([Permission::StaffInterface])
                .collect(),
        }));
        created.unwrap().wait().unwrap();
    }
    store.shutdown().unwrap();
}

struct Desk {
    address: SocketAddr,
    session: String,
}

impl Desk {
    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn send(&self, action: &str, version: &str, source: &str) -> String {
        let token = csrf(&self.get(PAGE));
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("source", source),
            ("action", action),
        ];
        post(self.address, &self.session, PAGE, &fields)
    }
}

/// The body of a response without the token of the form, which changes at each session.
fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

#[test]
fn the_style_reaches_the_public_pages_and_no_other() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk {
        address,
        session: sign_in(address, "stylist"),
    };
    let visit = |path: &str, headers: &str| request(address, "GET", path, headers, "");
    let staff = "/equipe/admin/estilo/amostra";
    let before = body(&desk.get("/equipe")).to_owned();
    assert!(!visit("/", "").contains(SHEET));
    assert_eq!(body(&visit(SHEET, "")), "");

    // Seen first: the sample has it and the public does not.
    let source = "header { background: #7a1f3d; color: white }\nform { display: none }";
    assert_status(&desk.send("preview", "1", source), 303);
    assert!(!visit("/", "").contains(SHEET));
    let sample = desk.get(staff);
    assert!(sample.contains("frame-ancestors 'self'") && sample.contains("rascunho.css"));
    let draft = desk.get("/equipe/admin/estilo/rascunho.css");
    assert!(body(&draft).starts_with(":root:root .opac-bar { background-color: #7a1f3d;"));
    let page = desk.get(&format!("{PAGE}?feito=previa"));
    assert!(
        page.contains("<td>2</td><td><code>form</code></td>"),
        "{page}"
    );

    assert_status(&desk.send("publish", "2", source), 303);
    let link = format!("<link rel=\"stylesheet\" href=\"{SHEET}?v=1-");
    let home = visit("/", "");
    assert!(home.contains(&link), "{home}");
    assert!(home.contains("default-src 'self'") && !home.contains("7a1f3d"));
    for path in ["/search?q=a", "/news", "/record/99"] {
        assert!(visit(path, "").contains(&link), "{path}");
    }
    let forgotten = visit("/conta/entrar", "");
    for page in [forgotten, desk.get(PAGE), visit("/equipe/login", "")] {
        assert!(!page.contains(&link), "{page}");
    }
    assert_eq!(
        body(&desk.get("/equipe")),
        before,
        "the staff pages stay as they were"
    );

    // The browser keeps the sheet and asks if it is still the same.
    let sheet = visit(SHEET, "");
    assert!(sheet.contains("content-type: text/css") && sheet.contains(".opac-bar"));
    let tag = sheet
        .lines()
        .find_map(|line| line.strip_prefix("etag: "))
        .unwrap();
    assert_status(&visit(SHEET, &format!("If-None-Match: {tag}\r\n")), 304);

    // Without the style, on the page the visitor was on.
    let left = visit("/sem-estilo", "Referer: http://localhost/news\r\n");
    assert!(left.contains("location: /news") && left.contains("Max-Age=31536000"));
    let without = "Cookie: elzevir_without_style=1\r\n";
    assert_eq!(body(&visit(SHEET, without)), "");
    assert_status(
        &visit(SHEET, &format!("{without}If-None-Match: {tag}\r\n")),
        200,
    );
    assert!(visit("/com-estilo", without).contains("Max-Age=0"));

    assert_status(&desk.send("take-off", "3", ""), 303);
    assert!(!visit("/", "").contains(SHEET));
}

#[test]
fn a_style_is_refused_warned_about_and_opened_again() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = Desk {
        address,
        session: sign_in(address, "admin"),
    };
    assert_status(&admin.get(PAGE), 403);
    assert_status(&admin.get("/equipe/admin/estilo/rascunho.css"), 403);
    let desk = Desk {
        address,
        session: sign_in(address, "stylist"),
    };
    let forged = [("csrf", "x"), ("row_version", "1"), ("action", "publish")];
    assert_status(&post(address, &desk.session, PAGE, &forged), 403);
    assert_status(&desk.send("erase", "1", ""), 400);
    let long = desk.send("publish", "1", &"a".repeat(64 * 1024 + 1));
    assert_status(&long, 422);
    assert!(long.contains("longer than 64 KB"));

    // It can be published, and says what would be hard to read.
    let faint = "result-card { background: white }";
    assert_status(&desk.send("publish", "1", faint), 303);
    let page = desk.get(PAGE);
    assert!(
        page.contains("result-title, in the dark theme: the contrast is 1.2 to 1"),
        "{page}"
    );

    let stale = desk.send("publish", "1", "page { background: </textarea> }");
    assert_status(&stale, 409);
    assert!(
        stale.contains("page { background: &#60;/textarea&#62; }"),
        "{stale}"
    );
    assert_status(&desk.send("publish", "2", "reading { color: #222 }"), 303);
    let opened = desk.get(&format!("{PAGE}?versao=1"));
    assert!(opened.contains(faint) && opened.contains("Nothing changed yet"));
    assert_status(&desk.get(&format!("{PAGE}?versao=9")), 404);

    // It is there again after the server stops and starts.
    drop(server);
    let (_server, address) = start(data.path());
    let sheet = request(address, "GET", SHEET, "", "");
    assert!(body(&sheet).starts_with(":root:root .content-read { color: #222222; }"));
}

/// A piece of HTML of the library on a page (page-builder.md, item 38).
#[test]
fn a_piece_of_html_is_cleaned_and_asks_for_its_own_permission() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let send = |session: &str, path: &str, blocks: &[(&str, &str)], more: &[(&str, &str)]| {
        let token = csrf(&request(
            address,
            "GET",
            "/equipe/conteudo/nova?kind=page",
            session,
            "",
        ));
        let names: Vec<(String, String)> = (1..=blocks.len())
            .map(|number| {
                (
                    format!("block-{number}-type"),
                    format!("block-{number}-text"),
                )
            })
            .collect();
        let mut fields = vec![
            ("csrf", token.as_str()),
            ("kind", "page"),
            ("audience", "opac"),
            ("title", "Salas"),
            ("format", "blocks"),
            ("action", "publish"),
        ];
        for ((kind, text), typed) in names.iter().zip(blocks) {
            fields.extend([(kind.as_str(), typed.0), (text.as_str(), typed.1)]);
        }
        fields.extend_from_slice(more);
        post(address, session, path, &fields)
    };
    let stylist = sign_in(address, "stylist");
    let editor = sign_in(address, "editor");
    let typed = "<h1 class=\"alerta\">Salas</h1><script>alert(1)</script><table><td>Infantil";
    let html = ("html", typed);
    let new = "/equipe/conteudo";

    let refused = send(&editor, new, &[html], &[]);
    assert_status(&refused, 422);
    assert!(refused.contains("To write or change HTML"), "{refused}");
    assert!(
        refused.contains("&#60;script&#62;"),
        "what was typed stays: {refused}"
    );
    let nothing = send(&stylist, new, &[("html", "<script>x</script>")], &[]);
    assert_status(&nothing, 422);
    assert_status(&send(&stylist, new, &[html], &[]), 303);

    let shown = request(address, "GET", "/page/salas", "", "");
    let clean = "<section class=\"pb-block pb-html\"><h2>Salas</h2>\
                 <table><tr><td>Infantil</td></tr></table></section>";
    assert!(shown.contains(clean), "{shown}");
    assert!(!shown.contains("alert(1)") && !shown.contains("pb-html-left"));
    let preview = send(&stylist, "/equipe/conteudo/previa", &[html], &[]);
    assert!(
        preview.contains("Line 1: script, with what is inside."),
        "{preview}"
    );

    // Who edits pages without the permission moves the piece and does not change it.
    let one = "/equipe/conteudo/1";
    let version = |number| [("row_version", number)];
    let moved = [("text", "Veja as salas."), html];
    assert_status(&send(&editor, one, &moved, &version("1")), 303);
    let changed = [("html", "<p>Outra coisa</p>")];
    assert_status(&send(&editor, one, &changed, &version("2")), 422);
    assert_status(&send(&stylist, one, &changed, &version("2")), 303);
}
