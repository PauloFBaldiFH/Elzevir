// SPDX-License-Identifier: GPL-3.0-or-later
//! A file with a damaged record, one in another character set, one whose records cannot be
//! compared, a second confirmation and one that stopped midway
//! (docs/specs/catalog/import.md, items 2a to 2e and 10 to 14).

use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::StaffId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

use super::*;

/// A signed-in person who reads in Portuguese.
pub(super) struct Desk {
    address: SocketAddr,
    cookie: String,
    token: String,
}

impl Desk {
    pub(super) fn new(address: SocketAddr) -> Self {
        let cookie = sign_in(address, "ana");
        let home = request(address, "GET", IMPORT, &format!("Cookie: {cookie}\r\n"), "");
        Self {
            address,
            cookie,
            token: csrf(&home).to_owned(),
        }
    }

    fn headers(&self) -> String {
        format!(
            "Cookie: {}\r\nAccept-Language: pt-BR,pt;q=0.9\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n",
            self.cookie
        )
    }

    pub(super) fn get(&self, url: &str) -> String {
        request(self.address, "GET", url, &self.headers(), "")
    }

    pub(super) fn post(&self, url: &str, revision: u64, more: &str) -> String {
        let body = format!("csrf={}&revision={revision}{more}", self.token);
        request(self.address, "POST", url, &self.headers(), &body)
    }
}

/// Stages `file` in the terminal as person `operator`, and answers the page of the batch.
pub(super) fn staged(data: &Path, operator: StaffId, file: &[u8]) -> String {
    let source = data.join("source");
    std::fs::write(&source, file).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage", "--data-dir"])
        .arg(data)
        .args(["--operator", &operator.0.to_string()])
        .arg(&source)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let output = String::from_utf8(output.stdout).unwrap();
    format!(
        "{IMPORT}/{}",
        output.split_ascii_whitespace().nth(1).unwrap()
    )
}

/// An ISO 2709 record with the given control fields and title.
pub(super) fn iso(control: &[(&str, &str)], title: &[u8]) -> Vec<u8> {
    let mut fields: Vec<(&str, Vec<u8>)> = control
        .iter()
        .map(|(tag, value)| (*tag, value.as_bytes().to_vec()))
        .collect();
    fields.push(("245", [b"10\x1fa", title].concat()));
    let (mut directory, mut body) = (Vec::new(), Vec::new());
    for (tag, value) in fields {
        write!(directory, "{tag}{:04}{:05}", value.len() + 1, body.len()).unwrap();
        body.extend(value);
        body.push(0x1e);
    }
    let base = 24 + directory.len() + 1;
    let length = base + body.len() + 1;
    [
        format!("{length:05}nam a22{base:05}   4500").into_bytes(),
        directory,
        b"\x1e".to_vec(),
        body,
        b"\x1d".to_vec(),
    ]
    .concat()
}

/// `count` records with their own numbers, which say whose they are.
pub(super) fn numbered(count: u32) -> Vec<Vec<u8>> {
    (1..=count)
        .map(|number| {
            let control = [("001", &*format!("FIC{number}")), ("003", "XX-XxFIC")];
            iso(&control, format!("Livro fictício {number}").as_bytes())
        })
        .collect()
}

pub(super) fn says(page: &str, texts: &[&str]) {
    for said in texts {
        assert!(page.contains(said), "{said}: {page}");
    }
}

pub(super) fn started() -> (tempfile::TempDir, StaffId, Server, SocketAddr) {
    let data = tempfile::tempdir().unwrap();
    let operator = account(data.path());
    let (server, address) = start(data.path());
    (data, operator, server, address)
}

