// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the news and pages through the running server
//! (docs/specs/interface/news-and-pages.md, items 6 to 9), and how readers see them on
//! both homes and on their own pages (items 11 to 15).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

/// An editor of news and pages and a cataloguer without that permission.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("editor", Permission::NewsAndPages),
        ("cat", Permission::Cataloguing),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(created, WriteOutput::StaffCreated(_)));
    }
    store.shutdown().unwrap();
}

fn csrf(page: &str) -> String {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

fn cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    line.split_once(": ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
        .to_owned()
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let login_cookie = cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {login_cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &headers,
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", cookie(&signed, "elzevir_session"))
}

/// The `Location` of a redirect.
fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            line.split_once(": ")
                .filter(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.trim())
        })
        .unwrap_or_default()
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(name);
        body.push('=');
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                body.push(char::from(byte));
            } else {
                write!(body, "%{byte:02X}").unwrap();
            }
        }
    }
    body
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &encoded(fields))
}

/// A running server with its data folder, the editor's and the
/// cataloguer's sessions, and a form token of the editor.
struct Running {
    data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    editor: String,
    cat: String,
    token: String,
}

fn running() -> Running {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let editor = sign_in(address, "editor");
    let cat = sign_in(address, "cat");
    let form = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        &editor,
        "",
    );
    assert_status(&form, 200);
    let token = csrf(&form);
    Running {
        data,
        _server: server,
        address,
        editor,
        cat,
        token,
    }
}

#[test]
fn others_are_kept_out_and_a_refusal_keeps_what_was_typed() {
    let Running {
        address,
        editor,
        cat,
        token,
        ..
    } = &running();
    let (address, editor, cat, token) = (*address, editor.as_str(), cat.as_str(), token.as_str());
    // Without the news and pages permission, every page is refused.
    assert_status(&request(address, "GET", "/equipe/conteudo", cat, ""), 403);
    assert_status(
        &request(address, "GET", "/equipe/conteudo/nova?kind=news", cat, ""),
        403,
    );
    let cat_csrf = csrf(&request(address, "GET", "/equipe/mural/nova", cat, ""));
    assert_status(
        &post(
            address,
            cat,
            "/equipe/conteudo/previa",
            &[("csrf", &cat_csrf), ("text", "x")],
        ),
        403,
    );
    assert_status(&request(address, "GET", "/equipe/conteudo", "", ""), 303);

    let empty = request(address, "GET", "/equipe/conteudo", editor, "");
    assert_status(&empty, 200);
    assert!(empty.contains("No news yet"), "{empty}");
    // One tab at a time, News first, each a plain link.
    assert!(!empty.contains("No pages yet"), "{empty}");
    assert!(
        empty.contains("<a href=\"/equipe/conteudo?tab=news\" aria-current=\"page\">News</a>"),
        "{empty}"
    );
    for tab in ["pages", "areas"] {
        assert!(
            empty.contains(&format!("href=\"/equipe/conteudo?tab={tab}\">")),
            "{empty}"
        );
    }
    let pages = request(address, "GET", "/equipe/conteudo?tab=pages", editor, "");
    assert!(pages.contains("No pages yet"), "{pages}");
    // An unknown tab is the first.
    let unknown = request(address, "GET", "/equipe/conteudo?tab=x", editor, "");
    assert!(unknown.contains("No news yet"), "{unknown}");
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/conteudo/nova?kind=slip",
            editor,
            "",
        ),
        400,
    );
    let form = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        editor,
        "",
    );
    assert_status(&form, 200);
    assert!(
        form.contains("name=\"published\" type=\"date\" required"),
        "{form}"
    );

    // A refusal keeps what was typed.
    let early = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "news"),
            ("title", "Recesso de fim de ano"),
            ("text", "Fechados de **24 a 26**."),
            ("audience", "opac"),
            ("published", "2026-12-20"),
            ("expires", "2026-12-10"),
        ],
    );
    assert_status(&early, 422);
    assert!(
        early.contains("The last day cannot come before the first."),
        "{early}"
    );
    assert!(early.contains("value=\"Recesso de fim de ano\""), "{early}");
    assert_status(
        &post(
            address,
            editor,
            "/equipe/conteudo",
            &[("csrf", "forged"), ("kind", "news"), ("title", "x")],
        ),
        403,
    );
}

#[test]
fn news_and_pages_are_listed_in_order_and_previewed_safely() {
    let Running {
        address,
        editor,
        token,
        ..
    } = &running();
    let (address, editor, token) = (*address, editor.as_str(), token.as_str());
    let news = |title: &str, published: &str, expires: &str| {
        post(
            address,
            editor,
            "/equipe/conteudo",
            &[
                ("csrf", token),
                ("kind", "news"),
                ("title", title),
                ("text", "Fechados de **24 a 26**."),
                ("audience", "both"),
                ("published", published),
                ("expires", expires),
            ],
        )
    };
    let saved = news("Recesso de fim de ano", "2026-12-20", "2027-01-05");
    assert_status(&saved, 303);
    assert!(
        saved.contains("location: /equipe/conteudo?tab=news&feito=salvo"),
        "{saved}"
    );
    assert_status(&news("Feira do livro", "2099-05-01", ""), 303);
    assert_status(&news("Inventário de 2000", "2000-01-01", "2000-01-02"), 303);
    let page = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "page"),
            ("title", "Regras de empréstimo"),
            ("text", "## Prazos\n\n- 14 dias"),
            ("audience", "opac"),
            ("position", "1"),
            ("published", "2026-12-20"),
        ],
    );
    assert_status(&page, 303);

    let list = request(
        address,
        "GET",
        "/equipe/conteudo?feito=salvo&expiradas=1",
        editor,
        "",
    );
    assert!(list.contains(">Saved.<"), "{list}");
    assert!(list.contains("status-scheduled\">Scheduled<"), "{list}");
    assert!(list.contains("status-expired\">Expired<"), "{list}");
    assert!(list.contains("OPAC and staff interface"), "{list}");
    // The news tab lists only news.
    assert!(!list.contains("Regras de empréstimo"), "{list}");
    let pages = request(address, "GET", "/equipe/conteudo?tab=pages", editor, "");
    assert!(pages.contains("Regras de empréstimo"), "{pages}");
    assert!(!pages.contains("No pages yet"), "{pages}");
    // The scheduled news item comes before the older ones.
    let feira = list.find("Feira do livro").unwrap();
    let recesso = list.find("Recesso de fim de ano").unwrap();
    assert!(feira < recesso, "{list}");

    // The preview renders the Markdown safely and stores nothing.
    let preview = post(
        address,
        editor,
        "/equipe/conteudo/previa",
        &[
            ("csrf", token),
            ("title", "Teste"),
            (
                "text",
                "<script>alert(1)</script>\n\n[x](javascript:alert(1)) **ok**",
            ),
        ],
    );
    assert_status(&preview, 200);
    assert!(!preview.contains("<script"), "{preview}");
    assert!(preview.contains("&lt;script&gt;"), "{preview}");
    assert!(!preview.contains("javascript:"), "{preview}");
    assert!(preview.contains("<strong>ok</strong>"), "{preview}");
}

#[test]
fn a_stale_edit_or_removal_is_refused() {
    let Running {
        address,
        editor,
        token,
        ..
    } = &running();
    let (address, editor, token) = (*address, editor.as_str(), token.as_str());
    let saved = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "news"),
            ("title", "Recesso de fim de ano"),
            ("text", "Fechados de **24 a 26**."),
            ("audience", "both"),
            ("published", "2026-12-20"),
        ],
    );
    assert_status(&saved, 303);

    // An edit with an old version is refused, and the form takes the stored version.
    let edit = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert_status(&edit, 200);
    assert!(edit.contains("Edit news item"), "{edit}");
    let rewrite = |row_version: &str| {
        post(
            address,
            editor,
            "/equipe/conteudo/1",
            &[
                ("csrf", token),
                ("kind", "page"),
                ("row_version", row_version),
                ("title", "Recesso de 2026"),
                ("text", "Fechados."),
                ("audience", "opac"),
                ("published", "2026-12-20"),
            ],
        )
    };
    assert_status(&rewrite("1"), 303);
    let stale = rewrite("1");
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this meanwhile."), "{stale}");
    assert!(
        stale.contains("name=\"row_version\" value=\"2\""),
        "{stale}"
    );
    // It stays a news item: a stored content keeps its kind.
    let renamed = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(renamed.contains("value=\"Recesso de 2026\""), "{renamed}");
    assert!(renamed.contains("name=\"published\""), "{renamed}");

    let remove = |row_version: &str| {
        post(
            address,
            editor,
            "/equipe/conteudo/1/remover",
            &[("csrf", token), ("row_version", row_version)],
        )
    };
    let refused = remove("1");
    assert_status(&refused, 303);
    assert!(
        refused.contains("location: /equipe/conteudo/1"),
        "{refused}"
    );
    let removed = remove("2");
    assert!(
        removed.contains("location: /equipe/conteudo?tab=news&feito=removido"),
        "{removed}"
    );
    assert_status(&remove("2"), 404);
    assert_status(
        &request(address, "GET", "/equipe/conteudo/1", editor, ""),
        404,
    );
    assert!(!request(address, "GET", "/equipe/conteudo", editor, "").contains("Recesso de 2026"));
}

/// Writes a content as the editor; contents are numbered in the order they are written.
fn write(running: &Running, fields: &[(&str, &str)]) {
    let mut all = vec![("csrf", running.token.as_str())];
    all.extend_from_slice(fields);
    let saved = post(running.address, &running.editor, "/equipe/conteudo", &all);
    assert_status(&saved, 303);
}

fn news_item(running: &Running, title: &str, audience: &str, published: &str, expires: &str) {
    write(
        running,
        &[
            ("kind", "news"),
            ("title", title),
            (
                "text",
                "Fechados de **24 a 26** de dezembro. [Horário](/page/1)",
            ),
            ("audience", audience),
            ("published", published),
            ("expires", expires),
        ],
    );
}

