// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of what the library expects of a record, through the running server
//! (docs/specs/catalog/quality-rules.md, items 11 to 28).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, NewInstance, NewRecord, RecordItems};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_left_behind::{LeftBehind, LeftLine};
use elzevir_app::koha_switch_report::SwitchReport;
use elzevir_app::koha_switch_report::preview::{DumpId, SwitchPreview, SwitchStart};
use elzevir_app::quality_rules::QualityRulesStore;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::statement::Description;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PAGE: &str = "/equipe/admin/qualidade";
const PASSWORD: &str = "synthetic-password";

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// Two fictional records, one of them with a date.
fn library(data: &Path) {
    let store = open(data);
    for (login, permission) in [
        ("chefe", Permission::CatalogPolicy),
        ("catalogo", Permission::Cataloguing),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
    }
    for (title, date) in [("O farol de vidro", Some("1998")), ("Cartas do cais", None)] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
                work_title: title.to_owned(),
                work_description: Description::default(),
                hub: None,
                relations: Vec::new(),
                classification: None,
                classification_scheme: None,
                summary: None,
                audience: None,
                languages: Vec::new(),
                contributions: Vec::new(),
                subjects: Vec::new(),
                items: RecordItems::default(),
                source: None,
                instance: NewInstance {
                    title: title.to_owned(),
                    date: date.map(str::to_owned),
                    ..NewInstance::default()
                },
            }))),
        );
    }
    store.shutdown().unwrap();
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn new(address: SocketAddr) -> Self {
        let (session, csrf) = sign_in(address, "chefe", PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{body}", self.csrf);
        request(self.address, "POST", PAGE, &headers, &body)
    }
}

/// The input of `value`, up to the end of its line.
fn mark<'a>(page: &'a str, value: &str) -> &'a str {
    let (_, rest) = page
        .split_once(&format!("value=\"{value}\""))
        .unwrap_or_else(|| panic!("{value}: {page}"));
    rest.lines().next().unwrap()
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

const DATE: &str = "instancia:provisionActivity.date";

