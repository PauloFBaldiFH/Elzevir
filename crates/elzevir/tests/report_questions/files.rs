// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole of a report as a file (docs/specs/operations/reports.md, "Report files").

use std::io::{BufRead as _, BufReader, Cursor, Read, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::{STUDIO, import, run, shelve, stacks};

/// Every Item of the branches asked for.
fn shelf_list() -> Value {
    json!({
        "version": 2, "entity": "item", "questions": [{"name": "branch"}],
        "show": {"rows": {
            "columns": [
                {"field": "barcode"}, {"field": "instance.work.title", "title": "=Title"},
                {"field": "price"}, {"field": "last_seen"}, {"field": "lost"}, {"field": "id"}
            ],
            "order": [{"by": "id"}]
        }},
        "filter": {"where": {"field": "home_branch.id", "is": {"one_of_answers": "branch"}}}
    })
}

/// Sends the form of a result, and gives the headers and the body.
pub(super) fn download(addr: SocketAddr, who: &str, path: &str, form: &str) -> (String, Vec<u8>) {
    let token = csrf(&request(addr, "GET", path, who, "")).to_owned();
    let body = format!("csrf={token}&size=50&{form}");
    let mut stream = TcpStream::connect(addr).unwrap();
    let patience = Some(Duration::from_secs(70));
    stream.set_read_timeout(patience).unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.0\r\nHost: localhost\r\n{who}\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reader = BufReader::new(stream);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut headers).unwrap() > 0, "{headers}");
    }
    let mut body = Vec::new();
    reader.read_to_end(&mut body).unwrap();
    (headers, body)
}

/// The one sheet of a workbook, as its XML.
fn sheet(file: Vec<u8>, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut xml = String::new();
    let mut part = zip.by_name(name).unwrap();
    part.read_to_string(&mut xml).unwrap();
    xml
}

const ODS: &str = "content.xml";
const XLSX: &str = "xl/worksheets/sheet1.xml";

