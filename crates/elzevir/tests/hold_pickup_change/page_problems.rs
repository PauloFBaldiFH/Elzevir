// SPDX-License-Identifier: GPL-3.0-or-later
//! The problems the public reports in the pages of the OPAC, and the list of whoever keeps
//! the portal (docs/specs/opac/page-problems.md; evolution item W4-11).

use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
use elzevir_app::page_problems::{
    MOST_OF_A_PAGE, NewProblem, PageProblemCommand, PageProblems, PublicPage,
};
use elzevir_app::record_reports::{RecordReportError, ReportRefusal, WhoReports};
use elzevir_store::ElzevirStore;
use jiff::{SignedDuration, Timestamp};

use super::*;

const LIST: &str = "/equipe/portal/problemas";
const CHOICES: &str = "/equipe/admin/visibilidade";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const LINK: &str = "<a href=\"/problema\" rel=\"nofollow\">Report a problem with this page</a>";

/// The library where `who` may report; its store and Ana.
fn portal(data: &Path, who: WhoReports) -> (ElzevirStore, i64) {
    let ana = library(data);
    with_every_permission(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(
            CatalogChoice::PageProblems(who),
        )),
    );
    (store, ana)
}

fn sent(address: SocketAddr, cookies: &str, body: &str) -> String {
    let headers = format!("Cookie: {cookies}\r\n{FORM}");
    request(address, "POST", "/problema", &headers, body)
}

/// Items 1, 2, 5, 9 to 12: from the foot of a page to whoever keeps the portal.
#[test]
fn a_problem_goes_from_the_foot_of_the_page_to_the_portal() {
    let data = tempfile::tempdir().unwrap();
    let (store, ana) = portal(data.path(), WhoReports::Anyone);
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let search = request(address, "GET", "/search?q=machado", "", "");
    assert!(search.contains(LINK), "{search}");

    let from = format!("Referer: http://{address}/search?q=machado\r\n");
    let page = request(address, "GET", "/problema", &from, "");
    assert_status(&page, 200);
    assert!(
        page.contains("name=\"pagina\" value=\"/search?q=machado\"")
            && page.contains("name=\"robots\" content=\"noindex\"")
            && page.to_lowercase().contains("cache-control: no-store")
            && !page.contains("name=\"nome\""),
        "{page}"
    );
    let cookie = session_cookie(&page, "elzevir_patron_csrf");
    let token = csrf(&page).to_owned();
    let short = format!("csrf={token}&erro=ruim&pagina=%2Fsearch%3Fq%3Dmachado");
    let short = sent(address, &cookie, &short);
    assert_status(&short, 422);
    assert!(
        short.contains(">ruim</textarea>") && short.contains("value=\"/search?q=machado\""),
        "{short}"
    );
    let robot = format!("csrf={token}&erro=Compre+aqui&site=x");
    assert_status(&sent(address, &cookie, &robot), 400);
    let forged = "csrf=forged&erro=Compre+aqui";
    assert_status(&sent(address, &cookie, forged), 403);

    let body = format!(
        "csrf={token}&erro=O+bot%C3%A3o+%3Cb%3En%C3%A3o%3C%2Fb%3E+abre.&pagina=%2Fsearch%3Fq%3Dmachado"
    );
    let answer = sent(address, &cookie, &body);
    assert_status(&answer, 303);
    let thanks = request(
        address,
        "GET",
        "/problema?enviado=1&pagina=/search%3Fq%3Dmachado",
        "",
        "",
    );
    assert!(
        thanks.contains("Thank you.") && thanks.contains("href=\"/search?q=machado\""),
        "{thanks}"
    );
    // An address that leads out of the OPAC is not kept.
    let away = format!("csrf={token}&erro=Outro+problema.&pagina=%2F%2Fexample.org");
    assert_status(&sent(address, &cookie, &away), 303);

    let adm = sign_in(address, "adm");
    let hub = request(address, "GET", "/equipe/modulo/portal", &adm, "");
    assert!(hub.contains("2 problems reported by the public"), "{hub}");
    let list = request(address, "GET", LIST, &adm, "");
    assert!(
        list.contains("O botão &#60;b&#62;não&#60;/b&#62; abre.")
            && list.contains("<a href=\"/search?q=machado\">")
            && list.contains("page not known")
            && list.contains("2 problems waiting")
            && !list.contains("example.org"),
        "{list}"
    );
    assert!(!list.contains(LINK), "the staff pages have no such link");
    let (_, form) = list.split_once("name=\"problema\" value=\"").unwrap();
    let problem = form.split('"').next().unwrap();
    let mark = |action: &str| {
        let body = format!("csrf={}&problema={problem}&acao={action}", csrf(&list));
        request(address, "POST", LIST, &format!("{adm}{FORM}"), &body)
    };
    assert_status(&mark("resolvido"), 303);
    let gone = mark("resolvido");
    assert_status(&gone, 409);
    assert!(gone.contains("Nothing changed"), "{gone}");
    let all = request(address, "GET", &format!("{LIST}?mostrar=todos"), &adm, "");
    assert!(
        all.contains("Solved on") && all.contains("aria-label=\"Reopen: /search?q=machado\""),
        "{all}"
    );
    assert_status(&mark("reaberto"), 303);

    let cir = sign_in(address, "cir");
    assert_status(&request(address, "GET", LIST, &cir, ""), 403);
    assert_status(&request(address, "GET", LIST, "", ""), 303);
}

