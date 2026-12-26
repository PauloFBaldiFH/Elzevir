// SPDX-License-Identifier: GPL-3.0-or-later
//! The mistakes the public reports in the records, on the OPAC and on the cataloger's list
//! (docs/specs/opac/record-reports.md; evolution item W4-11).

use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
use elzevir_app::record_reports::{
    MOST_OF_A_PATRON, MOST_OF_A_RECORD, NewReport, RecordReportCommand, RecordReportError,
    RecordReports, ReportId, ReportRefusal, WhoReports,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_store::ElzevirStore;
use jiff::{SignedDuration, Timestamp};

use super::*;

const LIST: &str = "/equipe/acervo/erros-apontados";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

fn choose(store: &ElzevirStore, who: WhoReports) {
    submit(
        store,
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(
            CatalogChoice::RecordReports(who),
        )),
    );
}

/// The library with the record of `0001`, where `who` may report; the record and Ana.
fn catalog(data: &Path, who: WhoReports) -> (ElzevirStore, InstanceId, i64) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    choose(&store, who);
    let instance = store
        .readers()
        .read(|c| c.query_row("SELECT min(id) FROM instances", [], |row| row.get(0)))
        .unwrap();
    (store, InstanceId(instance), ana)
}

/// The form of the record, with the cookie and the token it needs.
fn opened(address: SocketAddr, who: &str, path: &str) -> (String, String, String) {
    let page = request(address, "GET", path, who, "");
    assert_status(&page, 200);
    let cookie = session_cookie(&page, "elzevir_patron_csrf");
    let token = csrf(&page).to_owned();
    (page, cookie, token)
}

fn sent(address: SocketAddr, cookies: &str, path: &str, body: &str) -> String {
    let headers = format!("Cookie: {cookies}\r\n{FORM}");
    request(address, "POST", path, &headers, body)
}

/// Sends a report that is taken, and reads the thanks.
fn thanked(address: SocketAddr, cookie: &str, path: &str, body: &str) {
    assert_status(&sent(address, cookie, path, body), 303);
    let thanks = request(address, "GET", &format!("{path}?enviado=1"), "", "");
    assert!(thanks.contains("Thank you."), "{thanks}");
}