#[test]
fn a_rule_says_how_many_records_miss_it_before_it_is_saved() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address);

    let page = desk.get(PAGE);
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("Nothing is expected of a record yet."));
    assert!(page.contains("data-unsaved=\"false\""));
    // Each property under its entity, by the name the form gives it, and none marked.
    for (value, name) in [
        ("obra:subject", "> Subject"),
        (DATE, "> Date of publication<"),
        ("instancia:extent", "> Extent<"),
        ("exemplar:shelfMark", "> Shelf mark<"),
    ] {
        let line = mark(&page, value);
        assert!(line.contains(name), "{value}: {line}");
        assert!(!line.contains("checked") && !line.contains('·'), "{line}");
    }
    assert!(!page.contains("value=\"obra:title\""), "always there");
    assert!(!page.contains("rule-group\" open"), "nothing is marked");

    // The preview counts, writes nothing and keeps the marks.
    let marks = "regra=instancia%3AprovisionActivity.date&regra=obra%3Asubject";
    let preview = desk.post(&format!("row_version=1&{marks}&acao=previa"));
    assert!(has_status(&preview, 200), "{preview}");
    assert!(
        preview
            .contains("Preview, not saved: with the marks below, 2 records of 2 are incomplete."),
        "{preview}"
    );
    assert!(mark(&preview, DATE).contains("checked"));
    assert!(mark(&preview, DATE).contains("· 1 record lacks it<"));
    assert!(mark(&preview, "obra:subject").contains("· 2 records lack it<"));
    assert!(preview.contains("data-unsaved=\"true\""));
    assert!(preview.contains("rule-group\" open"));
    let none = desk.post("row_version=1&acao=previa");
    assert!(none.contains("no record of 2 is incomplete."), "{none}");
    assert!(desk.get(PAGE).contains("Nothing is expected"));

    let saved = desk.post(&format!(
        "row_version=1&regra={}&acao=salvar",
        "instancia%3AprovisionActivity.date"
    ));
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(&format!("{PAGE}?feito=salvo"));
    assert!(page.contains("Rules saved. They are in force now."));
    assert!(page.contains("1 record is incomplete now."), "{page}");
    // The count of a rule in force leads to its records.
    let line = mark(&page, DATE);
    assert!(
        line.contains("incomplete=instancia%3AprovisionActivity.date"),
        "{line}"
    );
    assert!(line.contains(">1 record lacks it</a>"), "{line}");
    assert!(!page.contains("still being read"));

    // Someone else saved meanwhile: nothing is written, and the marks stay.
    let stale = desk.post("row_version=1&regra=obra%3Asubject&acao=salvar");
    assert!(has_status(&stale, 422), "{stale}");
    assert!(stale.contains("someone changed these rules meanwhile"));
    assert!(mark(&stale, "obra:subject").contains("checked"));
    assert!(!mark(&stale, DATE).contains("checked"));
    assert!(stale.contains("name=\"row_version\" value=\"2\""));

    let saved = desk.post("row_version=2&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    let history = desk.get(&format!("{PAGE}/historico"));
    for line in [
        "Rules saved: every record is expected to have 1 property.",
        "Rules saved: nothing is expected of a record.",
        "2 entries",
        "chefe",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
}

#[test]
fn what_takes_no_rule_and_who_may_not_change_them_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let desk = Desk::new(address);
    for body in [
        "row_version=1&regra=obra%3Atitle&acao=salvar",
        "row_version=1&regra=obra%3Aextent&acao=salvar",
        "row_version=1&regra=hub%3Atitle&acao=salvar",
        "row_version=1&regra=subject&acao=salvar",
        "row_version=x&acao=salvar",
        "row_version=1&outro=1&acao=salvar",
    ] {
        let answer = desk.post(body);
        assert!(has_status(&answer, 400), "{body}: {answer}");
    }
    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        desk.session
    );
    let forged = "csrf=other&row_version=1&regra=obra%3Asubject&acao=salvar";
    let forged = request(address, "POST", PAGE, &headers, forged);
    assert!(has_status(&forged, 403), "{forged}");

    // Who catalogs does not say what a record must have: the page that explains.
    let (session, _) = sign_in(address, "catalogo", PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    let refused = request(address, "GET", PAGE, &headers, "");
    assert!(has_status(&refused, 403), "{refused}");
    assert!(refused.contains("Catalog policy"), "{refused}");
    assert!(has_status(&request(address, "GET", PAGE, "", ""), 303));
    drop(server);

    let store = open(data.path());
    let rules = store.quality_rules().unwrap();
    assert!(rules.rules.is_empty() && rules.row_version == 1);
    store.shutdown().unwrap();
}

