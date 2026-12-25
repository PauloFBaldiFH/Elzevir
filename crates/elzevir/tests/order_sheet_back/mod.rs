// SPDX-License-Identifier: GPL-3.0-or-later
//! A basket's spreadsheet comes back
//! (docs/specs/acquisitions/order-sheets.md, items 10 to 17; evolution roadmap item W4-14).

use super::*;

/// Posts a form with files, each field as bytes.
fn send(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &[u8])]) -> String {
    const BOUNDARY: &str = "elzevir-test-boundary";
    let mut form = Vec::new();
    for (name, value) in fields {
        let file = if *name == "file" {
            "; filename=\"pedido\""
        } else {
            ""
        };
        write!(
            form,
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"{file}\r\n\r\n"
        )
        .unwrap();
        form.extend_from_slice(value);
        form.extend_from_slice(b"\r\n");
    }
    write!(form, "--{BOUNDARY}--\r\n").unwrap();
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.0\r\nHost: localhost\r\n{session}\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: {}\r\n\r\n",
        form.len()
    )
    .unwrap();
    stream.write_all(&form).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

/// The value of the hidden field `name`, without the marks of HTML.
fn hidden(page: &str, name: &str) -> String {
    let (_, rest) = page
        .split_once(&format!("name=\"{name}\" value=\""))
        .unwrap();
    rest.split_once('"')
        .unwrap()
        .0
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&#38;", "&")
}

/// A basket with two lines, the buyer signed in, and what the steps below repeat.
struct Desk {
    data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    buyer: String,
    token: String,
    basket: String,
    back: String,
}

impl Desk {
    fn open() -> Self {
        let data = tempfile::tempdir().unwrap();
        let (basket, instance) = library(data.path());
        group_and_record(data.path(), basket, instance);
        let (server, address) = start(data.path());
        let buyer = sign_in(address, "compras");
        let basket = format!("/equipe/aquisicao/cestas/{}", basket.0);
        let new_line = format!("{basket}/linhas/nova");
        let token = csrf(body(&get(address, &buyer, &basket)));
        for (price, note) in [("20.12", "=1+1"), ("7", "Segunda")] {
            let saved = post(
                address,
                &buyer,
                &new_line,
                &[
                    ("csrf", &token),
                    ("record", &instance.0.to_string()),
                    ("fund", "1"),
                    ("currency", "USD"),
                    ("quantity", "2"),
                    ("list_price", price),
                    ("discount", "10"),
                    ("tax_rate", "5"),
                    ("note", note),
                ],
            );
            assert_status(&saved, 303);
        }
        Self {
            data,
            _server: server,
            address,
            buyer,
            token,
            back: format!("{basket}/planilha/trazer"),
            basket,
        }
    }

    fn preview(&self, file: &[u8]) -> String {
        let fields: [(&str, &[u8]); 2] = [("csrf", self.token.as_bytes()), ("file", file)];
        let page = send(self.address, &self.buyer, &self.back, &fields);
        assert_status(&page, 200);
        page
    }

    /// Confirms `preview` with `choices`.
    fn confirm(&self, preview: &str, choices: &[(&str, &str)]) -> String {
        let (sheet, seen) = (hidden(preview, "sheet"), hidden(preview, "seen"));
        let mut fields = vec![
            ("csrf", self.token.as_bytes()),
            ("sheet", sheet.as_bytes()),
            ("seen", seen.as_bytes()),
        ];
        fields.extend(
            choices
                .iter()
                .map(|(name, value)| (*name, value.as_bytes())),
        );
        let page = send(self.address, &self.buyer, &self.back, &fields);
        assert_status(&page, 200);
        page
    }