/// Items 2 to 6, 11 to 14 and 16: a visitor reports, the cataloger reads and solves.
#[test]
fn a_mistake_goes_from_the_record_to_the_cataloger() {
    let data = tempfile::tempdir().unwrap();
    let (store, instance, ana) = catalog(data.path(), WhoReports::Anyone);
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let record = format!("/record/{}", instance.0);
    let path = format!("{record}/report");
    let page = request(address, "GET", &record, "", "");
    assert!(
        page.contains(&format!(
            "href=\"{path}\" rel=\"nofollow\">Report a mistake</a>"
        )),
        "{page}"
    );
    let (page, cookie, token) = opened(address, "", &path);
    assert!(
        page.contains("Dom Casmurro")
            && page.contains("name=\"robots\" content=\"noindex\"")
            && page.to_lowercase().contains("cache-control: no-store")
            && !page.contains("name=\"nome\""),
        "{page}"
    );

    // Refused, with what was typed; a program and a forged form save nothing.
    let short = sent(address, &cookie, &path, &format!("csrf={token}&erro=ruim"));
    assert_status(&short, 422);
    assert!(
        short.contains(">ruim</textarea>") && short.contains("at least 5 characters"),
        "{short}"
    );
    let long = "a".repeat(1_001);
    let long = sent(
        address,
        &cookie,
        &path,
        &format!("csrf={token}&erro={long}"),
    );
    assert_status(&long, 422);
    let robot = format!("csrf={token}&erro=Compre+aqui&site=x");
    assert_status(&sent(address, &cookie, &path, &robot), 400);
    assert_status(
        &sent(address, &cookie, &path, "csrf=forged&erro=Compre+aqui"),
        403,
    );
    assert_status(
        &request(address, "GET", "/record/999999/report", "", ""),
        404,
    );

    let body = format!("csrf={token}&erro=O+autor+%C3%A9+%3Cb%3Eoutro%3C%2Fb%3E.");
    thanked(address, &cookie, &path, &body);
    thanked(address, &cookie, &path, &body);

    // The hub counts it once, and the list has it as text.
    let cat = sign_in(address, "cat");
    let hub = request(address, "GET", "/equipe/modulo/catalogo", &cat, "");
    assert!(hub.contains("1 mistake reported by the public"), "{hub}");
    let list = request(address, "GET", LIST, &cat, "");
    assert!(
        list.contains("O autor é &#60;b&#62;outro&#60;/b&#62;.")
            && list.contains("1 mistake waiting")
            && list.contains(&format!("/instancia-{}\">Dom Casmurro</a>", instance.0)),
        "{list}"
    );
    let (_, form) = list.split_once("name=\"erro\" value=\"").unwrap();
    let report = form.split('"').next().unwrap();
    let mark = |action: &str| {
        let body = format!(
            "csrf={}&erro={report}&acao={action}&mostrar=todos&linha=0",
            csrf(&list)
        );
        request(address, "POST", LIST, &format!("{cat}{FORM}"), &body)
    };
    assert_status(&mark("resolvido"), 303);
    let gone = mark("resolvido");
    assert_status(&gone, 409);
    assert!(gone.contains("Nothing changed"), "{gone}");
    let list = request(address, "GET", LIST, &cat, "");
    assert!(list.contains("No mistake waiting"), "{list}");
    let all = request(address, "GET", &format!("{LIST}?mostrar=todos"), &cat, "");
    assert!(
        all.contains("Solved on") && all.contains("aria-label=\"Reopen: Dom Casmurro\""),
        "{all}"
    );
    assert_status(&mark("reaberto"), 303);
    assert_status(&mark("outro"), 400);

    // The History says what happened, and never what was written.
    let history = request(
        address,
        "GET",
        &format!("/equipe/acervo/instancia/{}/historico", instance.0),
        &cat,
        "",
    );
    assert!(
        history.contains("The public reported a mistake")
            && history.contains("marked as solved")
            && history.contains("was reopened")
            && !history.contains("O autor é"),
        "{history}"
    );

    // The desk does not catalog.
    let cir = sign_in(address, "cir");
    assert_status(&request(address, "GET", LIST, &cir, ""), 403);
    assert_status(&request(address, "GET", LIST, "", ""), 303);
}

/// Items 1, 4 and 13: only patrons signed in, who say who they are when they want to.
#[test]
fn a_patron_signs_a_report_and_the_catalog_never_names_them() {
    let data = tempfile::tempdir().unwrap();
    let (store, instance, ana) = catalog(data.path(), WhoReports::Patrons);
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let path = format!("/record/{}/report", instance.0);
    let visitor = request(address, "GET", &path, "", "");
    assert_status(&visitor, 303);
    assert!(visitor.contains("location: /conta/entrar"), "{visitor}");

    let who = patron_sign_in(address);
    let (page, cookie, token) = opened(address, &who, &path);
    assert!(page.contains("name=\"nome\" value=\"1\">"), "{page}");
    // Without the session the choice lets nobody in.
    let body = format!("csrf={token}&erro=Falta+o+tradutor.&nome=1");
    assert_status(&sent(address, &cookie, &path, &body), 403);
    let session = who.trim_start_matches("Cookie: ").trim_end();
    let both = format!("{session}; {cookie}");
    assert_status(&sent(address, &both, &path, &body), 303);

    let cat = sign_in(address, "cat");
    let list = request(address, "GET", LIST, &cat, "");
    // The help of the bar names a Silva of its own.
    let (_, list) = list.split_once("<main").unwrap();
    assert!(
        list.contains("Falta o tradutor.")
            && list.contains("Sent by a patron who said who they are.")
            && !list.contains("Silva")
            && !list.contains("/equipe/leitores/"),
        "{list}"
    );
}