#[test]
fn the_server_reads_the_rest_of_a_large_catalog_by_itself() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let raw = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    raw.execute(
        "WITH RECURSIVE n (id) AS (SELECT 1000 UNION ALL SELECT id + 1 FROM n WHERE id < 12999)
         INSERT INTO instances (id, work_id, title) SELECT id, 1, 'Volume ' || id FROM n",
        [],
    )
    .unwrap();
    drop(raw);
    let (_server, address) = start(data.path());
    let desk = Desk::new(address);
    let saved = desk.post("row_version=1&regra=instancia%3Aextent&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    let limit = Instant::now() + Duration::from_mins(1);
    loop {
        let page = desk.get(PAGE);
        if !page.contains("still being read") {
            assert!(page.contains("12002 records are incomplete now."), "{page}");
            break;
        }
        assert!(Instant::now() < limit, "never read whole: {page}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The listing once it answers as `ready` asks: the index reads new records by itself.
fn listing(desk: &Desk, query: &str, ready: impl Fn(&str) -> bool) -> String {
    let limit = Instant::now() + Duration::from_mins(1);
    loop {
        let page = desk.get(&format!("/equipe/acervo?{query}"));
        if ready(&page) {
            return page;
        }
        assert!(Instant::now() < limit, "{query}: {page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The marks of a page: the names each one says.
fn marks(page: &str) -> Vec<&str> {
    page.split("class=\"missing-mark\"")
        .skip(1)
        .filter_map(|rest| rest.split_once("title=\"")?.1.split('"').next())
        .collect()
}

#[test]
fn who_catalogs_sees_what_a_record_misses_and_finds_the_records() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let chief = Desk::new(address);
    let (session, csrf) = sign_in(address, "catalogo", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };
    // Nothing expected: no menu, no mark, and the filter is no filter.
    let page = listing(&desk, "q=&f=year%3A1998", |page| {
        page.contains("O farol de vidro")
    });
    assert!(!page.contains("data-menu=\"incomplete\""));
    let page = desk.get("/equipe/acervo?q=&incomplete=any");
    assert!(page.contains("O farol de vidro") && page.contains("Cartas do cais"));

    let rules = "regra=instancia%3AprovisionActivity.date&regra=obra%3Asubject\
                 &regra=obra%3Alanguage&regra=instancia%3AhasItem";
    let saved = chief.post(&format!("row_version=1&{rules}&acao=salvar"));
    assert!(has_status(&saved, 303), "{saved}");

    // The marks of each block, the copies' apart; who does not catalog sees none.
    let page = desk.get("/equipe/acervo?q=&incomplete=instancia%3AprovisionActivity.date");
    assert!(
        page.contains("Cartas do cais") && !page.contains("O farol de vidro"),
        "{page}"
    );
    assert_eq!(marks(&page).len(), 3, "{page}");
    assert!(marks(&page)[0].contains("Subject") && marks(&page)[0].contains(", "));
    assert_eq!(marks(&page)[1], "Date of publication");
    assert!(
        page.contains("2 missing") && page.contains("4 missing"),
        "{page}"
    );
    assert!(
        page.contains("To fill in: Instance: Date of publication"),
        "{page}"
    );
    assert!(page.contains("data-menu=\"incomplete\""));
    assert!(page.contains("name=\"incomplete\" value=\"instancia:provisionActivity.date\""));
    let chiefs = chief.get("/equipe/acervo?q=&incomplete=any");
    assert!(chiefs.contains("Cartas do cais") && marks(&chiefs).is_empty());

    // It combines with the text and the filters, and a rule not in force narrows nothing.
    let both = desk.get("/equipe/acervo?q=farol&incomplete=any");
    assert!(both.contains("O farol de vidro") && !both.contains("Cartas do cais"));
    let none = desk.get("/equipe/acervo?q=farol&incomplete=instancia%3AprovisionActivity.date");
    assert!(!none.contains("data-head="), "{none}");
    let all = desk.get("/equipe/acervo?q=&incomplete=instancia%3Aextent");
    assert!(all.contains("O farol de vidro") && all.contains("Cartas do cais"));
    let count = "/equipe/acervo/contagem?q=&incomplete=instancia%3AprovisionActivity.date";
    assert!(desk.get(count).contains("\"families\":1"));

    // The form names the field; filled and saved, the record is off the list at once.
    let second = page.split("data-node=\"i").nth(1).unwrap();
    let id = second.split('"').next().unwrap();
    let fields = format!("/equipe/acervo/instancia/{id}/campos?level=instance");
    let form = desk.get(&fields);
    assert_eq!(form.matches("data-expected").count(), 1, "{form}");
    assert!(form.contains("The library expects a value here"));
    assert_eq!(marks(&form), ["Date of publication"]);
    let version = form.split("data-version=\"").nth(1).unwrap();
    let version = version.split('"').next().unwrap();
    let headers = format!(
        "{}Content-Type: application/json\r\nX-Elzevir-Csrf: {}\r\n",
        desk.session, desk.csrf
    );
    let body = format!("{{\"version\":{version},\"changes\":[{{\"Date\":\"2001\"}}]}}");
    let edited = request(
        address,
        "POST",
        &format!("/equipe/acervo/instancia/{id}"),
        &headers,
        &body,
    );
    assert!(
        has_status(&edited, 200) || has_status(&edited, 204),
        "{edited}"
    );
    let page = desk.get("/equipe/acervo?q=&incomplete=instancia%3AprovisionActivity.date");
    assert!(!page.contains("data-head="), "{page}");
    let form = desk.get(&fields);
    assert!(
        !form.contains("data-expected") && marks(&form).is_empty(),
        "{form}"
    );

    // The public search does not read the filter.
    let public = "/search?q=&incomplete=any";
    assert!(!desk.get(public).contains("incomplete=any"));
}

/// Items 23, 25, 26 and 28.
#[test]
fn the_catalog_hub_counts_what_waits_for_the_cataloger_and_the_list_lets_a_title_go() {
    const LIST: &str = "/equipe/acervo/a-catalogar";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    // As receiving leaves it, which the store's own tests prove.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO instances_to_catalog (instance_id, origin, since)
                 SELECT id, 'order', '2027-01-0' || id FROM instances;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let chief = Desk::new(address);
    let (session, csrf) = sign_in(address, "catalogo", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };
    let post = |body: &str| {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            desk.session
        );
        let body = format!("csrf={}&{body}", desk.csrf);
        request(address, "POST", LIST, &headers, &body)
    };

    // With no rule both titles wait, and there is no line for incomplete records.
    let hub = desk.get("/equipe/modulo/catalogo");
    assert!(hub.contains("2 titles received to catalog"), "{hub}");
    assert!(hub.contains(&format!("href=\"{LIST}\"")), "{hub}");
    assert!(!hub.contains("incomplete record"), "{hub}");
    let page = desk.get(LIST);
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("2 titles wait for cataloging."), "{page}");
    assert!(page.contains("#f-w1/instancia-1\" autofocus>O farol de vidro</a>"));
    assert!(page.contains("2027-01-01") && !page.contains("Still missing"));

    // The library expects a date: one title has it and leaves, the other says what it lacks.
    let saved = chief.post(&format!(
        "row_version=1&regra={}&acao=salvar",
        DATE.replace(':', "%3A")
    ));
    assert!(has_status(&saved, 303), "{saved}");
    let hub = desk.get("/equipe/modulo/catalogo");
    assert!(hub.contains("1 title received to catalog"), "{hub}");
    assert!(
        hub.contains("href=\"/equipe/acervo?incomplete=any\"")
            && hub.contains("1 incomplete record"),
        "{hub}"
    );
    let found = listing(&desk, "incomplete=any", |page| {
        page.contains("Cartas do cais")
    });
    assert!(!found.contains("O farol de vidro"));
    let page = desk.get(LIST);
    assert!(!page.contains("O farol de vidro"), "{page}");
    assert!(page.contains("Still missing") && page.contains("Instance: Date of publication"));

    // Done by hand, once; the second time nothing is written and the page says why.
    let done = post("instancia=2&pagina=1&linha=0");
    assert!(has_status(&done, 303), "{done}");
    let page = desk.get(&format!("{LIST}?pagina=1&feito=2&linha=0"));
    assert!(page.contains("Off the list: Cartas do cais."), "{page}");
    assert!(page.contains("No title waits for cataloging."), "{page}");
    let again = post("instancia=2&pagina=1&linha=0");
    assert!(has_status(&again, 409), "{again}");
    assert!(again.contains("no longer on the list"), "{again}");
    let hub = desk.get("/equipe/modulo/catalogo");
    assert!(!hub.contains("title received to catalog"), "{hub}");
    let history = desk.get("/equipe/acervo/instancia/2/historico");
    assert_eq!(
        history.matches("Cataloging said to be done").count(),
        1,
        "{history}"
    );

    // Who does not catalog has neither the page nor the lines.
    let refused = chief.get(LIST);
    assert!(has_status(&refused, 403), "{refused}");
    let hub = chief.get("/equipe/modulo/catalogo");
    assert!(!hub.contains("incomplete record"), "{hub}");
}

/// The report before the switch, from a Koha whose frameworks require `required`.
fn came_from_koha(data: &Path, required: &[&str]) {
    let store = open(data);
    let preview = SwitchPreview {
        dump: DumpId::from_hex(&"ab".repeat(32)).unwrap(),
        lists: SwitchReport {
            notices: Vec::new(),
            preferences: Vec::new(),
            rules: Vec::new(),
            start: SwitchStart::default(),
        },
        overdue_left: Vec::new(),
        left_behind: LeftBehind {
            lines: vec![LeftLine::Framework {
                code: String::new(),
                name: String::new(),
                required: required.iter().map(|field| (*field).to_owned()).collect(),
            }],
        },
    };
    submit(&store, WriteCommand::KohaSwitchPreviewed(Box::new(preview)));
    store.shutdown().unwrap();
}

#[test]
fn what_koha_required_is_suggested_and_turned_on_only_by_a_save() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    came_from_koha(
        data.path(),
        &["245$a", "260$c", "504$a", "650", "952$a", "952$o"],
    );
    let (_server, address) = start(data.path());
    let desk = Desk::new(address);

    let page = desk.get(PAGE);
    assert!(page.contains("Nothing is expected of a record yet."));
    let (_, suggested) = page.split_once("id=\"quality-rules-suggested\"").unwrap();
    let (suggested, form) = suggested.split_once("</section>").unwrap();
    assert!(suggested.contains("Of the Work: "), "{suggested}");
    assert!(suggested.contains("Of the Instance: "), "{suggested}");
    assert!(suggested.contains("Of every item: "), "{suggested}");
    assert!(suggested.contains("required there: 504$a."), "{suggested}");
    assert!(suggested.contains("?sugestao=koha\""), "{suggested}");
    assert!(!form.contains("checked"));
    assert!(page.contains("data-unsaved=\"false\""));

    // Marked, counted and still not saved.
    let page = desk.get(&format!("{PAGE}?sugestao=koha"));
    let suggested = [DATE, "obra:subject", "exemplar:shelfMark"];
    for value in suggested {
        assert!(mark(&page, value).contains("checked"), "{value}");
    }
    let form = page.split_once("name=\"row_version\"").unwrap().1;
    let marked: Vec<_> = form.lines().filter(|l| l.contains(" checked>")).collect();
    assert_eq!(marked.len(), suggested.len(), "{marked:?}");
    assert!(page.contains("data-unsaved=\"true\""));
    assert!(page.contains("Preview, not saved"));
    assert!(!page.contains("?sugestao=koha\""));
    assert!(
        desk.get(PAGE)
            .contains("Nothing is expected of a record yet.")
    );

    // Once saved, there is nothing left to suggest.
    let marks = suggested.map(|value| format!("regra={value}")).join("&");
    let version = page
        .split_once("name=\"row_version\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(version, _)| version.to_owned())
        .unwrap();
    let saved = desk.post(&format!("row_version={version}&{marks}&acao=salvar"));
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(PAGE);
    assert!(mark(&page, DATE).contains("checked"));
    assert!(!page.contains("quality-rules-suggested"));
}

#[test]
fn a_library_that_never_came_from_koha_sees_no_suggestion() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address);
    let page = desk.get(&format!("{PAGE}?sugestao=koha"));
    assert!(has_status(&page, 200), "{page}");
    assert!(!page.contains("quality-rules-suggested"));
    assert!(page.contains("data-unsaved=\"false\""));
}

impl Desk {
    /// Sends `body` as the form of a new family does.
    fn send(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/json\r\nX-Elzevir-Csrf: {}\r\n",
            self.session, self.csrf
        );
        request(self.address, "POST", path, &headers, body)
    }
}