#[test]
fn the_opac_board_shows_its_published_news_and_the_home_its_pages() {
    let running = running();
    let address = running.address;
    // 1: OPAC page; 2: staff page; 3 to 9: published OPAC news; 10: staff news;
    // 11: scheduled; 12: expired.
    for (title, audience) in [
        ("Horário de funcionamento", "opac"),
        ("Procedimentos", "staff"),
    ] {
        write(
            &running,
            &[
                ("kind", "page"),
                ("title", title),
                (
                    "text",
                    "| Dia | Horário |\n|---|---|\n| Sábado | 8h às 12h |",
                ),
                ("audience", audience),
                ("action", "publish"),
                ("on_home", "1"),
            ],
        );
    }
    for day in 1..=7 {
        news_item(
            &running,
            &format!("Notícia {day}"),
            "both",
            &format!("2000-01-0{day}"),
            "",
        );
    }
    news_item(&running, "Só da equipe", "staff", "2000-01-01", "");
    news_item(&running, "Agendada", "opac", "2099-01-01", "");
    news_item(&running, "Vencida", "opac", "2000-01-01", "2000-01-02");

    let home = request(address, "GET", "/", "", "");
    assert_status(&home, 200);
    // Six news, the latest first, and the seventh only on /news (edge case 11).
    assert_eq!(home.matches("class=\"postit ").count(), 6, "{home}");
    assert!(
        home.contains("Notícia 7") && home.contains("Notícia 2"),
        "{home}"
    );
    assert!(!home.contains("Notícia 1<"), "{home}");
    assert!(home.find("Notícia 7").unwrap() < home.find("Notícia 2").unwrap());
    assert!(
        home.contains("Fechados de 24 a 26 de dezembro. Horário"),
        "{home}"
    );
    assert!(
        !home.contains("Só da equipe") && !home.contains("Agendada"),
        "{home}"
    );
    assert!(
        !home.contains("Vencida") && !home.contains("Welcome"),
        "{home}"
    );
    assert!(home.contains("href=\"/news\""), "{home}");
    assert!(
        home.contains("href=\"/page/horario-de-funcionamento\">Horário de funcionamento<"),
        "{home}"
    );
    assert!(!home.contains("Procedimentos"), "{home}");
    assert!(!home.contains("/equipe/conteudo/"), "{home}");

    let all = request(address, "GET", "/news", "", "");
    assert_status(&all, 200);
    assert!(
        all.contains("Notícia 1<") && all.contains("<strong>24 a 26</strong>"),
        "{all}"
    );
    assert!(
        !all.contains("Só da equipe") && !all.contains("Vencida"),
        "{all}"
    );
    let one = request(address, "GET", "/news/3", "", "");
    assert_status(&one, 200);
    assert!(
        one.contains("<h1 class=\"content-title\">Notícia 1</h1>"),
        "{one}"
    );
    let page = request(address, "GET", "/page/horario-de-funcionamento", "", "");
    assert_status(&page, 200);
    assert!(page.contains("<table>"), "{page}");
    // The page's number leads to its name (page-builder.md, item 2).
    let numbered = request(address, "GET", "/page/1", "", "");
    assert_status(&numbered, 301);
    assert_eq!(location(&numbered), "/page/horario-de-funcionamento");
    // What the home would not show gives 404 (spec, items 13 and 14).
    for path in [
        "/news/10", "/news/11", "/news/12", "/news/1", "/page/2", "/page/3", "/news/99",
    ] {
        assert_status(&request(address, "GET", path, "", ""), 404);
    }
}

#[test]
fn the_staff_home_shows_staff_news_and_pages_and_edits_for_editors() {
    let running = running();
    let address = running.address;
    news_item(&running, "Inventário", "staff", "2000-01-01", "");
    news_item(&running, "Só no OPAC", "opac", "2000-01-01", "");
    write(
        &running,
        &[
            ("kind", "page"),
            ("title", "Procedimentos do balcão"),
            ("text", "Confira a carteirinha."),
            ("audience", "both"),
            ("action", "publish"),
            ("on_home", "1"),
        ],
    );
    let editor_home = request(address, "GET", "/equipe", &running.editor, "");
    assert_status(&editor_home, 200);
    assert!(editor_home.contains("Inventário"), "{editor_home}");
    assert!(!editor_home.contains("Só no OPAC"), "{editor_home}");
    assert!(
        editor_home.contains("href=\"/equipe/noticia/1\""),
        "{editor_home}"
    );
    assert!(
        editor_home.contains("href=\"/equipe/conteudo/1\""),
        "{editor_home}"
    );
    assert!(
        editor_home.contains("href=\"/equipe/pagina/procedimentos-do-balcao\""),
        "{editor_home}"
    );
    let cat_home = request(address, "GET", "/equipe", &running.cat, "");
    assert!(cat_home.contains("Inventário"), "{cat_home}");
    assert!(!cat_home.contains("/equipe/conteudo/1"), "{cat_home}");

    let read = request(address, "GET", "/equipe/noticia/1", &running.cat, "");
    assert_status(&read, 200);
    assert!(
        read.contains("Inventário") && !read.contains("/equipe/conteudo/1"),
        "{read}"
    );
    let edited = request(address, "GET", "/equipe/noticia/1", &running.editor, "");
    assert!(edited.contains("href=\"/equipe/conteudo/1\""), "{edited}");
    let staff_page = "/equipe/pagina/procedimentos-do-balcao";
    assert_status(&request(address, "GET", staff_page, &running.cat, ""), 200);
    let numbered = request(address, "GET", "/equipe/pagina/3", &running.cat, "");
    assert_status(&numbered, 301);
    assert_eq!(location(&numbered), staff_page);
    assert_status(
        &request(address, "GET", "/equipe/noticia/2", &running.cat, ""),
        404,
    );
    assert_status(
        &request(address, "GET", "/equipe/pagina/1", &running.cat, ""),
        404,
    );
    assert_status(&request(address, "GET", "/equipe/noticia/1", "", ""), 303);
}

const BOUNDARY: &str = "elzevir-image-boundary";

/// Sends `body` as it is and answers the whole response as bytes.
fn raw(address: SocketAddr, head: &str, body: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(stream, "{head}Content-Length: {}\r\n\r\n", body.len()).unwrap();
    stream.write_all(body).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    response
}

/// Uploads `image` in `session` with `csrf`; answers the whole response.
fn upload(address: SocketAddr, session: &str, csrf: &str, image: &[u8]) -> String {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"foto.png\"\r\n\
         Content-Type: image/svg+xml\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(image);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let head = format!(
        "POST /equipe/conteudo/imagem HTTP/1.0\r\nHost: localhost\r\n{session}\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n"
    );
    String::from_utf8_lossy(&raw(address, &head, &body)).into_owned()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01";

#[test]
fn an_image_is_uploaded_by_its_first_bytes_and_served_to_anyone() {
    let running = running();
    let address = running.address;
    // A PNG sent as SVG is kept as a PNG (spec, edge case 12).
    let kept = upload(address, &running.editor, &running.token, PNG);
    assert_status(&kept, 200);
    assert!(
        kept.contains("{\"markdown\":\"![Image description](/media/1)\",\"url\":\"/media/1\"}"),
        "{kept}"
    );
    // The same bytes give the same address.
    assert!(upload(address, &running.editor, &running.token, PNG).contains("(/media/1)"));
    let svg = upload(
        address,
        &running.editor,
        &running.token,
        b"<svg onload=\"alert(1)\"/>",
    );
    assert_status(&svg, 422);
    assert!(svg.contains("Only PNG, JPEG, GIF and WebP"), "{svg}");
    let mut big = PNG.to_vec();
    big.resize(5 * 1024 * 1024 + 1, 0);
    let too_big = upload(address, &running.editor, &running.token, &big);
    assert_status(&too_big, 413);
    assert_status(&upload(address, &running.editor, "forged", PNG), 403);
    // Without the news and pages permission.
    assert_status(&upload(address, &running.cat, &running.token, PNG), 403);

    // Anyone reads it, with its type and a long cache; an unknown one is 404.
    let served = raw(address, "GET /media/1 HTTP/1.0\r\nHost: localhost\r\n", b"");
    let text = String::from_utf8_lossy(&served);
    assert!(text.starts_with("HTTP/1.0 200 "), "{text}");
    let lower = text.to_ascii_lowercase();
    assert!(lower.contains("content-type: image/png"), "{text}");
    assert!(
        lower.contains("cache-control: public, max-age=31536000, immutable"),
        "{text}"
    );
    assert!(lower.contains("x-content-type-options: nosniff"), "{text}");
    assert!(served.ends_with(PNG));
    assert_status(&request(address, "GET", "/media/2", "", ""), 404);
    assert_status(&request(address, "GET", "/media/x", "", ""), 400);

    // A text shows a server image in the preview.
    let preview = post(
        address,
        &running.editor,
        "/equipe/conteudo/previa",
        &[("csrf", &running.token), ("text", "![Fachada](/media/1)")],
    );
    assert_status(&preview, 200);
    assert!(
        preview.contains("<img src=\"/media/1\" alt=\"Fachada\""),
        "{preview}"
    );
}

