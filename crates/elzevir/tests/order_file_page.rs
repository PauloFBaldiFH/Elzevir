// SPDX-License-Identifier: GPL-3.0-or-later
//! Lines from a staged MARC file through the running server
//! (docs/specs/acquisitions/orders.md, item 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::baskets::{BasketCommand, BasketHeader, BasketId, BasketOutput, Baskets};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::matching::{ItemAction, Matching, OnMatch, OnNoMatch};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::vendors::{VendorCommand, VendorOutput, Vendors};
use elzevir_domain::acquisitions::basket::{BasketDraft, ItemsMade};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use elzevir_domain::catalog::MatchRule;
use elzevir_marc::{Field, Record, Subfield, Tag};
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

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: std::iter::once(Permission::StaffInterface)
                .chain(permissions.iter().copied())
                .collect(),
        }),
    );
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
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

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

/// A record titled `title`, with Koha's record number `number` in `999$c` and one `975`
/// per Item: home branch, policy, fund code and price.
fn record(title: &str, number: &str, items: &[(&str, &str)]) -> Record {
    let data = |tag: &[u8; 3], subfields: &[(u8, &str)]| Field::Data {
        tag: Tag::new(*tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    };
    let mut fields = vec![
        data(b"245", &[(b'a', title)]),
        data(b"999", &[(b'c', number), (b'd', number)]),
    ];
    for (fund, price) in items {
        fields.push(data(
            b"975",
            &[(b'a', "CEN"), (b'y', "LIVRO"), (b'f', fund), (b'p', price)],
        ));
    }
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
}

fn iso(records: &[Record]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for record in records {
        record.write_iso2709(&mut bytes).unwrap();
    }
    bytes
}

/// The CLI's import step `step` as `operator`.
fn import(data: &Path, operator: StaffId, args: &[&str]) -> String {
    let (step, rest) = args.split_first().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", &operator.0.to_string()])
        .args(rest)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// A buyer who also stages files; a branch and a policy with Koha codes; the record Koha
/// numbered 123; two funds; a vendor; a basket that makes its Items on ordering; and the
/// buyer's batch.
fn library(data: &Path) -> (BasketId, String) {
    std::fs::write(
        data.join("elzevir.toml"),
        "[acquisitions.marc_order.items]\nhome_branch = \"975$a\"\npolicy = \"975$y\"\n\
         fund = \"975$f\"\nprice = \"975$p\"\n",
    )
    .unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let keeper = account(&store, "fornecedores", &[Permission::Vendors]);
    let buyer = account(
        &store,
        "compras",
        &[Permission::Orders, Permission::Cataloguing],
    );
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table: CodeTable::Branch,
                code: "CEN".to_owned(),
                name: "Central".to_owned(),
            },
            NamedCode {
                table: CodeTable::ItemType,
                code: "LIVRO".to_owned(),
                name: "Livro".to_owned(),
            },
        ])),
    );
    let options = ImportOptions {
        origin: Some("staff-installation".into()),
        ..ImportOptions::default()
    };
    let stored = iso(&[record("Atlas Fictício", "123", &[])]);
    assert_eq!(
        import_marc21(stored.as_slice(), &store, &options)
            .unwrap()
            .imported,
        1
    );
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 1000000000, 'anyone'),
                        (2, 1, 'INF', 'inf', 'Infantil', 1000000000, 'anyone');",
        )
        .unwrap();
    let added = Vendors::change(
        &store,
        keeper,
        VendorCommand::Add(Vendor {
            name: "Livraria Fictícia".to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::new_vendor(),
        }),
    )
    .unwrap();
    let VendorOutput::Saved { id: vendor, .. } = added else {
        panic!("expected a vendor, got {added:?}")
    };
    let saved = store
        .change_baskets(
            buyer,
            BasketCommand::Add {
                send: None,
                vendor,
                header: BasketHeader {
                    basket: BasketDraft {
                        name: "Arquivo 2027".to_owned(),
                        items_made: Some(ItemsMade::Ordering),
                        ..BasketDraft::default()
                    },
                    contract: None,
                },
                today: jiff::civil::date(2027, 3, 10),
            },
        )
        .unwrap();
    let BasketOutput::Saved { id: basket, .. } = saved else {
        panic!("expected a basket, got {saved:?}")
    };
    store.shutdown().unwrap();
    (basket, staged_batch(data, buyer))
}