/// The form of a new family with one content type, a place and a title.
fn family(content: &str, place: &str) -> String {
    format!(
        r#"{{"work": [{{"Title": "O farol de vidro"}},
             {{"Languages": ["por"]}},
             {{"Statements": {{"property": "content", "statements":
                [{{"property": "content", "value":
                    {{"Concept": {{"scheme": "contentTypes", "code": "{content}"}}}}}}]}}}}],
            "instance": [{{"Place": "{place}"}},
             {{"Identifiers": [{{"kind": "isbn", "value": "9788535914849", "qualifier": null}}]}}]}}"#
    )
}

/// The field of the form that holds `change`.
fn field<'a>(form: &'a str, change: &str) -> &'a str {
    let (_, rest) = form
        .split_once(&format!("data-change=\"{change}\""))
        .unwrap_or_else(|| panic!("{change}: {form}"));
    rest.split("class=\"form-field\"").next().unwrap()
}

const KEEP: &str = "/equipe/acervo/nova/padrao";
const NEW: &str = "/equipe/acervo/nova";
const DEFAULTS: &str = "/equipe/admin/valores-padrao";

/// The default values of a new record (docs/specs/catalog/record-creation.md, items 37 to
/// 46).
#[test]
fn the_values_kept_from_the_form_start_the_next_records() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "chefia".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::Cataloguing,
                Permission::CatalogPolicy,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let signed = |login: &str| {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Desk {
            address,
            session,
            csrf,
        }
    };
    let desk = signed("chefia");

    // Before any set: the printed book, nothing to choose.
    let form = desk.get(NEW);
    assert!(form.contains("Keep as default values"), "{form}");
    assert!(!form.contains("start-with"));
    assert!(!form.contains("data-inherited"));
    assert!(desk.get(DEFAULTS).contains("No default values yet"));

    let kept = desk.send(KEEP, &family("txt", "Recife"));
    assert!(has_status(&kept, 200), "{kept}");
    assert!(
        kept.contains("Kept as the default values of Text"),
        "{kept}"
    );
    // Nothing was created, and what names one record was left out.
    let form = desk.get(NEW);
    assert!(field(&form, "Place").contains("Recife"));
    assert!(field(&form, "Place").contains("default value"));
    assert!(field(&form, "Languages").contains("default value"));
    assert!(!form.contains("O farol de vidro"));
    assert!(!form.contains("9788535914849"));
    assert!(!field(&form, "Publisher").contains("data-inherited"));

    // A second set asks before replacing the first.
    let asked = desk.send(KEEP, &family("txt", "Olinda"));
    assert!(has_status(&asked, 409), "{asked}");
    assert!(asked.contains("\"replaces\":1"), "{asked}");
    assert!(field(&desk.get(NEW), "Place").contains("Recife"));
    let replacing = family("txt", "Olinda").replacen('{', "{\"replaces\": 1,", 1);
    assert!(has_status(&desk.send(KEEP, &replacing), 200));
    assert!(field(&desk.get(NEW), "Place").contains("Olinda"));

    // Another content type is one more way to start.
    assert!(has_status(&desk.send(KEEP, &family("prm", "Natal")), 200));
    let form = desk.get(NEW);
    assert!(
        form.contains("data-content=\"prm\" aria-pressed=\"false\""),
        "{form}"
    );
    assert!(field(&form, "Place").contains("Olinda"));
    let form = desk.get(&format!("{NEW}?comecar=prm"));
    assert!(form.contains("data-content=\"prm\" aria-pressed=\"true\""));
    assert!(field(&form, "Place").contains("Natal"));

    // After a record, what it gives wins and the defaults fill the rest (item 42).
    let form = desk.get(&format!("{NEW}?from=1"));
    assert!(field(&form, "Date").contains("1998"));
    assert!(field(&form, "Date").contains("from the previous record"));
    assert!(field(&form, "Place").contains("Olinda"));
    assert!(field(&form, "Place").contains("default value"));

    // The page lists each set in words, removes one, and the History says who did it.
    let page = desk.get(DEFAULTS);
    assert!(page.contains("Olinda") && page.contains("Natal"), "{page}");
    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        desk.session
    );
    let remove = |version: i64| {
        let body = format!("csrf={}&conteudo=txt&row_version={version}", desk.csrf);
        request(address, "POST", DEFAULTS, &headers, &body)
    };
    assert!(has_status(&remove(1), 409));
    assert!(has_status(&remove(2), 303));
    let page = desk.get(DEFAULTS);
    assert!(!page.contains("Olinda") && page.contains("Natal"), "{page}");
    let history = desk.get(&format!("{DEFAULTS}/historico"));
    assert!(
        history.contains("kept the default values of Text"),
        "{history}"
    );
    assert!(history.contains("removed the default values of Text"));
    assert!(history.contains("chefia"));

    // Without one content type there is nothing to keep it for.
    let refused = desk.send(KEEP, r#"{"work": [], "instance": []}"#);
    assert!(has_status(&refused, 422), "{refused}");
    assert!(refused.contains("Choose one content type"), "{refused}");

    // Who catalogs without setting the policy starts with the values and does not keep them.
    let cataloger = signed("catalogo");
    let form = cataloger.get(&format!("{NEW}?comecar=prm"));
    assert!(field(&form, "Place").contains("Natal"));
    assert!(!form.contains("keep-defaults"));
    assert!(has_status(
        &cataloger.send(KEEP, &family("txt", "Natal")),
        403
    ));
    assert!(has_status(&cataloger.get(DEFAULTS), 403));
}