#[test]
fn a_report_is_downloaded_whole_in_the_order_and_with_the_answers_of_the_page() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let named = import(addr, &sender, "Estante: preços", &shelf_list());
    assert_status(&named, 303);
    let path = format!("{STUDIO}/1/rodar");
    let page = run(addr, &sender, &path, "q.branch=72&size=20&sort=-1");
    assert!(page.contains("300 lines in the whole report."));
    assert!(page.contains(r#"<button name="format" value="xlsx">XLSX</button>"#));
    // English writes a decimal point, so the comma stands between cells.
    assert!(page.contains(r#"name="csv_semicolon" value="true">"#));

    let file = |form: &str| download(addr, &sender, &path, &format!("q.branch=72&{form}"));
    let (headers, body) = file("sort=-1&format=csv&csv_semicolon=true&csv_bom=true");
    assert!(headers.starts_with("HTTP/1.0 200"), "{headers}");
    assert!(headers.contains(
        "content-disposition: attachment; filename*=UTF-8''Estante-%20pre%C3%A7os.csv\r\n"
    ));
    assert!(headers.contains("cache-control: no-store"));
    let text = String::from_utf8(body).unwrap();
    let lines: Vec<_> = text.split("\r\n").collect();
    assert_eq!(
        lines.len(),
        302,
        "headings, 300 lines, and the end of the last"
    );
    assert_eq!(
        lines[0],
        "\u{feff}Barcode;'=Title;Price;Last seen on;Lost;Item ID"
    );
    assert_eq!(
        lines[1],
        "C1200;Tales <of> the sea;10.50;2026-01-05;No;8200"
    );
    assert_eq!(
        lines[300],
        "C0004;Tales <of> the sea;10.50;2026-01-05;No;7004"
    );
    let (_, plain) = file("format=csv");
    assert!(plain.starts_with(b"Barcode,'=Title,Price"));
    let (_, tabs) = file("format=tsv");
    assert!(tabs.starts_with(b"Barcode\t'=Title\tPrice"));

    let (_, body) = file("format=json");
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["title"], "Estante: preços");
    assert_eq!(json["columns"][1], "=Title");
    assert_eq!(json["total"], 300);
    assert_eq!(json["rows"].as_array().unwrap().len(), 300);
    let first = json!([
        "C0004",
        "Tales <of> the sea",
        10.5,
        "2026-01-05",
        "No",
        7004
    ]);
    assert_eq!(json["rows"][0], first);

    let ods = sheet(file("format=ods").1, ODS);
    assert_eq!(ods.matches("<table:table-row>").count(), 301);
    assert!(ods.contains(r#"office:value-type="float" office:value="10.50""#));
    let xlsx = sheet(file("format=xlsx").1, XLSX);
    assert_eq!(xlsx.matches("<row>").count(), 301);
    assert!(xlsx.contains(">=Title</t>") && xlsx.contains("<c><v>10.50</v></c>"));

    // Each file is in the list of what ran, and its answers are nowhere.
    let studio = request(addr, "GET", STUDIO, &sender, "");
    assert_eq!(studio.matches("All matching rows").count(), 6);
    assert!(studio.contains("ODS") && studio.contains("XLSX"));
}

#[test]
fn a_file_is_refused_on_the_page_with_what_to_do() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let (sender, recipient) = (sign_in(addr, "sender"), sign_in(addr, "recipient"));
    assert_status(&import(addr, &sender, "Shelf", &shelf_list()), 303);
    let own = format!("{STUDIO}/1/rodar");
    let history = request(addr, "GET", &format!("{STUDIO}/1/historico"), &sender, "");
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let grant = format!("csrf={}&revision=1&login=recipient", csrf(&history));
    let share = format!("{STUDIO}/1/compartilhar");
    assert_status(&request(addr, "POST", &share, &headers, &grant), 303);

    // An account that may read the report but not take it away.
    let received = format!("{STUDIO}/recebido/1/1");
    let page = run(addr, &recipient, &received, "q.branch=71");
    assert!(page.contains("900 lines") && !page.contains(r#"name="format""#));
    let refused = run(addr, &recipient, &received, "q.branch=71&format=csv");
    assert_status(&refused, 403);
    assert!(refused.contains("Your account may not download reports."));

    assert_status(&run(addr, &sender, &own, "q.branch=71&format=pdf"), 400);
    assert_status(&run(addr, &sender, &own, "q.branch=9&format=csv"), 422);
    db.execute("UPDATE works SET title = printf('%.40000c', 'x')", [])
        .unwrap();
    let long = run(addr, &sender, &own, "q.branch=71&format=xlsx");
    assert_status(&long, 422);
    assert!(long.contains("too long for XLSX, which holds at most 32,767 characters"));
    // The answers stay for another format.
    assert!(long.contains(r#"value="71" checked"#));
    let noted: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'reports.run' AND command LIKE '%Full%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(noted, 0, "a file that was refused did not run");
}

/// A line of what Linux says of the memory of the server, in KiB. No other system says it.
fn memory(server: u32, line: &str) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{server}/status")).ok()?;
    let line = status.lines().find_map(|found| found.strip_prefix(line))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// Forgets the most memory the server held so far, and returns what it holds now.
fn held(server: u32) -> Option<u64> {
    std::fs::write(format!("/proc/{server}/clear_refs"), "5").ok()?;
    memory(server, "VmRSS")
}

#[test]
fn a_file_of_300_000_lines_has_them_all_and_takes_no_more_memory() {
    const LINES: usize = 300_000;
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, LINES);
    let (server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    assert_status(&import(addr, &sender, "Shelf", &shelf_list()), 303);
    let path = format!("{STUDIO}/1/rodar");
    let every = "q.branch=71&q.branch=72";
    let page = run(addr, &sender, &path, every);
    assert!(page.contains("300000 lines in the whole report."), "{page}");

    // What writing each file adds to what the server holds, also sorted by a title, which no
    // index gives. To start it once took more than any file does, and not always the same, so
    // the most it ever held says nothing of them. A file takes 10 MiB or so, whatever its
    // lines; these, all in memory, take over 80 MiB.
    for format in ["csv", "tsv", "json", "ods", "xlsx"] {
        let before = held(server.0.id());
        let began = std::time::Instant::now();
        let form = format!("{every}&sort=2&format={format}");
        let (headers, body) = download(addr, &sender, &path, &form);
        assert!(headers.starts_with("HTTP/1.0 200"), "{format}: {headers}");
        let (bytes, took) = (body.len(), began.elapsed());
        println!("{format}: {bytes} bytes in {took:?}");
        if let Some((before, most)) = before.zip(memory(server.0.id(), "VmHWM")) {
            let added = most.saturating_sub(before);
            println!("{format}: {added} KiB over {before} KiB");
            assert!(added < 32 * 1024, "{format}: {added} KiB over {before} KiB");
        }
        assert_eq!(count(format, body), LINES, "{format}");
    }
}

/// The lines of a file besides its headings.
fn count(format: &str, body: Vec<u8>) -> usize {
    match format {
        "json" => {
            let json: Value = serde_json::from_slice(&body).unwrap();
            let rows = json.get("rows").and_then(Value::as_array).unwrap().len();
            assert_eq!(json.get("total"), Some(&rows.into()));
            rows
        }
        "ods" => sheet(body, ODS).matches("<table:table-row>").count() - 1,
        "xlsx" => sheet(body, XLSX).matches("<row>").count() - 1,
        _ => String::from_utf8(body).unwrap().matches("\r\n").count() - 1,
    }
}