/// Four records staged by `buyer` and reviewed under Koha's record number: the stored
/// one, a new one with Items of two funds, one naming a fund nobody has, and one without
/// Items.
fn staged_batch(data: &Path, buyer: StaffId) -> String {
    let file = data.join("pedido.mrc");
    std::fs::write(
        &file,
        iso(&[
            record("Atlas Fictício", "123", &[("LIV", "10.00")]),
            record("Mar de Papel", "456", &[("LIV", "20.00"), ("INF", "25.00")]),
            record("Sem Fundo", "789", &[("XYZ", "5.00")]),
            record("Sem Exemplares", "321", &[]),
        ]),
    )
    .unwrap();
    let staged = import(data, buyer, &["stage", file.to_str().unwrap()]);
    let batch = staged.split_ascii_whitespace().nth(1).unwrap().to_owned();
    let matching = Matching {
        on_match: OnMatch::Ignore,
        on_no_match: OnNoMatch::CreateNew,
        items: ItemAction::Ignore,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    let recipe = data.join("recipe.json");
    std::fs::write(
        &recipe,
        serde_json::json!({"origin": "staff-installation", "matching": matching}).to_string(),
    )
    .unwrap();
    import(
        data,
        buyer,
        &["edit", &batch, "1", recipe.to_str().unwrap()],
    );
    import(data, buyer, &["preview", &batch]);
    batch
}

/// The value of the hidden field `name`.
fn field(page: &str, name: &str) -> String {
    page.split_once(&format!("name=\"{name}\" value=\""))
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// The id of the row of `table` named `name`.
fn id_of(data: &Path, table: &str, name: &str) -> String {
    let sql = match table {
        "branches" => "SELECT id FROM branches WHERE name = ?1",
        _ => "SELECT id FROM circulation_policies WHERE name = ?1",
    };
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [name], |row| row.get::<_, i64>(0))
        .unwrap()
        .to_string()
}

fn count(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_reviewed_file_s_records_make_their_lines_and_items() {
    let data = tempfile::tempdir().unwrap();
    let (basket, batch) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let page = format!("/equipe/aquisicao/cestas/{}/linhas/arquivo", basket.0);

    // The new line's search leads here, and here to the buyer's reviewed batch.
    let pick = get(
        address,
        &buyer,
        &format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0),
    );
    assert!(body(&pick).contains(&format!("href=\"{page}\"")), "{pick}");
    let listed = get(address, &buyer, &page);
    assert_status(&listed, 200);
    assert!(
        body(&listed).contains(&format!("href=\"{page}?lote={batch}\"")),
        "{listed}"
    );

    // Each record shows what its line is for and the lines it makes, or why none.
    let shown = get(address, &buyer, &format!("{page}?lote={batch}"));
    assert_status(&shown, 200);
    let shown = body(&shown);
    assert!(shown.contains("The batch has 4 records."), "{shown}");
    // The record without Items takes the fields typed on the page.
    assert!(shown.contains("its Items take the fields below"), "{shown}");
    assert!(shown.contains("name=\"item_branch\""), "{shown}");
    assert!(
        shown.contains("uses the record already in the catalog"),
        "{shown}"
    );
    assert!(
        shown.contains("creates the record with its line"),
        "{shown}"
    );
    assert!(shown.contains("LIV – Livros · 1 copy"), "{shown}");
    assert!(shown.contains("INF – Infantil · 1 copy"), "{shown}");
    assert!(
        shown.contains("No fund you may order from has the code “XYZ”."),
        "{shown}"
    );

    // Making them leaves the third out and says why.
    let made = post(
        address,
        &buyer,
        &page,
        &[
            ("csrf", &csrf(shown)),
            ("lote", &batch),
            ("revisao", &field(shown, "revisao")),
            ("fund", "1"),
            ("registro", "0"),
            ("registro", "1"),
            ("registro", "2"),
            ("registro", "3"),
            ("item_branch", &id_of(data.path(), "branches", "Central")),
            (
                "item_policy",
                &id_of(data.path(), "circulation_policies", "Livro"),
            ),
            ("item_barcode", "ARQ-100"),
        ],
    );
    assert_status(&made, 200);
    assert!(body(&made).contains("4 lines were made."), "{made}");
    assert!(
        body(&made).contains("Sem Fundo: No fund you may order from"),
        "{made}"
    );
    // The records made change what the batch's rule finds: it is reviewed again first.
    let again = get(address, &buyer, &format!("{page}?lote={batch}"));
    assert_status(&again, 303);
    assert!(
        again.contains(&format!("location: /equipe/acervo/importar/{batch}")),
        "{again}"
    );
    // The batch remembers the two records ordered, and stays listed for the third.
    let manifest = std::fs::read_to_string(
        data.path()
            .join("imports")
            .join(&batch)
            .join("manifest.json"),
    )
    .unwrap();
    assert!(manifest.contains("\"ordered\":[0,1,3]"), "{manifest}");
    assert!(body(&made).contains(&format!("?lote={batch}")), "{made}");
    lines_and_items_made(data.path());
}

/// The four lines made, the new records created once, and their Items on order.
fn lines_and_items_made(data: &Path) {
    assert_eq!(count(data, "SELECT count(*) FROM order_lines"), 4);
    // The second record was created once, for both its lines.
    assert_eq!(
        count(data, "SELECT count(DISTINCT instance_id) FROM order_lines"),
        3
    );
    assert_eq!(count(data, "SELECT count(*) FROM order_line_items"), 4);
    assert_eq!(
        count(data, "SELECT count(*) FROM items WHERE not_for_loan = -1"),
        4
    );
    assert_eq!(
        count(data, "SELECT count(*) FROM items WHERE barcode = 'ARQ-100'"),
        1
    );
    assert_eq!(
        count(
            data,
            "SELECT count(*) FROM order_lines WHERE fund_id = 2 AND quantity = 1"
        ),
        1
    );
}