fn block(running: &Running, title: &str, text: &str, place: &str) {
    write(
        running,
        &[
            ("kind", "block"),
            ("title", title),
            ("text", text),
            ("place", place),
            // A block has no audience: whatever is sent, its place decides it.
            ("audience", "staff"),
        ],
    );
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

#[test]
fn each_block_shows_in_its_place_and_the_footer_on_every_opac_page() {
    // docs/specs/interface/appearance.md, items 10 to 12 and edge case 9.
    let running = running();
    let address = running.address;
    let home = request(address, "GET", "/", "", "");
    assert!(
        !body(&home).contains("site-footer"),
        "no footer without a block"
    );
    block(
        &running,
        "Boas-vindas",
        "Bem-vindo à **Biblioteca Fictícia**.",
        "opac_home",
    );
    block(
        &running,
        "Endereço",
        "Rua Fictícia, 100 · <script>x()</script>",
        "opac_footer",
    );
    block(
        &running,
        "Cartão",
        "Use o número do *cartão*.",
        "opac_sign_in",
    );
    block(&running, "Plantão", "Reunião na sexta.", "staff_home");
    block(
        &running,
        "Rede",
        "Entre com o login da rede.",
        "staff_sign_in",
    );

    let home = request(address, "GET", "/", "", "");
    let home = body(&home);
    assert!(home.contains("Bem-vindo à <strong>Biblioteca Fictícia</strong>."));
    assert!(home.contains("Use o número do <em>cartão</em>."));
    // Koha never shows a block's title; the editor uses it to name the block.
    assert!(!home.contains("Boas-vindas"));
    assert!(!home.contains("Reunião na sexta"));
    for path in ["/", "/search?q=gato", "/news", "/record/999999"] {
        let page = request(address, "GET", path, "", "");
        let page = body(&page);
        assert!(
            page.contains("<footer class=\"site-footer\">"),
            "{path}: {page}"
        );
        assert!(
            page.contains("Rua Fictícia, 100 · &lt;script&gt;"),
            "{path}"
        );
        assert!(!page.contains("<script>x()"), "{path}");
    }

    let staff_home = request(address, "GET", "/equipe", &running.editor, "");
    let staff_home = body(&staff_home);
    assert!(staff_home.contains("Reunião na sexta."));
    assert!(!staff_home.contains("site-footer"));
    assert!(!staff_home.contains("Bem-vindo à"));
    let staff_login = request(address, "GET", "/equipe/login", "", "");
    let staff_login = body(&staff_login);
    assert!(staff_login.contains("Entre com o login da rede."));
    assert!(!staff_login.contains("site-footer"));
    // The welcome and the crab come before the block; the OPAC search stays off (appearance.md, item 14).
    let welcome = staff_login.find("Welcome to the staff area").unwrap();
    assert!(welcome < staff_login.find("Entre com o login da rede.").unwrap());
    assert!(staff_login.contains("/static/elzevir-welcome-crab.svg"));
    assert!(!staff_login.contains("search-row"));
    let opac_login = request(address, "GET", "/conta/entrar", "", "");
    let opac_login = body(&opac_login);
    assert!(opac_login.contains("search-row"), "{opac_login}");
    assert!(!opac_login.contains("elzevir-welcome-crab"));

    let list = request(
        address,
        "GET",
        "/equipe/conteudo?tab=areas",
        &running.editor,
        "",
    );
    let list = body(&list);
    for shown in [
        "Boas-vindas",
        "Endereço",
        "Foot of every OPAC page",
        "Staff sign-in page",
    ] {
        assert!(list.contains(shown), "{shown}");
    }
}

#[test]
fn a_branch_block_where_every_reader_sees_the_same_is_refused() {
    let running = running();
    let refused = post(
        running.address,
        &running.editor,
        "/equipe/conteudo",
        &[
            ("csrf", running.token.as_str()),
            ("kind", "block"),
            ("title", "Rodapé da sede"),
            ("text", "Telefone da sede."),
            ("place", "opac_footer"),
            ("branch", "1"),
        ],
    );
    assert_status(&refused, 422);
    assert!(refused.contains("This place shows only blocks for every branch"));
    // The form keeps what was typed, with the place chosen.
    assert!(refused.contains("Telefone da sede."));
    assert!(refused.contains("<option value=\"opac_footer\" selected>"));
    let unknown = post(
        running.address,
        &running.editor,
        "/equipe/conteudo",
        &[
            ("csrf", running.token.as_str()),
            ("kind", "block"),
            ("title", "Lateral"),
            ("text", "x"),
            ("place", "sidebar"),
        ],
    );
    assert_status(&unknown, 400);
}

#[test]
fn a_page_is_read_at_its_name_and_old_addresses_lead_there() {
    let running = running();
    let (address, editor, token) = (
        running.address,
        running.editor.as_str(),
        running.token.as_str(),
    );
    let page = |slug: &str, title: &str| {
        vec![
            ("csrf", token.to_owned()),
            ("kind", "page".to_owned()),
            ("title", title.to_owned()),
            ("text", "Empréstimo de 14 dias.".to_owned()),
            ("audience", "opac".to_owned()),
            ("slug", slug.to_owned()),
            ("action", "publish".to_owned()),
        ]
    };
    let send = |path: &str, fields: &[(&str, String)]| {
        let fields: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        post(address, editor, path, &fields)
    };
    // A name that breaks the rules is refused with the reason and what was typed kept
    // (page-builder.md, edge case 2).
    for (typed, reason) in [
        ("Regras", "only lowercase letters"),
        ("123", "cannot be digits only"),
        ("a--b", "only lowercase letters"),
    ] {
        let refused = send("/equipe/conteudo", &page(typed, "Regras"));
        assert_status(&refused, 422);
        assert!(refused.contains(reason), "{typed}: {refused}");
        assert!(refused.contains(&format!("value=\"{typed}\"")), "{refused}");
    }
    assert_status(
        &send("/equipe/conteudo", &page("", "Regras de empréstimo")),
        303,
    );
    let duplicate = send("/equipe/conteudo", &page("regras-de-emprestimo", "Outras"));
    assert_status(&duplicate, 422);
    assert!(
        duplicate.contains("Another page has this address"),
        "{duplicate}"
    );
    assert_status(
        &request(address, "GET", "/page/regras-de-emprestimo", "", ""),
        200,
    );

    // The staff list shows the address with its copy button (item 8).
    let list = request(address, "GET", "/equipe/conteudo?tab=pages", editor, "");
    assert!(
        list.contains("<code>/page/regras-de-emprestimo</code>"),
        "{list}"
    );
    assert!(
        list.contains("data-copy-address=\"/page/regras-de-emprestimo\""),
        "{list}"
    );

    // Renamed, the old name leads to the new one (item 2, edge case 3).
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(form.contains("value=\"regras-de-emprestimo\""), "{form}");
    let mut renamed = page("regras", "Regras de empréstimo");
    renamed.push(("row_version", "1".to_owned()));
    assert_status(&send("/equipe/conteudo/1", &renamed), 303);
    let old = request(address, "GET", "/page/regras-de-emprestimo", "", "");
    assert_status(&old, 301);
    assert_eq!(location(&old), "/page/regras");
    assert_status(&request(address, "GET", "/page/regras", "", ""), 200);

    // Koha's old address of the page leads to it; an unknown or malformed one does not
    // (item 37, edge case 20).
    let db = rusqlite::Connection::open(running.data.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (7, '5', 1)",
        [],
    )
    .unwrap();
    let koha = request(
        address,
        "GET",
        "/cgi-bin/koha/opac-page.pl?page_id=5",
        "",
        "",
    );
    assert_status(&koha, 301);
    assert_eq!(location(&koha), "/page/regras");
    for path in [
        "/cgi-bin/koha/opac-page.pl?page_id=6",
        "/cgi-bin/koha/opac-page.pl?page_id=abc",
        "/cgi-bin/koha/opac-page.pl",
        "/cgi-bin/koha/opac-main.pl?news_id=5",
        "/page/nao-existe",
    ] {
        assert_status(&request(address, "GET", path, "", ""), 404);
    }
}

/// A page form sent by the editor, for the OPAC, with `fields` added.
fn send_page(running: &Running, path: &str, fields: &[(&str, &str)]) -> String {
    let mut all = vec![
        ("csrf", running.token.as_str()),
        ("kind", "page"),
        ("audience", "opac"),
    ];
    all.extend_from_slice(fields);
    post(running.address, &running.editor, path, &all)
}

#[test]
fn a_new_page_is_a_draft_until_published() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let send = |path: &str, fields: &[(&str, &str)]| send_page(&running, path, fields);
    let read = |path: &str| request(address, "GET", path, "", "");
    // A new page is a draft: no reader sees it, at its address or in a list
    // (page-builder.md, item 3).
    let saved = send(
        "/equipe/conteudo",
        &[
            ("title", "Clube de leitura"),
            ("text", "Encontros na última quinta-feira."),
            ("on_home", "1"),
        ],
    );
    assert_status(&saved, 303);
    assert_eq!(location(&saved), "/equipe/conteudo?tab=pages&feito=salvo");
    assert_status(&read("/page/clube-de-leitura"), 404);
    assert_status(&read("/page/1"), 404);
    assert!(!read("/").contains("Clube de leitura"));
    let list = request(address, "GET", "/equipe/conteudo?tab=pages", editor, "");
    assert!(list.contains("status-draft\">Draft<"), "{list}");
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(
        form.contains("Patrons do not see this page until it is published."),
        "{form}"
    );
    assert!(form.contains("name=\"action\" value=\"publish\""), "{form}");
    assert!(!form.contains("/equipe/conteudo/1/estado"), "{form}");
    // "Publish" saves and publishes.
    let published = send(
        "/equipe/conteudo/1",
        &[
            ("row_version", "1"),
            ("title", "Clube de leitura"),
            ("text", "Encontros na última quinta-feira."),
            ("on_home", "1"),
            ("action", "publish"),
        ],
    );
    assert_eq!(
        location(&published),
        "/equipe/conteudo?tab=pages&feito=publicado"
    );
    assert_status(&read("/page/clube-de-leitura"), 200);
    assert!(read("/").contains("href=\"/page/clube-de-leitura\">Clube de leitura<"));
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(
        form.contains("Patrons find this page at /page/clube-de-leitura.")
            && form.contains("It is listed under the board of the home page."),
        "{form}"
    );
    assert!(
        form.contains("action=\"/equipe/conteudo/1/estado\""),
        "{form}"
    );
}

#[test]
fn a_footer_link_is_on_every_opac_page_until_its_page_returns_to_draft() {
    let running = running();
    let (address, editor, token) = (
        running.address,
        running.editor.as_str(),
        running.token.as_str(),
    );
    let send = |path: &str, fields: &[(&str, &str)]| send_page(&running, path, fields);
    let read = |path: &str| request(address, "GET", path, "", "");
    // A footer link is on every OPAC page, and not in the home's list (item 5).
    let footer = send(
        "/equipe/conteudo",
        &[
            ("title", "Acessibilidade"),
            ("text", "Rampa na entrada lateral."),
            ("in_footer", "1"),
            ("action", "publish"),
        ],
    );
    assert_status(&footer, 303);
    let home = read("/");
    assert!(home.contains("class=\"footer-links\""), "{home}");
    assert_eq!(
        home.matches("href=\"/page/acessibilidade\"").count(),
        1,
        "{home}"
    );
    assert!(read("/news").contains("href=\"/page/acessibilidade\""));
    // Only an OPAC page for every branch may go there.
    let staff = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "page"),
            ("audience", "staff"),
            ("title", "Rotina do balcão"),
            ("text", "Conferir devoluções."),
            ("in_footer", "1"),
        ],
    );
    assert_status(&staff, 422);
    assert!(
        staff.contains(
            "Only an OPAC page for every branch that anyone may read can go in the footer links."
        ),
        "{staff}"
    );
    assert!(staff.contains("value=\"Rotina do balcão\""), "{staff}");

    // "Return to draft" changes only the state; an old version goes back to the form.
    let set_state = |id: &str, row_version: &str, state: &str| {
        post(
            address,
            editor,
            &format!("/equipe/conteudo/{id}/estado"),
            &[
                ("csrf", token),
                ("row_version", row_version),
                ("state", state),
            ],
        )
    };
    let stale = set_state("1", "7", "draft");
    assert_eq!(location(&stale), "/equipe/conteudo/1");
    let unpublished = set_state("1", "1", "draft");
    assert_eq!(
        location(&unpublished),
        "/equipe/conteudo?tab=pages&feito=rascunho"
    );
    assert_status(&read("/page/acessibilidade"), 404);
    assert!(!read("/").contains("footer-links"));
    assert!(
        request(
            address,
            "GET",
            "/equipe/conteudo?tab=pages&feito=rascunho",
            editor,
            ""
        )
        .contains("The page is a draft again.")
    );
    assert_status(&set_state("1", "2", "hidden"), 400);
    assert_status(&set_state("99", "1", "draft"), 404);
    let forged = post(
        address,
        editor,
        "/equipe/conteudo/1/estado",
        &[
            ("csrf", "forged"),
            ("row_version", "2"),
            ("state", "published"),
        ],
    );
    assert_status(&forged, 403);
    let cat = state_as(&running, "1", "2");
    assert_status(&cat, 403);
}

#[test]
fn a_published_page_is_seen_only_within_its_window() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let send = |path: &str, fields: &[(&str, &str)]| send_page(&running, path, fields);
    let read = |path: &str| request(address, "GET", path, "", "");
    // A window: before its first day and after its last, readers get 404 (item 4).
    for (title, first, last, status) in [
        ("Feira futura", "2099-01-01", "", "Scheduled"),
        ("Feira passada", "", "2000-01-02", "Expired"),
    ] {
        let windowed = send(
            "/equipe/conteudo",
            &[
                ("title", title),
                ("text", "Estandes no pátio."),
                ("published", first),
                ("expires", last),
                ("action", "publish"),
            ],
        );
        assert_status(&windowed, 303);
        let slug = title.to_lowercase().replace(' ', "-");
        assert_status(&read(&format!("/page/{slug}")), 404);
        let list = request(
            address,
            "GET",
            "/equipe/conteudo?tab=pages&expiradas=1",
            editor,
            "",
        );
        assert!(list.contains(&format!("\">{status}<")), "{list}");
    }
    let backwards = send(
        "/equipe/conteudo",
        &[
            ("title", "Feira invertida"),
            ("text", "x"),
            ("published", "2026-12-10"),
            ("expires", "2026-12-09"),
        ],
    );
    assert_status(&backwards, 422);
    assert!(
        backwards.contains("The last day cannot come before the first."),
        "{backwards}"
    );
}

/// "Publish" pressed by the cataloguer, who lacks the news and pages permission: the
/// permission is checked before the form's token, so any token shows it.
fn state_as(running: &Running, id: &str, row_version: &str) -> String {
    let token = running.token.clone();
    post(
        running.address,
        &running.cat,
        &format!("/equipe/conteudo/{id}/estado"),
        &[
            ("csrf", &token),
            ("row_version", row_version),
            ("state", "published"),
        ],
    )
}