#[test]
fn a_damaged_record_is_left_out_from_the_screen_and_the_others_enter() {
    let (data, operator, server, address) = started();
    let desk = Desk::new(address);
    let mut file = numbered(3);
    file[1][4] += 1;
    let url = staged(data.path(), operator, &file.concat());
    let review = desk.post(&format!("{url}/prever"), 1, "");
    assert_status(&review, 200);
    says(
        &review,
        &[
            "1 registro não pôde ser lido",
            "o tamanho anotado nele não é o que ele tem",
            "Deixar de fora e continuar",
        ],
    );
    assert_status(&desk.post(&format!("{url}/confirmar"), 1, ""), 409);

    let rule = format!("{url}/regra");
    let left = desk.post(&rule, 1, "&action=leave_out_unreadable");
    assert_status(&left, 303);
    let review = desk.post(&format!("{url}/prever"), 2, "");
    says(
        &review,
        &["fica de fora da importação", "Não deixar de fora"],
    );
    let confirmed = desk.post(&format!("{url}/confirmar"), 2, "");
    assert_status(&confirmed, 303);
    let result = header(&confirmed, "location");
    says(&desk.get(result), &["Registros com defeito no arquivo"]);
    let report = desk.get(&format!("{result}?download=true"));
    let report: serde_json::Value =
        serde_json::from_str(report.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(report["receipt"]["stored"], 2);
    assert_eq!(report["receipt"]["unreadable"], 1);
    assert_eq!(report["refusals"][0]["record"], 2);
    drop(server);
    assert_eq!(records(data.path()).len(), 2);
}

#[test]
fn the_accents_of_the_file_are_chosen_on_the_screen() {
    let (data, operator, _server, address) = started();
    let desk = Desk::new(address);
    // The title below, with its accents in Latin-1.
    let file = iso(&[("001", "1")], b"Educa\xe7\xe3o em S\xe3o Jo\xe3o");
    let url = staged(data.path(), operator, &file);
    let review = desk.post(&format!("{url}/prever"), 1, "");
    assert_status(&review, 200);
    says(
        &review,
        &["letras que não existem em português", "Acentos do arquivo"],
    );
    assert!(!review.contains("Educação em São João"), "{review}");

    let rule = format!("{url}/regra");
    let refused = desk.post(&rule, 1, "&action=charset&charset=outro");
    assert_status(&refused, 422);
    says(&refused, &["Escolha uma das opções de acentos."]);
    assert_status(&desk.post(&rule, 1, "&action=charset&charset=latin1"), 303);
    let review = desk.post(&format!("{url}/prever"), 2, "");
    says(
        &review,
        &["Educação em São João", "value=\"latin1\" selected"],
    );
    assert!(!review.contains("letras que não existem em português"));
}

#[test]
fn records_without_001_or_003_are_said_not_to_be_compared() {
    let (data, operator, _server, address) = started();
    let desk = Desk::new(address);
    let without = iso(&[("001", "7")], b"Sem sigla");
    for (file, said) in [
        (numbered(2).concat(), None),
        (
            [numbered(2).concat(), without.clone()].concat(),
            Some("1 registro não foi comparado"),
        ),
        (
            [without.clone(), without].concat(),
            Some("2 registros não foram comparados"),
        ),
    ] {
        let url = staged(data.path(), operator, &file);
        let rule = "&action=matching&rule=control&on_match=ignore&on_no_match=create&items=always";
        assert_status(&desk.post(&format!("{url}/regra"), 1, rule), 303);
        let review = desk.post(&format!("{url}/prever"), 2, "");
        assert_status(&review, 200);
        match said {
            Some(said) => says(&review, &[said]),
            None => assert!(!review.contains("comparado"), "{review}"),
        }
    }
}

#[test]
fn marcxml_without_its_namespace_says_what_is_missing() {
    let (_data, _, _server, address) = started();
    let desk = Desk::new(address);
    let file = "<collection><record><leader>00000nam a2200000 a 4500</leader>\
                <datafield tag=\"245\" ind1=\"1\" ind2=\"0\"><subfield code=\"a\">Livro</subfield>\
                </datafield></record></collection>";
    let refused = request(
        address,
        "POST",
        IMPORT,
        &desk.headers().replace(
            "application/x-www-form-urlencoded",
            "multipart/form-data; boundary=limit",
        ),
        &format!(
            "--limit\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{}\r\n\
             --limit\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.xml\"\r\n\r\n\
             {file}\r\n--limit--\r\n",
            desk.token
        ),
    );
    assert_status(&refused, 422);
    says(&refused, &["http://www.loc.gov/MARC21/slim"]);
}

#[test]
fn a_second_confirmation_says_the_batch_is_in_and_under_which_number() {
    let (data, operator, server, address) = started();
    let desk = Desk::new(address);
    let url = staged(data.path(), operator, &numbered(2).concat());
    assert_status(&desk.post(&format!("{url}/prever"), 1, ""), 200);
    assert_status(&desk.post(&format!("{url}/confirmar"), 1, ""), 303);
    let again = desk.post(&format!("{url}/confirmar"), 1, "");
    assert_status(&again, 409);
    says(
        &again,
        &["Este lote já entrou no acervo", "É a importação 1"],
    );
    // One that never was still is not found.
    let never = format!("{IMPORT}/{}", "0".repeat(32));
    assert_status(&desk.post(&format!("{never}/confirmar"), 1, ""), 404);
    drop(server);
    assert_eq!(records(data.path()).len(), 2);
}

/// Leaves the batch at `url` as a server that stopped after `entered` of its `file` leaves it.
fn stop_after(data: &Path, operator: StaffId, url: &str, file: &[Vec<u8>], entered: usize) {
    let id = url.rsplit('/').next().unwrap();
    let path = data.join("imports").join(id).join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let fields = manifest.as_object_mut().unwrap();
    fields.insert("state".to_owned(), "confirming".into());
    fields.insert("sent".to_owned(), file.len().into());
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let import = store
        .open_staged_import(
            Some(operator),
            ImportSource::new(ImportWay::Prepared, None, None),
            Some(id.to_owned()),
            jiff::Timestamp::UNIX_EPOCH,
        )
        .unwrap();
    let sent = file
        .iter()
        .take(entered)
        .flatten()
        .copied()
        .collect::<Vec<u8>>();
    let report = import_marc21(sent.as_slice(), &import, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, entered as u64);
    store.shutdown().unwrap();
}

#[test]
fn a_confirmation_that_stopped_is_undone_reviewed_and_confirmed_without_repeats() {
    for entered in [0, 2, 4] {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        let operator = account(data);
        let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
        db.execute(
            "INSERT INTO staff_permissions VALUES (?1, 'delete_records')",
            [operator.0],
        )
        .unwrap();
        drop(db);
        let file = numbered(4);
        let url = staged(data, operator, &file.concat());
        stop_after(data, operator, &url, &file, entered);

        let (server, address) = start(data);
        let desk = Desk::new(address);
        let page = desk.get(&url);
        assert_status(&page, 200);
        let back = format!("{url}/revisar");
        if entered == 0 {
            says(
                &page,
                &["0 de 4 registros estão no acervo", "Revisar de novo"],
            );
        } else {
            says(
                &page,
                &[
                    &format!("entraram {entered} de 4 registros"),
                    "href=\"/equipe/acervo/importacoes/1\"",
                ],
            );
            // Not before what entered is undone: it would be there twice.
            let refused = desk.post(&back, 1, "");
            assert_status(&refused, 409);
            says(&refused, &["Desfaça essa importação", "É a importação 1"]);
            let undo = "/equipe/acervo/importacoes/1/desfazer";
            assert_status(&desk.post(undo, 1, ""), 303);
        }
        assert_status(&desk.post(&back, 1, ""), 303);
        assert_status(&desk.post(&format!("{url}/prever"), 1, ""), 200);
        assert_status(&desk.post(&format!("{url}/confirmar"), 1, ""), 303);
        drop(server);
        let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
        let (all, different): (i64, i64) = db
            .query_row(
                "SELECT count(*), count(DISTINCT title) FROM instances",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((all, different), (4, 4), "stopped after {entered}");
    }
}