/// The choice off: no link and no form (items 1 and 3).
#[test]
fn a_library_that_takes_no_reports_does_not_offer_them() {
    let data = tempfile::tempdir().unwrap();
    let (store, instance, ana) = catalog(data.path(), WhoReports::Nobody);
    let refused = store.report(report(instance, None, "Falta o tradutor."));
    assert!(matches!(
        refused,
        Err(RecordReportError::Refused(ReportRefusal::Off))
    ));
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let record = format!("/record/{}", instance.0);
    let page = request(address, "GET", &record, "", "");
    assert!(!page.contains("Report a mistake"), "{page}");
    assert_status(
        &request(address, "GET", &format!("{record}/report"), "", ""),
        404,
    );
    let cat = sign_in(address, "cat");
    let list = request(address, "GET", LIST, &cat, "");
    assert!(list.contains("the choice is off"), "{list}");
}

/// Items 22 to 24: the desk reports whatever the choice of the public, the cataloger reads
/// who it was, and the log never has the text.
#[test]
fn the_desk_reports_a_mistake_with_the_name_of_who_saw_it() {
    let data = tempfile::tempdir().unwrap();
    let (store, instance, ana) = catalog(data.path(), WhoReports::Nobody);
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data.path(), ana);
    let path = format!("/equipe/acervo/instancia/{}/apontar-erro", instance.0);
    let (cir, cat) = (sign_in(address, "cir"), sign_in(address, "cat"));
    let page = request(address, "GET", &path, &cir, "");
    assert_status(&page, 200);
    let (_, back) = page.split_once("<p><a href=\"").unwrap();
    let record = back.split('"').next().unwrap();
    // Who catalogs corrects the record, and has no link.
    let link = format!("href=\"{path}\">Report a mistake</a>");
    let links = |who: &str| request(address, "GET", record, who, "").contains(&link);
    assert!(links(&cir), "{record}");
    assert!(!links(&cat), "{record}");

    let token = csrf(&page).to_owned();
    let send = |body: &str| request(address, "POST", &path, &format!("{cir}{FORM}"), body);
    assert_status(&send("csrf=forged&erro=O+autor+outro"), 403);
    let short = send(&format!("csrf={token}&erro=ruim"));
    assert_status(&short, 422);
    assert!(short.contains(">ruim</textarea>"), "{short}");
    let body = format!("csrf={token}&erro=O+autor+%C3%A9+outro.");
    for _ in 0..2 {
        let answer = send(&body);
        assert_status(&answer, 303);
        assert!(answer.contains(&format!("{path}?enviado=1")), "{answer}");
    }
    let thanks = request(address, "GET", &format!("{path}?enviado=1"), &cir, "");
    assert!(thanks.contains("Sent to whoever catalogs."), "{thanks}");
    let nowhere = "/equipe/acervo/instancia/999999/apontar-erro";
    assert_status(&request(address, "GET", nowhere, &cir, ""), 404);
    assert_status(&request(address, "GET", &path, "", ""), 303);

    let list = request(address, "GET", LIST, &cat, "");
    assert!(
        list.contains("O autor é outro.")
            && list.contains("Reported by cir, of the staff.")
            && list.contains("1 mistake waiting"),
        "{list}"
    );
    let history = format!("/equipe/acervo/instancia/{}/historico", instance.0);
    let history = request(address, "GET", &history, &cat, "");
    assert!(
        history.contains("The staff reported a mistake") && !history.contains("O autor é"),
        "{history}"
    );
    drop(server);
    let store = open(data.path());
    let logged: (i64, i64) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*), count(*) FILTER (WHERE command LIKE '%O autor%')
                 FROM audit_log WHERE kind = 'catalog.staff_report_record'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!(logged, (2, 0));
}