/// The id in "/equipe/conteudo/{id}?feito=duplicado".
fn duplicated_id(response: &str) -> String {
    let path = location(response);
    let id = path
        .strip_prefix("/equipe/conteudo/")
        .and_then(|rest| rest.strip_suffix("?feito=duplicado"));
    assert!(id.is_some(), "{response}");
    id.unwrap().to_owned()
}

#[test]
fn the_list_shows_one_tab_filtered_by_title_and_hides_what_expired() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let list = |query: &str| {
        request(
            address,
            "GET",
            &format!("/equipe/conteudo{query}"),
            editor,
            "",
        )
    };
    news_item(
        &running,
        "Feira de Ciências",
        "both",
        "2000-01-01",
        "2000-01-02",
    );
    news_item(&running, "Recesso de fim de ano", "both", "2000-01-01", "");
    // Expired news is left out until "Show expired" is ticked (page-builder.md, item 8).
    let news = list("");
    assert!(news.contains("Recesso de fim de ano"), "{news}");
    assert!(!news.contains("Feira de Ciências"), "{news}");
    assert!(
        !news.contains("name=\"expiradas\" value=\"1\" checked"),
        "{news}"
    );
    let all = list("?tab=news&expiradas=1");
    assert!(all.contains("Feira de Ciências"), "{all}");
    assert!(
        all.contains("name=\"expiradas\" value=\"1\" checked"),
        "{all}"
    );
    // Every word typed starts a word of the title, without accents or case.
    let found = list("?tab=news&expiradas=1&q=CIENCIAS+fei");
    assert!(found.contains("Feira de Ciências"), "{found}");
    assert!(!found.contains("Recesso de fim de ano"), "{found}");
    assert!(found.contains("value=\"CIENCIAS fei\""), "{found}");
    let none = list("?tab=news&q=sabado");
    assert!(none.contains("Nothing here matches the filter."), "{none}");
    assert!(!none.contains("No news yet"), "{none}");
    // Site areas hold the area entries and have no "Show expired".
    block(
        &running,
        "Avisos do rodapé",
        "Rua Fictícia, 100",
        "opac_footer",
    );
    let areas = list("?tab=areas");
    assert!(areas.contains("Avisos do rodapé"), "{areas}");
    assert!(!areas.contains("name=\"expiradas\""), "{areas}");
    assert!(!areas.contains("Recesso de fim de ano"), "{areas}");
    assert!(!areas.contains("/ver\""), "{areas}");
}

#[test]
fn the_pages_tab_says_where_each_page_is_linked_and_who_changed_it() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let send = |fields: &[(&str, &str)]| {
        assert_status(&send_page(&running, "/equipe/conteudo", fields), 303);
    };
    send(&[
        ("title", "Horário de funcionamento"),
        ("text", "Segunda a sexta."),
        ("on_home", "1"),
        ("in_footer", "1"),
        ("action", "publish"),
    ]);
    send(&[("title", "Regras de empréstimo"), ("text", "14 dias.")]);
    let pages = request(address, "GET", "/equipe/conteudo?tab=pages", editor, "");
    assert!(pages.contains("<span class=\"contents-chip\">Home list</span><span class=\"contents-chip\">Footer links</span>"), "{pages}");
    assert!(
        pages.contains("<span class=\"contents-chip\">Standalone</span>"),
        "{pages}"
    );
    assert!(pages.contains("status-draft\">Draft<"), "{pages}");
    assert!(
        pages.contains("editor<span class=\"contents-branch\">"),
        "{pages}"
    );
    // "View" opens a published page where readers see it, and a draft's preview.
    assert!(
        pages.contains("href=\"/page/horario-de-funcionamento\">View"),
        "{pages}"
    );
    assert!(
        pages.contains("href=\"/equipe/conteudo/2/ver\">View"),
        "{pages}"
    );
    assert!(
        pages.contains("action=\"/equipe/conteudo/2/duplicar\""),
        "{pages}"
    );
    let preview = request(address, "GET", "/equipe/conteudo/2/ver", editor, "");
    assert_status(&preview, 200);
    assert!(
        preview.contains("Preview: patrons do not see this page until it is published."),
        "{preview}"
    );
    assert!(preview.contains("14 dias."), "{preview}");
    let published = request(address, "GET", "/equipe/conteudo/1/ver", editor, "");
    assert!(!published.contains("Preview:"), "{published}");
    assert_status(
        &request(address, "GET", "/equipe/conteudo/2/ver", &running.cat, ""),
        403,
    );
    assert_status(
        &request(address, "GET", "/equipe/conteudo/2/ver", "", ""),
        303,
    );
    assert_status(
        &request(address, "GET", "/equipe/conteudo/9/ver", editor, ""),
        404,
    );
}

#[test]
fn a_duplicate_is_a_new_draft_with_its_own_address() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let send = |fields: &[(&str, &str)]| send_page(&running, "/equipe/conteudo", fields);
    assert_status(
        &send(&[
            ("title", "Horário de funcionamento"),
            ("text", "Segunda a sexta."),
            ("on_home", "1"),
            ("published", "2026-01-01"),
            ("action", "publish"),
        ]),
        303,
    );
    let duplicate = |session: &str, token: &str, id: &str| {
        post(
            address,
            session,
            &format!("/equipe/conteudo/{id}/duplicar"),
            &[("csrf", token)],
        )
    };
    assert_status(&duplicate(editor, "forged", "1"), 403);
    assert_status(&duplicate(&running.cat, &running.token, "1"), 403);
    assert_status(&duplicate(editor, &running.token, "9"), 404);
    let made = duplicate(editor, &running.token, "1");
    assert_status(&made, 303);
    let id = duplicated_id(&made);
    let form = request(address, "GET", location(&made), editor, "");
    assert!(
        form.contains("A draft copy was made. Change what you need and publish it."),
        "{form}"
    );
    assert!(
        form.contains("value=\"Horário de funcionamento (copy)\""),
        "{form}"
    );
    assert!(
        form.contains("value=\"horario-de-funcionamento-copy\""),
        "{form}"
    );
    assert!(form.contains("value=\"2026-01-01\""), "{form}");
    assert!(form.contains("Segunda a sexta."), "{form}");
    assert!(form.contains("name=\"action\" value=\"publish\""), "{form}");
    // A draft: readers see the original only.
    let read = |path: &str| request(address, "GET", path, "", "");
    assert_status(&read("/page/horario-de-funcionamento-copy"), 404);
    assert_status(&read("/page/horario-de-funcionamento"), 200);
    // A second copy takes the next free name.
    let again = duplicate(editor, &running.token, "1");
    let second = request(address, "GET", location(&again), editor, "");
    assert!(
        second.contains("value=\"horario-de-funcionamento-copy-2\""),
        "{second}"
    );
    assert_ne!(duplicated_id(&again), id);
    // News has no duplicate.
    news_item(&running, "Recesso", "both", "2026-01-01", "");
    let news = request(address, "GET", "/equipe/conteudo?tab=news", editor, "");
    assert!(!news.contains("/duplicar"), "{news}");
    // The page and its two copies come first.
    assert!(news.contains("href=\"/equipe/conteudo/4\""), "{news}");
    assert_status(&duplicate(editor, &running.token, "4"), 404);
}

/// The fields of a page in blocks with `texts`, one Text block each.
fn block_fields(texts: &[&str]) -> Vec<(String, String)> {
    let mut fields = vec![
        ("title".to_owned(), "Horário".to_owned()),
        ("format".to_owned(), "blocks".to_owned()),
    ];
    for (index, text) in texts.iter().enumerate() {
        let number = index + 1;
        fields.push((format!("block-{number}-type"), "text".to_owned()));
        fields.push((format!("block-{number}-text"), (*text).to_owned()));
    }
    fields
}

fn send_blocks(running: &Running, path: &str, texts: &[&str], more: &[(&str, &str)]) -> String {
    let owned = block_fields(texts);
    let mut fields: Vec<(&str, &str)> = owned
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    fields.extend_from_slice(more);
    send_page(running, path, &fields)
}

#[test]
fn a_markdown_page_converts_to_blocks_and_the_buttons_save_nothing() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let read = |path: &str| request(address, "GET", path, "", "");
    let saved = send_page(
        &running,
        "/equipe/conteudo",
        &[
            ("title", "Horário"),
            ("text", "## Semana\n\nSegunda a sexta."),
            ("action", "publish"),
        ],
    );
    assert_status(&saved, 303);
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(form.contains("name=\"op\" value=\"convert\""), "{form}");
    // "Convert to blocks" puts the whole text in one Text block, and saves nothing
    // (page-builder.md, items 17 and 18).
    let converted = send_page(
        &running,
        "/equipe/conteudo/1",
        &[
            ("row_version", "1"),
            ("title", "Horário"),
            ("text", "## Semana\n\nSegunda a sexta."),
            ("op", "convert"),
        ],
    );
    assert_status(&converted, 200);
    assert!(
        converted.contains("name=\"format\" value=\"blocks\""),
        "{converted}"
    );
    assert!(
        converted
            .contains("name=\"block-1-text\" rows=\"8\">## Semana\n\nSegunda a sexta.</textarea>"),
        "{converted}"
    );
    assert!(!converted.contains("value=\"convert\""), "{converted}");
    assert!(!read("/page/horario").contains("pb-text"));
    // Add, move and a move past the end, each drawn again without saving.
    let added = send_blocks(
        &running,
        "/equipe/conteudo/1",
        &["Um"],
        &[("row_version", "1"), ("op", "add-1")],
    );
    assert_status(&added, 200);
    assert!(
        added.contains("name=\"block-2-text\" rows=\"8\"></textarea>"),
        "{added}"
    );
    let moved = send_blocks(
        &running,
        "/equipe/conteudo/1",
        &["Um", "Dois"],
        &[("row_version", "1"), ("op", "down-1")],
    );
    assert!(
        moved.find(">Dois</textarea>").unwrap() < moved.find(">Um</textarea>").unwrap(),
        "{moved}"
    );
    let still = send_blocks(
        &running,
        "/equipe/conteudo/1",
        &["Um", "Dois"],
        &[("row_version", "1"), ("op", "up-1")],
    );
    assert!(still.find(">Um</textarea>").unwrap() < still.find(">Dois</textarea>").unwrap());
    // An empty block is refused by its number and type, keeping what was typed.
    let refused = send_blocks(
        &running,
        "/equipe/conteudo/1",
        &["## Semana", " "],
        &[("row_version", "1")],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("Block 2, Text: Write the text."),
        "{refused}"
    );
    assert!(refused.contains(">## Semana</textarea>"), "{refused}");
    // "Save" keeps the blocks, and readers see them in order.
    let kept = send_blocks(
        &running,
        "/equipe/conteudo/1",
        &["## Semana", "Segunda a **sexta**."],
        &[("row_version", "1"), ("action", "save")],
    );
    assert_status(&kept, 303);
    let page = read("/page/horario");
    assert!(
        page.contains("<section class=\"pb-block pb-text\"><h3>Semana</h3>\n</section><section class=\"pb-block pb-text\"><p>Segunda a <strong>sexta</strong>.</p>\n</section>"),
        "{page}"
    );
    assert!(!body(&page).contains(" style="), "{page}");
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(form.contains(">Segunda a **sexta**.</textarea>"), "{form}");
    assert!(!form.contains("value=\"convert\""), "{form}");
}