/// Items 1 and 2 of the choice: the link comes and goes without restarting the server.
#[test]
fn the_choice_opens_and_closes_the_form_at_once() {
    let data = tempfile::tempdir().unwrap();
    let (store, ana) = portal(data.path(), WhoReports::Nobody);
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    assert_status(&request(address, "GET", "/problema", "", ""), 404);
    assert!(!request(address, "GET", "/", "", "").contains(LINK));

    let adm = sign_in(address, "adm");
    let choose = |who: &str, action: &str| {
        let page = request(address, "GET", CHOICES, &adm, "");
        let (_, form) = page.split_once("id=\"problemas\"").unwrap();
        let (_, version) = form.split_once("name=\"row_version\" value=\"").unwrap();
        let version = version.split('"').next().unwrap();
        let body = format!(
            "csrf={}&row_version={version}&quem={who}&acao={action}",
            csrf(&page)
        );
        let path = format!("{CHOICES}/problemas");
        request(address, "POST", &path, &format!("{adm}{FORM}"), &body)
    };
    assert_status(&choose("everyone", "salvar"), 400);
    let saved = choose("patrons", "salvar");
    assert_status(&saved, 303);
    assert!(saved.contains("feito=problemas"), "{saved}");
    assert!(request(address, "GET", "/", "", "").contains(LINK));
    let visitor = request(address, "GET", "/problema", "", "");
    assert_status(&visitor, 303);
    assert!(visitor.contains("location: /conta/entrar"), "{visitor}");
    let page = request(address, "GET", "/problema", &patron_sign_in(address), "");
    assert!(page.contains("name=\"nome\" value=\"1\">"), "{page}");

    assert_status(&choose("", "desfazer"), 303);
    assert_status(&request(address, "GET", "/problema", "", ""), 404);
    assert!(!request(address, "GET", "/", "", "").contains(LINK));
}

fn problem(page: &str, patron: Option<i64>, text: &str) -> NewProblem {
    NewProblem {
        page: PublicPage::new(page),
        text: text.to_owned(),
        patron: patron.map(PatronId),
        signed_in: patron.is_some(),
        at: Timestamp::now(),
    }
}

/// Items 7, 8, 13, 14 and 16: the limits, the 180 days, the message and the patron who is
/// anonymized.
#[test]
fn the_problems_have_limits_and_an_end() {
    let data = tempfile::tempdir().unwrap();
    let (store, ana) = portal(data.path(), WhoReports::Anyone);
    let refusal = |problem: NewProblem| match store.report_problem(problem) {
        Err(RecordReportError::Refused(refusal)) => Some(refusal),
        Ok(()) => None,
        Err(error) => panic!("{error}"),
    };
    assert_eq!(store.untold_problems().unwrap(), None);
    for number in 0..MOST_OF_A_PAGE {
        let kept = problem("/", Some(ana), &format!("Problema {number}"));
        assert_eq!(refusal(kept.clone()), None);
        assert_eq!(refusal(kept), None, "sent twice, kept once");
    }
    let untold = store.untold_problems().unwrap().unwrap();
    assert_eq!(untold.count, 10);
    submit(
        &store,
        WriteCommand::PageProblems(PageProblemCommand::Told(untold.last)),
    );
    assert_eq!(store.untold_problems().unwrap(), None);

    let more = problem("/", None, "Mais um problema");
    assert_eq!(refusal(more.clone()), Some(ReportRefusal::TooMany));
    assert_eq!(refusal(problem("/listas", None, "Mais um problema")), None);
    let adm = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM staff_accounts WHERE login = 'adm'",
                [],
                |row| row.get(0),
            )
        })
        .map(elzevir_app::staff::StaffId)
        .unwrap();
    let first = store.problems(false, 1).unwrap().problems[0].id;
    store
        .solve_problem(adm, first, true, Timestamp::now())
        .unwrap();
    assert_eq!(refusal(more), None, "a solved one frees its place");
    assert_eq!(store.problems(true, 9).unwrap().total, 12);
    let second = store.problems(false, 1).unwrap().problems[0].id;
    let later = Timestamp::now() + SignedDuration::from_hours(181 * 24);
    store.solve_problem(adm, second, true, later).unwrap();
    assert_eq!(store.problems(true, 1).unwrap().total, 11);

    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Anonymize(PatronId(ana))),
    );
    let page = store.problems(true, 1).unwrap();
    assert!(page.problems.iter().all(|problem| problem.patron.is_none()));
}