const CHOICES: &str = "/equipe/admin/escolhas";

/// The version of the choices of the technical services that the page of choices sends with
/// `choice`.
fn choice_version(page: &str, choice: &str) -> String {
    let (_, form) = page
        .split_once(&format!("name=\"choice\" value=\"{choice}\""))
        .unwrap_or_else(|| panic!("{choice}: {page}"));
    let (_, rest) = form
        .split_once("name=\"row_version\" value=\"")
        .unwrap_or_else(|| panic!("{form}"));
    rest.split('"').next().unwrap().to_owned()
}

/// What the library asks of who catalogs, from its choice to the answer of the form
/// (quality-rules.md, items 34 to 39).
#[test]
fn who_catalogs_is_told_to_choose_an_authority_and_a_free_number() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let chief = Desk::new(address);
    let (session, csrf) = sign_in(address, "catalogo", PASSWORD);
    let cataloger = Desk {
        address,
        session,
        csrf,
    };
    let suggestions = "/equipe/acervo/sugestoes/agentes?q=Souza&kind=person";
    assert!(cataloger.get(suggestions).contains("\"create\":true"));

    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        chief.session
    );
    for choice in [
        "technical.cataloging.existing_headings_only",
        "technical.cataloging.unique_inventory_number",
    ] {
        let version = choice_version(&chief.get(CHOICES), choice);
        let body = format!(
            "csrf={}&choice={choice}&row_version={version}&action=save&value=yes",
            chief.csrf
        );
        let saved = request(address, "POST", CHOICES, &headers, &body);
        assert!(has_status(&saved, 303), "{choice}: {saved}");
    }
    let page = chief.get(CHOICES);
    assert!(page.contains("<h2>Cataloging</h2>"), "{page}");

    // The list offers no new authority, and the form's answer names each heading and row.
    assert!(!cataloger.get(suggestions).contains("\"create\":true"));
    let family = r#"{"work": [{"Title": "Mar alto"},
        {"Contributions": [{"kind": "person", "heading": "Souza, Rui", "role": null, "primary": true}]},
        {"Subjects": [{"kind": "topic", "heading": "Barcos", "thesaurus": null}]}],
        "instance": []}"#;
    let refused = cataloger.send(NEW, family);
    assert!(has_status(&refused, 422), "{refused}");
    for told in [
        r#""field":"contributions""#,
        r#""field":"subjects""#,
        r#""row":0"#,
        "“Souza, Rui” is not an authority of the catalog",
        "“Barcos” is not an authority of the catalog",
        "Choose it from the suggestions",
    ] {
        assert!(refused.contains(told), "{told}: {refused}");
    }
}