#[test]
fn a_hand_made_document_past_its_rules_is_refused() {
    let running = running();
    let path = "/equipe/conteudo";
    // A field no block has, or a block type no page has: no form sends them.
    assert_status(
        &send_blocks(&running, path, &["x"], &[("block-1-color", "red")]),
        400,
    );
    let slider = send_page(
        &running,
        path,
        &[
            ("title", "x"),
            ("format", "blocks"),
            ("block-1-type", "slider"),
            ("block-1-text", "x"),
        ],
    );
    assert_status(&slider, 400);
    assert_status(
        &send_blocks(&running, path, &["x"], &[("op", "jump-1")]),
        400,
    );
    let many = vec!["x"; 41];
    let refused = send_blocks(&running, path, &many, &[]);
    assert_status(&refused, 422);
    assert!(
        refused.contains("A page holds at most 40 blocks."),
        "{refused}"
    );
    let full = vec!["x"; 40];
    let duplicated = send_blocks(&running, path, &full, &[("op", "duplicate-1")]);
    assert_status(&duplicated, 200);
    assert!(
        duplicated.contains("A page holds at most 40 blocks."),
        "{duplicated}"
    );
    assert!(!duplicated.contains("block-41-text"), "{duplicated}");
    // News are never blocks (page-builder.md, items 17 and 32).
    let news = post(
        running.address,
        &running.editor,
        path,
        &[
            ("csrf", running.token.as_str()),
            ("kind", "news"),
            ("title", "Recesso"),
            ("audience", "opac"),
            ("published", "2026-12-01"),
            ("format", "blocks"),
            ("block-1-type", "text"),
            ("block-1-text", "x"),
        ],
    );
    assert_status(&news, 422);
    assert!(
        news.contains("News and the sign-in areas are written in Markdown only."),
        "{news}"
    );
    assert_status(&send_blocks(&running, path, &[], &[]), 422);
    // The preview draws a document as readers will see it.
    let preview = send_blocks(
        &running,
        "/equipe/conteudo/previa",
        &["**Um**", "Dois"],
        &[],
    );
    assert_status(&preview, 200);
    assert!(
        preview.contains("<section class=\"pb-block pb-text\"><p><strong>Um</strong></p>"),
        "{preview}"
    );
    // Past the limit of fields.
    let crowded: Vec<(String, String)> = (0..4_001)
        .map(|n| (format!("x{n}"), String::new()))
        .collect();
    let crowded: Vec<(&str, &str)> = crowded
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_status(&send_page(&running, path, &crowded), 413);
}

fn hero_fields() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Início"),
        ("format", "blocks"),
        ("action", "publish"),
        ("block-1-type", "hero"),
        ("block-1-title", "Bem-vindos à biblioteca"),
        ("block-1-subtitle", "Leia, estude & encontre"),
        ("block-1-tone", "dark"),
        ("block-1-height", "tall"),
        ("block-1-button-1-label", "Clube"),
        ("block-1-button-1-kind", "page"),
        ("block-1-button-1-page", "1"),
        ("block-1-button-2-label", "Inscrever"),
        ("block-1-button-2-kind", "page"),
        ("block-1-button-2-page", "2"),
        ("block-2-type", "hero"),
        ("block-2-title", "Mais"),
        ("block-2-tone", "accent"),
        ("block-2-height", "compact"),
        ("block-2-button-1-label", "Buscar"),
        ("block-2-button-1-kind", "search"),
        ("block-2-button-1-text", "clube de leitura"),
        ("block-2-button-1-newtab", "1"),
        ("block-2-button-2-label", "Agenda"),
        ("block-2-button-2-kind", "outside"),
        ("block-2-button-2-text", "https://biblioteca.example/agenda"),
    ]
}

#[test]
fn a_hero_opens_the_page_and_its_buttons_lead_where_readers_may_go() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let read = |path: &str| request(address, "GET", path, "", "");
    let page = |title: &str, more: &[(&str, &str)]| {
        let mut fields = vec![("title", title), ("text", "Texto.")];
        fields.extend_from_slice(more);
        assert_status(&send_page(&running, "/equipe/conteudo", &fields), 303);
    };
    page("Clube de leitura", &[("action", "publish")]);
    page("Inscrições", &[]);
    let hero = hero_fields();
    assert_status(&send_page(&running, "/equipe/conteudo", &hero), 303);
    // The first Hero's title is the page's heading; a draft page's button is left out
    // (page-builder.md, items 12 and 15).
    let shown = read("/page/inicio");
    assert!(
        shown.contains("<section class=\"pb-block pb-hero pb-tone-dark pb-height-tall\"><div class=\"pb-hero-body\"><h1 class=\"pb-hero-title\">Bem-vindos à biblioteca</h1><p class=\"pb-hero-subtitle\">Leia, estude &#38; encontre</p>"),
        "{shown}"
    );
    assert!(!shown.contains("<h1 class=\"content-title\">"), "{shown}");
    assert!(
        shown.contains(
            "<a class=\"pb-button pb-button-main\" href=\"/page/clube-de-leitura\">Clube</a>"
        ),
        "{shown}"
    );
    assert!(!shown.contains("Inscrever"), "{shown}");
    assert!(
        shown.contains("<h2 class=\"pb-hero-title\">Mais</h2>"),
        "{shown}"
    );
    assert!(
        shown.contains("href=\"/search?q=clube+de+leitura\" target=\"_blank\" rel=\"noopener noreferrer\">Buscar"),
        "{shown}"
    );
    assert!(shown.contains("(opens in a new tab)"), "{shown}");
    assert!(
        shown.contains(
            "href=\"https://biblioteca.example/agenda\" rel=\"noopener noreferrer\">Agenda"
        ),
        "{shown}"
    );
    assert!(shown.contains("(leaves the site)"), "{shown}");
    assert!(!body(&shown).contains(" style="), "{shown}");
    // The editor marks the draft page's button; publishing the page brings it back.
    let form = request(address, "GET", "/equipe/conteudo/3", editor, "");
    assert!(
        form.contains("Destination unavailable: patrons do not see this page now"),
        "{form}"
    );
    assert!(
        form.contains("Inscrições (not shown to patrons now)"),
        "{form}"
    );
    assert!(
        form.contains("name=\"block-2-button-1-newtab\" value=\"1\" checked"),
        "{form}"
    );
    let published = send_page(
        &running,
        "/equipe/conteudo/2",
        &[
            ("row_version", "1"),
            ("title", "Inscrições"),
            ("text", "Texto."),
            ("action", "publish"),
        ],
    );
    assert_status(&published, 303);
    assert!(read("/page/inicio").contains("href=\"/page/inscricoes\">Inscrever</a>"));
}

#[test]
fn a_hero_with_an_unsafe_or_unknown_choice_is_refused() {
    let running = running();
    let hero = hero_fields();
    assert_status(&send_page(&running, "/equipe/conteudo", &hero), 303);
    // An unsafe address is refused by block and button, with what was typed kept.
    let mut unsafe_hero = hero.clone();
    unsafe_hero.push(("row_version", "1"));
    for field in &mut unsafe_hero {
        if field.0 == "block-2-button-2-text" {
            field.1 = "javascript:alert(1)";
        }
    }
    let refused = send_page(&running, "/equipe/conteudo/1", &unsafe_hero);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Block 2, Hero, button 2: The address must start with https://, http://, mailto: or tel:, with no space."),
        "{refused}"
    );
    assert!(
        refused.contains("value=\"javascript:alert(1)\""),
        "{refused}"
    );
    // A tone or destination kind no form offers is a request no page sends.
    for (name, value) in [
        ("block-1-tone", "pink"),
        ("block-1-button-1-kind", "script"),
    ] {
        let mut odd = hero.clone();
        for field in &mut odd {
            if field.0 == name {
                field.1 = value;
            }
        }
        assert_status(&send_page(&running, "/equipe/conteudo", &odd), 400);
    }
}

#[test]
fn a_hero_image_is_drawn_as_decoration_and_must_be_kept() {
    let running = running();
    assert_status(
        &upload(running.address, &running.editor, &running.token, PNG),
        200,
    );
    let hero = |image: &str| {
        let mut fields = hero_fields();
        fields.retain(|field| !field.0.starts_with("block-2"));
        fields.extend_from_slice(&[("block-1-image", image), ("block-1-focus", "top")]);
        send_page(&running, "/equipe/conteudo", &fields)
    };
    // An image the server never kept, or one from elsewhere, is refused by its block
    // (page-builder.md, items 13 and 15).
    let missing = hero("/media/99");
    assert_status(&missing, 422);
    assert!(
        missing.contains("Block 1: the image is no longer kept; add it again."),
        "{missing}"
    );
    let outside = hero("https://outro.example/foto.png");
    assert_status(&outside, 422);
    assert!(
        outside.contains("Block 1, Hero: The image must be one sent here"),
        "{outside}"
    );
    assert_status(&hero("/media/1"), 303);
    let shown = request(running.address, "GET", "/page/inicio", "", "");
    assert!(
        shown.contains("<section class=\"pb-block pb-hero pb-tone-dark pb-height-tall pb-has-image\"><img class=\"pb-hero-image pb-focus-top\" src=\"/media/1\" alt=\"\" loading=\"lazy\"><div class=\"pb-hero-body\"><h1 class=\"pb-hero-title\">"),
        "{shown}"
    );
    assert!(!body(&shown).contains(" style="), "{shown}");
    let form = request(
        running.address,
        "GET",
        "/equipe/conteudo/1",
        &running.editor,
        "",
    );
    assert!(
        form.contains("name=\"block-1-image\" type=\"text\" maxlength=\"40\" value=\"/media/1\""),
        "{form}"
    );
    assert!(form.contains("<option value=\"top\" selected>"), "{form}");
    // Every field of the editor has an id of its own, which its label names.
    assert_eq!(form.matches("id=\"block-1-title\"").count(), 1, "{form}");
    assert!(
        form.contains("aria-labelledby=\"block-1-heading\""),
        "{form}"
    );
}