    /// Each line's title, copies, list price and note.
    fn lines(&self) -> Vec<(String, u16, i64, String)> {
        let db = rusqlite::Connection::open(self.data.path().join("elzevir.db")).unwrap();
        let mut found = db
            .prepare(
                "SELECT i.title, l.quantity, l.list_price, l.note FROM order_lines l
                 JOIN instances i ON i.id = l.instance_id ORDER BY l.id",
            )
            .unwrap();
        found
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn holds(page: &str, facts: &[&str]) {
    for fact in facts {
        assert!(page.contains(fact), "{fact}: {page}");
    }
}

/// The sheet as the purchasing office sends it back.
fn returned(went: &str) -> String {
    let mut lines: Vec<String> = rows(went).into_iter().map(str::to_owned).collect();
    let (first, count) = (lines[1].clone(), lines[0].split(';').count());
    // Three copies at 1,234.56 with the marks of another country, and another title.
    lines[1] = first
        .replace(";2;20.12;", ";3;1.234,56;")
        .replace("Romance Fictício das Marés", "Outro título");
    assert_ne!(lines[1], first);
    // The second line is gone; two titles arrive, one known by an ISBN without its zero.
    lines.truncate(2);
    let place = |heading: &str| {
        lines[0]
            .split(';')
            .position(|name| name == heading)
            .unwrap()
    };
    let row = |cells: &[(&str, &str)]| {
        let mut row = vec![""; count];
        for (heading, value) in cells {
            row[place(heading)] = value;
        }
        row.join(";")
    };
    let added = [
        row(&[
            ("Title", "Contos Fictícios"),
            ("Copies", "4"),
            ("List price", "10,50"),
            ("Fund code", "liv"),
        ]),
        row(&[("ISBN", "306406152"), ("List price", "5.00")]),
        row(&[("Copies", "9")]),
    ];
    lines.extend(added);
    lines.join("\r\n")
}

/// Someone else orders six copies of the line that the sheet added.
fn order_six(desk: &Desk) {
    let path = "/equipe/aquisicao/linhas/3";
    let form = get(desk.address, &desk.buyer, path);
    let changed = post(
        desk.address,
        &desk.buyer,
        path,
        &[
            ("csrf", &desk.token),
            ("row_version", &hidden(&form, "row_version")),
            ("fund", "1"),
            ("quantity", "6"),
            ("fund_confirmed", "1"),
            ("list_price", "10.50"),
            ("discount", ""),
            ("tax_rate", ""),
        ],
    );
    assert_status(&changed, 303);
}

/// The whole journey: the sheet goes out, is changed, and comes back; nothing is written
/// before the confirmation, and sending it twice writes nothing twice.
#[test]
fn a_sheet_goes_out_and_comes_back() {
    let desk = Desk::open();
    let (address, buyer) = (desk.address, desk.buyer.as_str());
    let link = format!("href=\"{}\"", desk.back);
    holds(&get(address, buyer, &desk.basket), &[&link]);
    let sheet = format!("{}/planilha?formato=semicolon", desk.basket);
    let went = get(address, buyer, &sheet);
    let before = desk.lines();

    // As it went out, it changes nothing.
    let same = desk.preview(body(&went).as_bytes());
    holds(
        &same,
        &["2 rows change nothing.", "There is nothing to write."],
    );

    let file = returned(&went);
    let preview = desk.preview(file.as_bytes());
    holds(
        &preview,
        &[
            "Copies: 2 → 3",
            "List price: 20.12 → 1234.56",
            "Different in the file, but not changed from here: Title.",
            "Contos Fictícios",
            "This basket, or a row above, already orders this title.",
            "The row has no order line number, title or ISBN.",
            "Lines the file no longer has",
            "name=\"row\" value=\"2\" checked",
            "name=\"row\" value=\"3\" checked",
            "name=\"row\" value=\"4\">",
            "name=\"remove\" value=\"2\">",
        ],
    );
    assert!(!preview.contains("name=\"row\" value=\"5\""), "{preview}");
    assert_eq!(desk.lines(), before, "a preview writes nothing");

    // 1,234.56 dollars at 5 are past the fund's 1,000: the line stays until it is said.
    let choices = [("row", "2"), ("row", "3"), ("remove", "2")];
    let done = desk.confirm(&preview, &choices);
    holds(
        &done,
        &[
            "Lines changed: 0. Lines added: 1. Lines taken out: 1.",
            "This line costs more than the fund has left",
        ],
    );
    let again = desk.confirm(
        &preview,
        &[("row", "2"), ("row", "3"), ("past_limits", "1")],
    );
    holds(
        &again,
        &[
            "Lines changed: 1. Lines added: 0. Lines taken out: 0.",
            "The basket got new lines after this preview",
        ],
    );
    let now = desk.lines();
    assert_eq!(now.len(), 2, "{now:?}");
    assert_eq!(
        now[0],
        (before[0].0.clone(), 3, 1_234_560_000, "=1+1".to_owned())
    );
    assert_eq!((now[1].0.as_str(), now[1].1), ("Contos Fictícios", 4));
    assert_eq!(now[1].2, 10_500_000);

    // Someone else's change in between wins, and the row says so.
    let stale = desk.preview(
        body(&get(address, buyer, &sheet))
            .replace(";4;", ";5;")
            .as_bytes(),
    );
    order_six(&desk);
    let left = desk.confirm(&stale, &[("row", "3"), ("past_limits", "1")]);
    holds(&left, &["Lines changed: 0.", "Row 3, Contos Fictícios:"]);
    assert_eq!(desk.lines()[1].1, 6);
}

/// The body of `path` as bytes.
fn fetch(address: SocketAddr, session: &str, path: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.0\r\nHost: localhost\r\n{session}\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let head = response
        .windows(4)
        .position(|four| four == b"\r\n\r\n")
        .unwrap();
    response.split_off(head + 4)
}

/// The other kinds of file come back as they went out.
#[test]
fn every_kind_of_file_comes_back_unchanged() {
    let desk = Desk::open();
    for kind in ["xlsx", "ods", "comma", "tab"] {
        let path = format!("{}/planilha?formato={kind}", desk.basket);
        let file = fetch(desk.address, &desk.buyer, &path);
        let page = desk.preview(&file);
        holds(
            &page,
            &["2 rows change nothing.", "There is nothing to write."],
        );
    }
}

/// What is no sheet, or comes from whom may not, writes nothing.
#[test]
fn a_file_that_cannot_be_read_says_why() {
    let desk = Desk::open();
    for (file, says) in [
        (&b""[..], "No file was sent."),
        (b"a;b\n1;2\n", "No row at the top of the file"),
        (b"PK\x03\x04 broken", "This file is not a spreadsheet"),
        (
            b"Title;Copies;copies\nA;1;1\n",
            "The column Copies is in the file twice.",
        ),
    ] {
        let page = desk.preview(file);
        holds(&page, &[says, "role=\"alert\""]);
    }
    let long = format!("Title\n{}", "A\n".repeat(1_001));
    holds(&desk.preview(long.as_bytes()), &["over the limit"]);
    let large = vec![b'a'; (2 << 20) + 2];
    holds(&desk.preview(&large), &["over the limit"]);

    let fields: [(&str, &[u8]); 2] = [("csrf", b"other"), ("file", b"Title\nA\n")];
    let forged = send(desk.address, &desk.buyer, &desk.back, &fields);
    assert_status(&forged, 403);
    for (login, status) in [("cat", 403), ("colega", 303)] {
        let other = sign_in(desk.address, login);
        assert_status(&get(desk.address, &other, &desk.back), status);
        assert_status(&send(desk.address, &other, &desk.back, &fields), status);
    }
    assert_eq!(desk.lines().len(), 2);
}

/// A basket that makes its Items on ordering takes their place from the page.
#[test]
fn new_copies_take_their_place_from_the_page() {
    let desk = Desk::open();
    let db = rusqlite::Connection::open(desk.data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "UPDATE baskets SET items_made = 'ordering';
         INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Central');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Empréstimo');",
    )
    .unwrap();
    let preview = desk.preview("Title;Copies;Fund code\nContos;2;LIV\n".as_bytes());
    holds(
        &preview,
        &[
            "The file has no column with the order line number",
            "name=\"item_branch\"",
            "name=\"item_policy\"",
        ],
    );
    let left = desk.confirm(&preview, &[("row", "2")]);
    holds(&left, &["Lines added: 0."]);
    let done = desk.confirm(
        &preview,
        &[("row", "2"), ("item_branch", "1"), ("item_policy", "1")],
    );
    holds(&done, &["Lines added: 1."]);
    let items: i64 = db
        .query_row("SELECT count(*) FROM order_line_items", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(items, 2);
}