fn report(instance: InstanceId, patron: Option<i64>, text: &str) -> NewReport {
    NewReport {
        instance,
        text: text.to_owned(),
        patron: patron.map(PatronId),
        signed_in: patron.is_some(),
        at: Timestamp::now(),
    }
}

/// Items 7, 9, 15 and 17: the limits, the 180 days, the patron who is anonymized and the
/// audit log.
#[test]
fn the_reports_have_limits_and_an_end() {
    let data = tempfile::tempdir().unwrap();
    let (store, instance, ana) = catalog(data.path(), WhoReports::Anyone);
    let refusal = |report: NewReport| match store.report(report) {
        Err(RecordReportError::Refused(refusal)) => Some(refusal),
        Ok(()) => None,
        Err(error) => panic!("{error}"),
    };
    for number in 0..MOST_OF_A_RECORD {
        let kept = report(instance, Some(ana), &format!("Erro número {number}"));
        assert_eq!(refusal(kept.clone()), None);
        assert_eq!(refusal(kept), None, "sent twice, kept once");
    }
    assert_eq!(store.waiting_reports().unwrap(), 10);
    let more = report(instance, None, "Mais um erro");
    assert_eq!(refusal(more.clone()), Some(ReportRefusal::RecordFull));
    let nowhere = report(InstanceId(999_999), None, "Mais um erro");
    assert_eq!(refusal(nowhere), Some(ReportRefusal::NoRecord));

    // Solved, it frees its place, and goes 180 days later.
    let first = store.reports(false, 1).unwrap().reports[0].id;
    let cat = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM staff_accounts WHERE login = 'cat'",
                [],
                |row| row.get(0),
            )
        })
        .map(StaffId)
        .unwrap();
    store
        .solve_report(cat, first, true, Timestamp::now())
        .unwrap();
    assert_eq!(refusal(more), None);
    let all = |store: &ElzevirStore| store.reports(true, 9).unwrap();
    assert_eq!((all(&store).total, all(&store).page), (11, 1));
    let second = store.reports(false, 1).unwrap().reports[0].id;
    let later = Timestamp::now() + SignedDuration::from_hours(181 * 24);
    store.solve_report(cat, second, true, later).unwrap();
    assert_eq!(all(&store).total, 10, "the first one went");
    assert!(matches!(
        store.solve_report(cat, ReportId(first.0), false, later),
        Err(RecordReportError::Refused(ReportRefusal::NoReport))
    ));

    // One patron does not fill the list by other records either.
    let fill = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20)
                INSERT INTO record_reports (instance_id, note, patron_id, reported_at)
                SELECT ?1, 'Outro erro ' || i, ?2, 1 FROM n";
    assert_eq!(MOST_OF_A_PATRON, 20);
    store.shutdown().unwrap();
    let connection = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    connection
        .execute("DELETE FROM record_reports", [])
        .unwrap();
    let other: i64 = connection
        .query_row(
            "INSERT INTO instances (work_id, title) SELECT work_id, 'Outra edição' FROM instances
             LIMIT 1 RETURNING id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    connection
        .execute(fill, rusqlite::params![other, ana])
        .unwrap();
    drop(connection);
    let store = open(data.path());
    let refused = store.report(report(instance, Some(ana), "Mais um erro"));
    assert!(matches!(
        refused,
        Err(RecordReportError::Refused(ReportRefusal::TooMany))
    ));

    // Anonymized, the reports stay without the name; the log never had the text.
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Anonymize(PatronId(ana))),
    );
    let page = store.reports(false, 1).unwrap();
    assert!(page.total == 20 && page.reports.iter().all(|report| report.patron.is_none()));
    let logged: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log WHERE command LIKE '%Erro número%'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(logged, 0);
    let command = RecordReportCommand::Report(report(instance, None, "Mais um erro"));
    assert_eq!(command.kind(), "catalog.report_record");
}