#[test]
fn links_are_drawn_as_buttons_tiles_or_a_list() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let read = |path: &str| request(address, "GET", path, "", "");
    assert_status(
        &send_page(
            &running,
            "/equipe/conteudo",
            &[("title", "Rascunho"), ("text", "Ainda não.")],
        ),
        303,
    );
    let links = |style: &'static str| {
        vec![
            ("title", "Serviços"),
            ("format", "blocks"),
            ("action", "publish"),
            ("block-1-type", "links"),
            ("block-1-heading", "Serviços da biblioteca"),
            ("block-1-style", style),
            ("block-1-button-1-label", "Renovar empréstimos"),
            ("block-1-button-1-description", "Pela sua conta"),
            ("block-1-button-1-icon", "calendar"),
            ("block-1-button-1-kind", "account"),
            ("block-1-button-2-label", "Escondido"),
            ("block-1-button-2-kind", "page"),
            ("block-1-button-2-page", "1"),
            ("block-1-button-3-label", "Mapa"),
            ("block-1-button-3-icon", "place"),
            ("block-1-button-3-kind", "outside"),
            ("block-1-button-3-text", "https://mapa.example/biblioteca"),
            ("block-1-button-3-newtab", "1"),
            ("block-1-button-4-label", ""),
            ("block-1-button-4-kind", "page"),
        ]
    };
    assert_status(
        &send_page(&running, "/equipe/conteudo", &links("tiles")),
        303,
    );
    // Tiles are the staff home's module cards; an item to a draft page is left out
    // (page-builder.md, items 12 and 27).
    let tiles = read("/page/servicos");
    assert!(
        tiles.contains("<section class=\"pb-block pb-links pb-links-tiles\"><h2 class=\"pb-links-heading\">Serviços da biblioteca</h2><ul class=\"pb-links-items module-grid\"><li><a class=\"module-card tone-catalog pb-tile\" href=\"/conta\"><span class=\"module-icon\"><svg class=\"ico ico-lg\" aria-hidden=\"true\" focusable=\"false\"><use href=\"/static/elzevir-icons.svg#mod-calendar\"></use></svg></span><span class=\"module-name\"><span class=\"pb-tile-label\">Renovar empréstimos</span><small class=\"pb-link-description\">Pela sua conta</small></span></a></li>"),
        "{tiles}"
    );
    assert!(!tiles.contains("Escondido"), "{tiles}");
    assert!(
        tiles.contains("href=\"https://mapa.example/biblioteca\" target=\"_blank\" rel=\"noopener noreferrer\">"),
        "{tiles}"
    );
    assert!(!body(&tiles).contains(" style="), "{tiles}");
    // The editor keeps the empty slot and one more for a new item.
    let form = request(address, "GET", "/equipe/conteudo/2", editor, "");
    assert!(form.contains("name=\"block-1-button-4-label\""), "{form}");
    assert!(!form.contains("name=\"block-1-button-5-label\""), "{form}");
    assert!(form.contains("<option value=\"place\" selected>"), "{form}");
    let mut as_list = links("list");
    as_list.push(("row_version", "1"));
    assert_status(&send_page(&running, "/equipe/conteudo/2", &as_list), 303);
    let list = read("/page/servicos");
    assert!(
        list.contains("<a class=\"pb-list-link\" href=\"/conta\"><svg class=\"pb-list-icon\""),
        "{list}"
    );
    assert!(
        list.contains("<span class=\"pb-link-description\">Pela sua conta</span>"),
        "{list}"
    );
    let mut as_buttons = links("buttons");
    as_buttons.push(("row_version", "2"));
    assert_status(&send_page(&running, "/equipe/conteudo/2", &as_buttons), 303);
    let buttons = read("/page/servicos");
    assert!(
        buttons.contains("<li><a class=\"pb-button pb-button-main\" href=\"/conta\">"),
        "{buttons}"
    );
    // Refusals name the item; a block whose items all fail to show draws nothing.
    let mut long = links("list");
    long.push(("row_version", "3"));
    long.push(("block-1-button-4-description", "Sem nome"));
    let refused = send_page(&running, "/equipe/conteudo/2", &long);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Block 1, Links, item 4: Give the button a label."),
        "{refused}"
    );
    let hidden = [
        ("title", "Só rascunho"),
        ("format", "blocks"),
        ("action", "publish"),
        ("block-1-type", "links"),
        ("block-1-heading", "Nada aqui"),
        ("block-1-style", "list"),
        ("block-1-button-1-label", "Escondido"),
        ("block-1-button-1-kind", "page"),
        ("block-1-button-1-page", "1"),
        ("block-2-type", "text"),
        ("block-2-text", "Texto."),
    ];
    assert_status(&send_page(&running, "/equipe/conteudo", &hidden), 303);
    assert!(!read("/page/so-rascunho").contains("Nada aqui"));
}

#[test]
fn cards_show_a_title_a_short_text_and_a_link() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let read = |path: &str| request(address, "GET", path, "", "");
    assert_status(
        &send_page(
            &running,
            "/equipe/conteudo",
            &[("title", "Rascunho"), ("text", "Ainda não.")],
        ),
        303,
    );
    let cards = [
        ("title", "Visite-nos"),
        ("format", "blocks"),
        ("action", "publish"),
        ("block-1-type", "cards"),
        ("block-1-heading", "Antes de vir"),
        ("block-1-button-1-title", "Horário"),
        ("block-1-button-1-icon", "clock"),
        (
            "block-1-button-1-body",
            "- Segunda a sexta: 8h às 20h\n- <script>alert(1)</script>",
        ),
        ("block-1-button-1-kind", "page"),
        ("block-1-button-2-title", "Clube de leitura"),
        ("block-1-button-2-label", "Ver notícias"),
        ("block-1-button-2-kind", "news"),
        ("block-1-button-3-title", "Rascunho escondido"),
        ("block-1-button-3-label", "Ir ao rascunho"),
        ("block-1-button-3-kind", "page"),
        ("block-1-button-3-page", "1"),
    ];
    assert_status(&send_page(&running, "/equipe/conteudo", &cards), 303);
    // A card's text is Markdown, escaped; its link to a page the reader may not see is
    // left out and the card stays (page-builder.md, item 28).
    let page = read("/page/visite-nos");
    assert!(
        page.contains("<section class=\"pb-block pb-cards\"><h2 class=\"pb-cards-heading\">Antes de vir</h2><ul class=\"pb-cards-items\"><li class=\"pb-card\"><span class=\"pb-card-icon\"><svg class=\"ico\" aria-hidden=\"true\" focusable=\"false\"><use href=\"/static/elzevir-icons.svg#circ-clock\"></use></svg></span><h3 class=\"pb-card-title\">Horário</h3><div class=\"pb-card-text\"><ul>"),
        "{page}"
    );
    assert!(
        page.contains("<li>Segunda a sexta: 8h às 20h</li>"),
        "{page}"
    );
    assert!(!body(&page).contains("<script>alert"), "{page}");
    assert!(
        page.contains("<p class=\"pb-card-link\"><a href=\"/news\">Ver notícias</a></p>"),
        "{page}"
    );
    assert!(page.contains("Rascunho escondido"), "{page}");
    assert!(!page.contains("Ir ao rascunho"), "{page}");
    assert!(!body(&page).contains(" style="), "{page}");
    // The editor shows the three cards and one empty slot past them.
    let form = request(address, "GET", "/equipe/conteudo/2", editor, "");
    assert!(form.contains("name=\"block-1-button-4-title\""), "{form}");
    assert!(!form.contains("name=\"block-1-button-5-title\""), "{form}");
    assert!(form.contains("Card 3"), "{form}");
    // Refusals name the card.
    let mut untitled = cards.to_vec();
    untitled.push(("row_version", "1"));
    untitled.push(("block-1-button-4-body", "Sem título"));
    let refused = send_page(&running, "/equipe/conteudo/2", &untitled);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Block 1, Cards, card 4: Give the card a title."),
        "{refused}"
    );
}

#[test]
fn a_contact_card_shows_the_branch_as_the_registry_has_it_now() {
    let running = running();
    let (address, editor, cat) = (
        running.address,
        running.editor.as_str(),
        running.cat.as_str(),
    );
    let read = |path: &str| request(address, "GET", path, "", "");
    let registries = request(address, "GET", "/equipe/admin/cadastros", cat, "");
    assert_status(&registries, 200);
    let cat_token = csrf(&registries);
    let registry = |fields: &[(&str, &str)]| {
        let mut all = vec![("csrf", cat_token.as_str()), ("list", "branches")];
        all.extend_from_slice(fields);
        assert_status(&post(address, cat, "/equipe/admin/cadastros", &all), 303);
    };
    registry(&[("action", "create"), ("name", "Biblioteca Vila Aurora")]);
    registry(&[("action", "create"), ("name", "Sala do Bairro")]);
    registry(&[
        ("action", "contact"),
        ("id", "1"),
        ("address", "Rua das Acácias, 100"),
        ("phone", "+55 (44) 3000-0000"),
        ("email", "contato@biblioteca.example"),
        ("url", "https://biblioteca.example/"),
    ]);
    registry(&[("action", "contact"), ("id", "2"), ("phone", "ramal 12")]);
    let cards = [
        ("title", "Contato"),
        ("format", "blocks"),
        ("action", "publish"),
        ("block-1-type", "cards"),
        ("block-1-button-1-branch", "1"),
        ("block-1-button-1-kind", "page"),
        ("block-1-button-2-branch", "2"),
        ("block-1-button-2-kind", "page"),
    ];
    assert_status(&send_page(&running, "/equipe/conteudo", &cards), 303);
    // The card reads the branch registry; only safe text becomes a link, and a field the
    // branch lacks is left out (page-builder.md, item 28; edge case 17).
    let page = read("/page/contato");
    assert!(
        page.contains("<h2 class=\"pb-card-title\">Biblioteca Vila Aurora</h2>"),
        "{page}"
    );
    assert!(page.contains("<span>Rua das Acácias, 100</span>"), "{page}");
    assert!(page.contains("<a href=\"tel:+554430000000\">"), "{page}");
    assert!(
        page.contains("<a href=\"mailto:contato@biblioteca.example\">"),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"https://biblioteca.example/\" rel=\"noopener noreferrer\">"),
        "{page}"
    );
    assert!(page.contains("<span>ramal 12</span>"), "{page}");
    assert_eq!(page.matches("pb-contact-icon").count(), 5, "{page}");
    assert!(!body(&page).contains(" style="), "{page}");
    registry(&[
        ("action", "contact"),
        ("id", "1"),
        ("address", "Praça Central, 1"),
    ]);
    let changed = read("/page/contato");
    assert!(
        changed.contains("<span>Praça Central, 1</span>"),
        "{changed}"
    );
    assert!(!changed.contains("tel:+554430000000"), "{changed}");
    // The editor offers each branch's contact; a branch that does not exist, or a contact
    // card with something written in it, is refused.
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(
        form.contains("<option value=\"1\" selected>Contact of Biblioteca Vila Aurora</option>"),
        "{form}"
    );
    let mut missing = cards.to_vec();
    missing.push(("row_version", "1"));
    missing.push(("block-1-button-3-branch", "99"));
    missing.push(("block-1-button-3-kind", "page"));
    let refused = send_page(&running, "/equipe/conteudo/1", &missing);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Block 1: a card shows a branch that no longer exists"),
        "{refused}"
    );
    let mut written = cards.to_vec();
    written.push(("row_version", "1"));
    written.push(("block-1-button-1-title", "Fale conosco"));
    let refused = send_page(&running, "/equipe/conteudo/1", &written);
    assert_status(&refused, 422);
    assert!(
        refused.contains("Block 1, Cards, card 1: A contact card takes its data from the branch"),
        "{refused}"
    );
}

#[test]
fn the_editor_opens_the_block_a_move_lands_on_or_a_refusal_names() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let path = "/equipe/conteudo";
    let saved = send_blocks(&running, path, &["Um"], &[("action", "save")]);
    assert_status(&saved, 303);
    // The script that moves blocks in place comes only with the block editor, and each
    // block names its type and its drag handle (page-builder.md, items 19 and 20).
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(form.contains("src=\"/static/elzevir-pages.js\""), "{form}");
    assert!(form.contains("data-open=\"1\""), "{form}");
    assert!(form.contains("data-type-name=\"Text\""), "{form}");
    assert!(form.contains("aria-label=\"Drag Block 1: Text\""), "{form}");
    assert!(form.contains("data-max=\"40\""), "{form}");
    let news = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        editor,
        "",
    );
    assert!(!news.contains("elzevir-pages.js"), "{news}");
    // Without the script, the server opens the block a move or an add lands on.
    let edit = |texts: &[&str], op: &str| {
        send_blocks(
            &running,
            "/equipe/conteudo/1",
            texts,
            &[("row_version", "1"), ("op", op)],
        )
    };
    assert!(edit(&["Um", "Dois"], "down-1").contains("data-open=\"2\""));
    assert!(edit(&["Um", "Dois", "Três"], "up-3").contains("data-open=\"2\""));
    assert!(edit(&["Um"], "add-1").contains("data-open=\"2\""));
    assert!(edit(&["Um", "Dois"], "remove-2").contains("data-open=\"1\""));
    // A refusal opens the block it names.
    let refused = send_blocks(
        &running,
        "/equipe/conteudo/1",
        &["Um", "Dois", " "],
        &[("row_version", "1"), ("action", "save")],
    );
    assert_status(&refused, 422);
    assert!(refused.contains("data-open=\"3\""), "{refused}");
    let script = request(address, "GET", "/static/elzevir-pages.js", "", "");
    assert_status(&script, 200);
    assert!(script.contains("function start(editor)"), "{script}");
}

