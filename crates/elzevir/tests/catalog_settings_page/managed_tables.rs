// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-04b through the running server: generation follows the selected managed section,
//! a preview made before a switch is refused on apply, and saved Items keep their
//! call numbers through takeover, restart and rollback.
use super::*;
use elzevir_app::call_number::preview::{Baseline, Submission};
use elzevir_app::call_number::versions::{Change, Command, Impact};
use elzevir_app::catalog_settings::CatalogSettingsStore;
use elzevir_domain::call_number::AuthorTable;
use serde_json::{Value, json};

/// Synthetic rows for every initial, so any heading of the sample record matches.
fn rows(first: u32) -> String {
    ('a'..='z')
        .zip(first..)
        .fold(String::new(), |mut text, (letter, number)| {
            writeln!(text, "{letter}a {number}").unwrap();
            text
        })
}

fn file() -> String {
    format!("{}@table kids\n{}", rows(100), rows(200))
}

fn store(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn chief(data: &Path) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT id FROM staff_accounts WHERE login = 'chief'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

/// Publish `text` to `section` through the reviewed path, with the server stopped.
fn publish(data: &Path, section: &str, text: &str, baseline: &str) {
    let store = store(data);
    let file = AuthorTable::parse(&file()).unwrap().0;
    let mapping = serde_json::from_value(json!({"encoding":"utf8","section":section})).unwrap();
    let profiles = store.profiles().unwrap();
    let input = Submission {
        bytes: text.as_bytes(),
        mapping: &mapping,
        baseline: match baseline {
            "file" => Baseline::File(&file),
            _ => Baseline::New(Some(&file)),
        },
        source: "Synthetic",
        edition: "2",
        system: None,
        profiles: &profiles,
    };
    let (review, _) = input.review().unwrap();
    let command = review.confirm(&input).unwrap();
    store
        .submit_as(chief(data), WriteCommand::AuthorTable(Box::new(command)))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

fn roll_back(data: &Path, section: &str, expected: i64, version: i64) {
    let store = store(data);
    let command = Command {
        section: section.into(),
        expected,
        impact: Impact::review(section, &store.profiles().unwrap()).unwrap(),
        change: Change::Rollback { version },
    };
    store
        .submit_as(chief(data), WriteCommand::AuthorTable(Box::new(command)))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap()
}

/// The first digit of a notation such as `S207`, which says which rows supplied it.
fn digit(notation: &str) -> Option<char> {
    notation.chars().nth(1)
}

fn saved_call_numbers(data: &Path) -> Vec<(i64, Option<String>)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare("SELECT id, call_number FROM items ORDER BY id")
        .unwrap();
    statement
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// A signed-in chief on a running server, with the JSON calls of the Items grid.
struct Desk {
    _server: Server,
    address: SocketAddr,
    session: String,
    token: String,
    grid: String,
}

impl Desk {
    fn open(data: &Path, instance: i64) -> Self {
        let (server, address) = start(data);
        let session = sign_in(address, "chief");
        let token = csrf(&request(address, "GET", PAGE, &session, ""));
        let grid = format!("/equipe/acervo/instancia/{instance}/exemplares");
        Self {
            _server: server,
            address,
            session,
            token,
            grid,
        }
    }

    fn json(&self, path: &str, body: &Value) -> Value {
        let headers = format!(
            "{}Content-Type: application/json\r\nX-Elzevir-Csrf: {}\r\n",
            self.session, self.token
        );
        let response = request(self.address, "POST", path, &headers, &body.to_string());
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        serde_json::from_str(body).unwrap()
    }

    /// The value and pin of a one-row preview with `name`.
    fn preview(&self, name: &str) -> (String, Value) {
        let body = json!({"name":name,"choice":"","volume":"",
            "rows":[{"copy":"","inventory":""}]});
        let answer = self.json(&format!("{}/chamada", self.grid), &body);
        let value = answer.pointer("/values/0").unwrap().as_str().unwrap();
        let why = answer.pointer("/sources/0/why").unwrap().as_str().unwrap();
        assert!(why.starts_with("Entry: "), "{why}");
        let pinned = json!({"pin":field(&answer, "pin"),"names":field(&answer, "names")});
        (value.to_owned(), pinned)
    }

    fn current(&self, pinned: &Value) -> Value {
        self.json(&format!("{}/chamada/vigente", self.grid), pinned)
    }

    fn profile(&self, version: &str, name: &str, section: &str) -> String {
        let fields = [
            ("csrf", self.token.as_str()),
            ("row_version", version),
            ("name", name),
            ("action", "create"),
            ("scheme", "primary"),
            ("method", "table"),
            ("mark", "none"),
            ("edition", "later"),
            ("copy", "later"),
            ("layout", "{notation}"),
            ("separator", " "),
            ("table_name", section),
        ];
        post(
            self.address,
            &self.session,
            "/equipe/admin/catalogo/chamada",
            &fields,
        )
    }
}

#[test]
fn a_switch_refuses_earlier_previews_and_never_renumbers_saved_items() {
    let data = tempfile::tempdir().unwrap();
    let (instance, _) = catalog(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    std::fs::write(data.path().join("authors.txt"), file()).unwrap();
    let saved = saved_call_numbers(data.path());
    let desk = Desk::open(data.path(), instance);
    assert_status(&desk.profile("1", "Children", "kids"), 303);
    // A section that no source holds cannot be selected yet.
    assert_status(&desk.profile("2", "Junior", "junior"), 422);
    let (from_file, file_pin) = desk.preview("Children");
    assert_eq!(digit(&from_file), Some('2'), "{from_file}");
    assert_eq!(*field(&desk.current(&file_pin), "current"), true);
    let mut forged = file_pin.clone();
    *forged.get_mut("pin").unwrap() = json!("0".repeat(64));
    let refused = desk.current(&forged);
    assert_eq!(*field(&refused, "current"), false);
    assert!(
        field(&refused, "message")
            .as_str()
            .unwrap()
            .contains("Nothing was applied"),
        "{refused}"
    );
    let headers = format!("{}Content-Type: application/json\r\n", desk.session);
    let path = format!("{}/chamada/vigente", desk.grid);
    let unsigned = request(desk.address, "POST", &path, &headers, &file_pin.to_string());
    assert_status(&unsigned, 403);
    drop(desk);

    // Takeover of the file section with new numbers, and a new managed section.
    publish(data.path(), "kids", &rows(300), "file");
    publish(data.path(), "junior", &rows(400), "new");
    let desk = Desk::open(data.path(), instance);
    let (managed, managed_pin) = desk.preview("Children");
    assert_eq!(digit(&managed), Some('3'), "{managed}");
    assert_eq!(*field(&desk.current(&file_pin), "current"), false);
    assert_eq!(*field(&desk.current(&managed_pin), "current"), true);
    let page = request(desk.address, "GET", PAGE, &desk.session, "");
    assert!(page.contains("value=\"junior\""), "managed section listed");
    assert_status(&desk.profile("2", "Junior", "junior"), 303);
    assert_eq!(digit(&desk.preview("Junior").0), Some('4'));
    // Unrelated profiles and sections leave an earlier preview current.
    assert_eq!(*field(&desk.current(&managed_pin), "current"), true);
    drop(desk);

    roll_back(data.path(), "kids", 1, 0);
    let desk = Desk::open(data.path(), instance);
    let (rolled, _) = desk.preview("Children");
    assert_eq!(
        rolled, from_file,
        "the captured file baseline is selected again"
    );
    assert_eq!(*field(&desk.current(&managed_pin), "current"), false);
    drop(desk);
    assert_eq!(saved_call_numbers(data.path()), saved);
}

#[test]
fn inspection_and_upload_comparison_read_the_section_generation_uses() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    std::fs::write(data.path().join("authors.txt"), file()).unwrap();
    publish(data.path(), "kids", &rows(300), "file");
    publish(data.path(), "junior", &rows(400), "new");
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |query: &str| request(address, "GET", &format!("{PAGE}?{query}"), &admin, "");
    let kids = get("section=kids&heading=Ab");
    assert!(kids.contains("<strong>A300</strong>"), "{kids}");
    for text in ["Source: saved version", "Synthetic", "replaces the section"] {
        assert!(kids.contains(text), "{text}");
    }
    let default = get("heading=Ab");
    assert!(default.contains("<strong>A100</strong>"));
    assert!(default.contains("Source: startup file"));
    assert!(!default.contains("replaces the section"));
    let junior = get("section=junior&heading=Ab");
    assert!(junior.contains("<strong>A400</strong>"));
    assert!(!junior.contains("replaces the section"), "new section");
    assert!(junior.contains("value=\"junior\""));
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    let compare = |section: &str| {
        request(
            address,
            "POST",
            &format!("/equipe/admin/catalogo/tabela/previa?encoding=utf8&section={section}"),
            &format!("{admin}X-CSRF-Token: {token}\r\nContent-Type: application/octet-stream\r\n"),
            "aa 300",
        )
    };
    // The upload matches the saved kids version, not the shadowed file rows.
    let same = compare("kids");
    assert_status(&same, 200);
    assert!(same.contains(r#""changed":0"#), "{same}");
    assert!(compare("").contains(r#""changed":1"#));
    drop(server);

    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE author_table_versions SET content = 'damaged' WHERE section = 'junior'",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let damaged = request(
        address,
        "GET",
        &format!("{PAGE}?section=junior&heading=Ab"),
        &admin,
        "",
    );
    assert_status(&damaged, 200);
    assert!(damaged.contains("failed verification"), "{damaged}");
    assert!(!damaged.contains("<strong>A4"));
    let token = csrf(&damaged);
    let refused = request(
        address,
        "POST",
        "/equipe/admin/catalogo/tabela/previa?encoding=utf8&section=junior",
        &format!("{admin}X-CSRF-Token: {token}\r\nContent-Type: application/octet-stream\r\n"),
        "aa 400",
    );
    assert_status(&refused, 422);
    assert!(refused.contains("unverified"), "{refused}");
}