#[test]
fn the_live_preview_is_a_frame_only_the_editor_may_show() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    // The frame is the editor's: a reader is sent to sign in, a cataloguer is refused.
    let path = "/equipe/conteudo/previa/quadro";
    assert_status(&request(address, "GET", path, "", ""), 303);
    assert_status(&request(address, "GET", path, &running.cat, ""), 403);
    // Only the editor's own pages may frame it, and it has the reader's styles and accent
    // with no script of its own (page-builder.md, item 24).
    let frame = request(address, "GET", path, editor, "");
    assert_status(&frame, 200);
    let lower = frame.to_ascii_lowercase();
    assert!(
        lower.contains("content-security-policy: default-src 'self'; frame-ancestors 'self'"),
        "{frame}"
    );
    assert!(lower.contains("x-frame-options: sameorigin"), "{frame}");
    assert!(frame.contains("data-accent=\""), "{frame}");
    assert!(frame.contains("id=\"pb-preview-body\""), "{frame}");
    assert!(!body(&frame).contains("<script"), "{frame}");
    // Every other page still refuses to be framed.
    let list = request(address, "GET", "/equipe/conteudo", editor, "");
    assert!(list.to_ascii_lowercase().contains("x-frame-options: deny"));
    // The block form carries the preview pane, hidden until the script shows it; a
    // Markdown form keeps its "Preview" button.
    let saved = send_blocks(&running, "/equipe/conteudo", &["Um"], &[("action", "save")]);
    assert_status(&saved, 303);
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(
        form.contains("<iframe class=\"pb-preview-frame\" src=\"/equipe/conteudo/previa/quadro\""),
        "{form}"
    );
    assert!(form.contains("id=\"pb-preview\" aria-labelledby=\"pb-preview-title\""));
    assert!(
        !form.contains("hx-post=\"/equipe/conteudo/previa\""),
        "{form}"
    );
    let news = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        editor,
        "",
    );
    assert!(
        news.contains("hx-post=\"/equipe/conteudo/previa\""),
        "{news}"
    );
    assert!(!news.contains("pb-preview"), "{news}");
}

#[test]
fn add_block_offers_each_type_with_its_icon_and_what_it_is_for() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let saved = send_blocks(&running, "/equipe/conteudo", &["Um"], &[("action", "save")]);
    assert_status(&saved, 303);
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    // The menu names each type with its icon and one line (page-builder.md, item 22).
    for (kind, name, about) in [
        (
            "text",
            "Text",
            "Paragraphs, headings, lists and pictures, written in Markdown.",
        ),
        (
            "hero",
            "Hero",
            "A large title with a short line and up to two buttons, to open the page.",
        ),
        (
            "links",
            "Links",
            "Buttons, tiles or a list that lead to pages, searches or other sites.",
        ),
        (
            "cards",
            "Cards",
            "Up to six short cards, written here or showing a branch&#39;s contact.",
        ),
    ] {
        assert!(
            form.contains(&format!(
                "<button type=\"button\" class=\"pb-add-choice\" data-pb-add=\"{kind}\"><svg class=\"ico pb-add-icon\" aria-hidden=\"true\" focusable=\"false\"><use href=\"/static/elzevir-icons.svg#block-{kind}\"></use></svg><span class=\"pb-add-name\">{name}</span><span class=\"pb-add-about\">{about}</span></button>"
            )),
            "{kind}: {form}"
        );
        // An empty block of each type, numbered 0, is what the script copies; its fields
        // are not sent, since a template's content is no part of the form.
        assert!(
            form.contains(&format!("<template class=\"pb-new\" data-kind=\"{kind}\">")),
            "{form}"
        );
        assert!(form.contains(&format!("name=\"block-0-type\" value=\"{kind}\"")));
    }
    // Each row leads with its type's icon, and the form without a script still adds.
    assert!(form.contains("<use href=\"/static/elzevir-icons.svg#block-text\"></use></svg>\n        <h2 class=\"pb-edit-title\""), "{form}");
    assert!(form.contains("name=\"op\" value=\"add-1\""), "{form}");
    assert!(
        form.contains("data-added=\"{type} added at position {position} of {count}.\""),
        "{form}"
    );
    let icons = request(address, "GET", "/static/elzevir-icons.svg", "", "");
    for kind in ["text", "hero", "links", "cards"] {
        assert!(
            icons.contains(&format!("<symbol id=\"block-{kind}\"")),
            "{kind}"
        );
    }
}

#[test]
fn each_markdown_field_has_a_bar_the_script_shows() {
    let running = running();
    let (address, editor) = (running.address, running.editor.as_str());
    let saved = send_blocks(&running, "/equipe/conteudo", &["Um"], &[("action", "save")]);
    assert_status(&saved, 303);
    let form = request(address, "GET", "/equipe/conteudo/1", editor, "");
    // The bar sits right before its textarea and stays hidden without the script
    // (page-builder.md, item 23).
    let bar = "<div class=\"md-bar\" role=\"toolbar\" aria-label=\"Text formatting\" hidden";
    assert!(form.contains(bar), "{form}");
    assert!(
        form.contains("data-md=\"image\" title=\"Add image\" aria-label=\"Add image\"><svg class=\"ico\" aria-hidden=\"true\" focusable=\"false\"><use href=\"/static/elzevir-icons.svg#md-image\"></use></svg></button></div>\n      <textarea id=\"block-1-text\""),
        "{form}"
    );
    for action in [
        "bold",
        "italic",
        "heading",
        "subheading",
        "list",
        "numbered",
        "link",
        "quote",
        "table",
    ] {
        assert!(form.contains(&format!("data-md=\"{action}\"")), "{action}");
    }
    assert!(form.contains("aria-keyshortcuts=\"Control+B\""), "{form}");
    assert!(
        form.contains("<script type=\"module\" src=\"/static/elzevir-markdown.js\"></script>"),
        "{form}"
    );
    // A card's text has the bar without "Add image": cards hold no pictures.
    let card = form
        .split("<template class=\"pb-new\" data-kind=\"cards\">")
        .nth(1)
        .and_then(|rest| rest.split("</template>").next())
        .unwrap_or_default();
    assert!(card.contains(bar), "{card}");
    assert!(!card.contains("data-md=\"image\""), "{card}");
    // News and Markdown pages get the bar over their single text field.
    let news = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        editor,
        "",
    );
    assert!(
        news.contains("#md-image\"></use></svg></button></div>\n  <textarea id=\"content-text\""),
        "{news}"
    );
    let script = request(address, "GET", "/static/elzevir-markdown.js", "", "");
    assert!(script.contains("execCommand(\"insertText\""), "{script}");
    let icons = request(address, "GET", "/static/elzevir-icons.svg", "", "");
    for icon in [
        "list", "numbered", "link", "quote", "notice", "table", "image",
    ] {
        assert!(
            icons.contains(&format!("<symbol id=\"md-{icon}\"")),
            "{icon}"
        );
    }
}

#[test]
fn a_markdown_notice_is_a_box_with_its_label() {
    let running = running();
    let address = running.address;
    write(
        &running,
        &[
            ("kind", "news"),
            ("title", "Recesso"),
            (
                "text",
                "> [!WARNING]\n> Fechados de **24 a 26** de dezembro.\n\n> Uma citação.",
            ),
            ("audience", "opac"),
            ("published", "2000-01-01"),
            ("expires", ""),
        ],
    );
    // The notice is a box with its kind and label in the interface language (pt-BR in
    // the unit test of markdown.rs; page-builder.md, item 31); any other quote stays a quote.
    let english = request(address, "GET", "/news/1", "", "");
    assert_status(&english, 200);
    assert!(
        english.contains("<div class=\"md-notice md-notice-warning\" role=\"note\">\n<p class=\"md-notice-label\">Warning</p>\n<p>Fechados de <strong>24 a 26</strong> de dezembro.</p>\n</div>"),
        "{english}"
    );
    assert!(
        english.contains("<blockquote>\n<p>Uma citação.</p>"),
        "{english}"
    );
    // The board's excerpt keeps the words without the marker.
    let home = request(address, "GET", "/", "", "");
    assert!(home.contains("Fechados de 24 a 26 de dezembro."), "{home}");
    assert!(!home.contains("[!WARNING]"), "{home}");
}

#[test]
fn columns_hold_a_text_and_an_image_side_by_side() {
    let running = running();
    assert_status(
        &upload(running.address, &running.editor, &running.token, PNG),
        200,
    );
    let columns = |image: &str, description: &str| {
        send_page(
            &running,
            "/equipe/conteudo",
            &[
                ("title", "Espaços"),
                ("format", "blocks"),
                ("action", "publish"),
                ("block-1-type", "columns"),
                ("block-1-ratio", "wide-right"),
                ("block-1-cell-1-kind", "text"),
                (
                    "block-1-cell-1-text",
                    "## Sala de estudo\n\nAberta às **8h**. <b>x</b>",
                ),
                ("block-1-cell-2-kind", "image"),
                ("block-1-cell-2-image", image),
                ("block-1-cell-2-description", description),
                ("block-1-cell-2-caption", "Primeiro andar"),
            ],
        )
    };
    // The image must be kept and described (page-builder.md, items 13 and 30).
    let undescribed = columns("/media/1", " ");
    assert_status(&undescribed, 422);
    assert!(
        undescribed.contains(
            "Block 1, Columns, cell 2: Describe the image for patrons who cannot see it."
        ),
        "{undescribed}"
    );
    let missing = columns("/media/99", "Mesas");
    assert_status(&missing, 422);
    assert!(
        missing.contains("Block 1: the image is no longer kept; add it again."),
        "{missing}"
    );
    assert_status(&columns("/media/1", "Mesas junto à janela"), 303);
    let shown = request(running.address, "GET", "/page/espacos", "", "");
    assert_status(&shown, 200);
    assert!(
        shown.contains("<section class=\"pb-block pb-columns pb-ratio-wide-right\"><div class=\"pb-cell pb-cell-text\"><h3>Sala de estudo</h3>\n<p>Aberta às <strong>8h</strong>. &lt;b&gt;x&lt;/b&gt;</p>\n</div><figure class=\"pb-cell pb-cell-image\"><img src=\"/media/1\" alt=\"Mesas junto à janela\" loading=\"lazy\"><figcaption>Primeiro andar</figcaption></figure></section>"),
        "{shown}"
    );
    assert!(!body(&shown).contains(" style="), "{shown}");
    // The editor draws both cells, each with its fields, and the image's upload.
    let form = request(
        running.address,
        "GET",
        "/equipe/conteudo/1",
        &running.editor,
        "",
    );
    assert!(
        form.contains("<option value=\"wide-right\" selected>Wider right</option>"),
        "{form}"
    );
    assert!(
        form.contains(
            "<fieldset class=\"pb-edit-cell is-image\">\n        <legend>Right cell</legend>"
        ),
        "{form}"
    );
    assert!(
        form.contains("name=\"block-1-cell-2-description\" type=\"text\" maxlength=\"250\" value=\"Mesas junto à janela\""),
        "{form}"
    );
    assert!(
        form.contains("data-target=\"block-1-cell-2-image\""),
        "{form}"
    );
    assert!(form.contains("data-pb-add=\"columns\""), "{form}");
    // A hand-made form with a third cell is refused.
    let one = send_page(
        &running,
        "/equipe/conteudo",
        &[
            ("title", "Uma"),
            ("format", "blocks"),
            ("block-1-type", "columns"),
            ("block-1-cell-1-text", "Uma"),
            ("block-1-cell-2-text", "Duas"),
            ("block-1-cell-3-text", "Três"),
        ],
    );
    assert_status(&one, 422);
    assert!(one.contains("A Columns block has two cells."), "{one}");
}

/// The OPAC page "Horário", published, which area entries link to as page 1.
fn area_running() -> Running {
    let running = running();
    let saved = send_page(
        &running,
        "/equipe/conteudo",
        &[
            ("title", "Horário"),
            ("text", "Segunda a sexta."),
            ("action", "publish"),
        ],
    );
    assert_status(&saved, 303);
    running
}

fn area_entry(running: &Running, fields: &[(&str, &str)]) -> String {
    let mut all = vec![("csrf", running.token.as_str()), ("kind", "block")];
    all.extend_from_slice(fields);
    post(running.address, &running.editor, "/equipe/conteudo", &all)
}

fn hero_entry(place: &str) -> Vec<(&str, &str)> {
    vec![
        ("title", "Boas-vindas"),
        ("place", place),
        ("format", "blocks"),
        ("block-1-type", "hero"),
        ("block-1-title", "Bem-vindos"),
        ("block-1-tone", "dark"),
        ("block-1-height", "compact"),
        ("block-1-button-1-label", "Ver horário"),
        ("block-1-button-1-kind", "page"),
        ("block-1-button-1-page", "1"),
    ]
}

#[test]
fn area_entries_take_the_blocks_their_place_allows() {
    // docs/specs/interface/page-builder.md, item 32.
    let running = area_running();
    let (address, editor) = (running.address, running.editor.as_str());
    let entry = |fields: &[(&str, &str)]| area_entry(&running, fields);
    // A new entry starts at the OPAC home, which takes blocks; converting keeps the
    // text and offers only the places blocks may go.
    let form = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=block",
        editor,
        "",
    );
    assert!(form.contains("name=\"op\" value=\"convert\""), "{form}");
    let converted = entry(&[
        ("title", "Boas-vindas"),
        ("place", "opac_home"),
        ("text", "Olá."),
        ("op", "convert"),
    ]);
    assert_status(&converted, 200);
    assert!(
        converted.contains("name=\"block-1-text\" rows=\"8\">Olá.</textarea>"),
        "{converted}"
    );
    assert!(converted.contains("value=\"opac_footer\""), "{converted}");
    assert!(!converted.contains("value=\"opac_sign_in\""), "{converted}");
    // A sign-in entry stays in Markdown.
    let sign_in = entry(&[
        ("title", "Cartão"),
        ("place", "opac_sign_in"),
        ("text", "Use o cartão."),
        ("op", "convert"),
    ]);
    assert_status(&sign_in, 200);
    assert!(
        sign_in.contains("News and the sign-in areas are written in Markdown only."),
        "{sign_in}"
    );
    for (place, refusal) in [
        (
            "opac_footer",
            "The footer is on every page, so it takes Text and Links blocks only.",
        ),
        (
            "staff_sign_in",
            "News and the sign-in areas are written in Markdown only.",
        ),
    ] {
        let refused = entry(&hero_entry(place));
        assert_status(&refused, 422);
        assert!(refused.contains(refusal), "{refused}");
    }
}

#[test]
fn area_entries_in_blocks_span_the_homes_and_fill_the_footer() {
    // docs/specs/interface/page-builder.md, item 32.
    let running = area_running();
    let (address, editor) = (running.address, running.editor.as_str());
    let entry = |fields: &[(&str, &str)]| area_entry(&running, fields);
    // On the OPAC home the Hero spans the top, under the home's own heading, its button
    // leading to the page's address; the entry's title is not shown.
    assert_status(&entry(&hero_entry("opac_home")), 303);
    let home = request(address, "GET", "/", "", "");
    let top = home.split_once("<div class=\"home-wide\">").unwrap().1;
    assert!(
        top.find("pb-hero").unwrap() < top.find("class=\"mural\"").unwrap(),
        "{home}"
    );
    assert!(
        home.contains("<section class=\"pb-block pb-hero pb-tone-dark pb-height-compact\"><div class=\"pb-hero-body\"><h2 class=\"pb-hero-title\">Bem-vindos</h2><p class=\"pb-buttons\"><a class=\"pb-button pb-button-main\" href=\"/page/horario\">Ver horário</a>"),
        "{home}"
    );
    assert!(!home.contains("Boas-vindas"), "{home}");
    // On the staff home a button to a page only the OPAC shows is left out.
    assert_status(&entry(&hero_entry("staff_home")), 303);
    let staff = request(address, "GET", "/equipe", editor, "");
    assert!(
        staff.contains("<h2 class=\"pb-hero-title\">Bem-vindos</h2></div></section>"),
        "{staff}"
    );
    // The footer's Links show on every OPAC page.
    assert_status(
        &entry(&[
            ("title", "Atalhos"),
            ("place", "opac_footer"),
            ("format", "blocks"),
            ("block-1-type", "links"),
            ("block-1-style", "list"),
            ("block-1-button-1-label", "Horário"),
            ("block-1-button-1-kind", "page"),
            ("block-1-button-1-page", "1"),
            ("block-2-type", "text"),
            ("block-2-text", "Rua Fictícia, 100"),
        ]),
        303,
    );
    let page = request(address, "GET", "/page/horario", "", "");
    let footer = page.split_once("<footer class=\"site-footer\">").unwrap().1;
    assert!(
        footer.contains("<a class=\"pb-list-link\" href=\"/page/horario\"><span class=\"pb-list-text\"><span class=\"pb-list-label\">Horário</span></span></a>"),
        "{footer}"
    );
    assert!(
        footer.contains("<section class=\"pb-block pb-text\"><p>Rua Fictícia, 100</p>"),
        "{footer}"
    );
}

#[test]
fn the_opac_search_offers_the_library_pages_with_its_words() {
    // docs/specs/interface/page-builder.md, item 34.
    let running = running();
    let address = running.address;
    let publish = |title: &str, text: &str, audience: &str, action: &str| {
        let mut fields = vec![
            ("csrf", running.token.as_str()),
            ("kind", "page"),
            ("title", title),
            ("text", text),
            ("audience", audience),
        ];
        if !action.is_empty() {
            fields.push(("action", action));
        }
        let saved = post(address, &running.editor, "/equipe/conteudo", &fields);
        assert_status(&saved, 303);
    };
    publish(
        "Horário de funcionamento",
        "Aberta de **segunda** a sexta, das 8h às 20h.",
        "opac",
        "publish",
    );
    publish("Plantão", "Escala de segunda.", "staff", "publish");
    publish("Rascunho", "Reforma na segunda.", "opac", "");
    // The indexer runs in the background: wait for it to read the pages.
    let deadline = Instant::now() + Duration::from_mins(1);
    let found = loop {
        let found = request(address, "GET", "/search?q=SEGUNDA", "", "");
        if found.contains("library-pages") || Instant::now() > deadline {
            break found;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_status(&found, 200);
    assert!(
        found.contains("<li><a class=\"library-page-title\" href=\"/page/horario-de-funcionamento\">Horário de funcionamento</a><p class=\"library-page-excerpt\">Aberta de segunda a sexta, das 8h às 20h.</p></li>"),
        "{found}"
    );
    // A staff page and a draft are not offered; nor is a search without the words.
    assert!(!found.contains("Plantão"), "{found}");
    assert!(!found.contains("Rascunho"), "{found}");
    let other = request(address, "GET", "/search?q=biblioteca", "", "");
    assert!(!other.contains("library-pages"), "{other}");
}

#[test]
fn a_calendar_suggestion_is_private_editable_and_never_saves_itself() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches(id,name) VALUES(1,'<em>East</em>'),(2,'West');
         INSERT INTO calendar_dates(branch_id,day,open,title,description) VALUES
            (1,'2099-02-10',0,'private meeting','staff only'),
            (1,'2099-02-11',0,'repairs',NULL),
            (1,'2099-02-12',1,'exception',NULL);",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let listing = "/equipe/conteudo";
    let url = "/equipe/conteudo/nova?kind=news&closure_branch=1&closed_from=2099-02-10";
    let get = |session: &str, path: &str| request(address, "GET", path, session, "");
    assert_status(&get("", url), 303);
    let editor = sign_in(address, "editor");
    assert!(!get(&editor, listing).contains("closure_branch"));
    assert_status(&get(&editor, url), 403);
    db.execute("INSERT INTO staff_permissions SELECT id,'circulation_policy' FROM staff_accounts WHERE login='editor'",[]).unwrap();
    let editor = sign_in(address, "editor");
    assert!(get(&editor, listing).contains("closure_branch"));
    let count = || {
        db.query_row("SELECT count(*) FROM contents", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    for (path, status) in [
        (url.replace("branch=1", "branch=2"), 422),
        (url.replace("branch=1", "branch=9"), 404),
        (url.replace("kind=news", "kind=page"), 400),
        (url.replace("2099-02-10", "2000-01-01"), 422),
        (format!("{url}&closed_through=2099-02-12"), 422),
    ] {
        assert_status(&get(&editor, &path), status);
    }
    let single = get(&editor, url);
    assert_status(&single, 200);
    assert!(single.contains("closed on 2099-02-10"));
    let suggestion = get(&editor, &format!("{url}&closed_through=2099-02-11"));
    assert_status(&suggestion, 200);
    assert!(suggestion.contains("private, no-store"));
    assert!(suggestion.contains("id=\"closure-reviewed\" required"));
    assert!(suggestion.contains("&#60;em&#62;East&#60;/em&#62;"));
    assert!(!suggestion.contains("<em>East") && !suggestion.contains("private meeting"));
    assert!(!suggestion.contains("staff only"));
    assert!(suggestion.contains("closed from 2099-02-10 through 2099-02-11"));
    assert!(suggestion.contains("name=\"expires\" type=\"date\" value=\"2099-02-11\""));
    assert!(suggestion.contains("value=\"1\" selected"));
    assert!(suggestion.contains("href=\"/equipe/conteudo\""));
    let token = csrf(&suggestion);
    let fields = [
        ("csrf", token.as_str()),
        ("kind", "news"),
        ("branch", "1"),
        ("audience", "opac"),
        ("published", "2099-02-09"),
        ("expires", "2099-02-11"),
        ("title", "<em>East</em>"),
        ("text", "Edited by staff"),
    ];
    let preview = post(address, &editor, "/equipe/conteudo/previa", &fields);
    assert_status(&preview, 200);
    assert!(
        preview.contains("Edited by staff") && preview.contains("&#60;em&#62;East&#60;/em&#62;")
    );
    assert_status(&get(&editor, listing), 200);
    assert_eq!(count(), 0);
    assert_status(&post(address, &editor, listing, &fields[1..]), 403);
    assert_eq!(count(), 0);
    assert_status(&post(address, &editor, listing, &fields), 303);
    assert_eq!(count(), 1);
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='circulation_policy'",
        [],
    )
    .unwrap();
    assert_status(&get(&editor, url), 403);
}
