// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of what the public searched for and did not find, through the running server
//! (docs/specs/opac/searches-without-result.md, items 12 to 18), on the 200 records of the
//! staff export and fictional terms.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod common;
mod running_server;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::missed_searches::{KeepMissedSearches, MissedCount, MissedSearchCommand};
use elzevir_app::staff::{Permission, hash_password};
use jiff::civil::Date;
use jiff::{Span, Timestamp, tz::TimeZone};
use running_server::{Server, between, request, sign_in, start_with};

const PASSWORD: &str = "synthetic-password";
const PAGE: &str = "/equipe/portal/buscas-sem-resultado";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const EVERY_TERM: usize = 53;

struct Portal {
    _data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    /// The heading of a subject of the records, with letters alone.
    subject: String,
}

/// Today in UTC and the days before it.
fn ago(days: i32) -> Date {
    Timestamp::now()
        .to_zoned(TimeZone::UTC)
        .date()
        .saturating_sub(Span::new().days(days))
}

impl Portal {
    /// `ana` may do everything, `eva` keeps only the portal and `rui` only catalogs.
    fn open() -> Self {
        let (data, store) = common::imported();
        let accounts: [(&str, Vec<Permission>); 3] = [
            ("ana", Permission::ALL.into()),
            (
                "eva",
                vec![Permission::StaffInterface, Permission::NewsAndPages],
            ),
            (
                "rui",
                vec![Permission::StaffInterface, Permission::Cataloguing],
            ),
        ];
        let mut commands: Vec<WriteCommand> = accounts
            .into_iter()
            .map(|(login, permissions)| {
                WriteCommand::Staff(StaffCommand::Create {
                    login: login.to_owned(),
                    password_hash: hash_password(PASSWORD).unwrap(),
                    permissions: permissions.into_iter().collect(),
                })
            })
            .collect();
        let count = |days, term: &str, searches| MissedCount {
            day: ago(days),
            term: term.to_owned(),
            searches,
        };
        let mut counts = vec![
            count(1, "zzquimera ficticia", 9),
            count(40, "zzquimera ficticia", 2),
            count(1, "anuario estatistico", 8),
            count(2, "9788535902778", 7),
            count(60, "zzantigo", 6),
            count(1, "nome de alguem", 1),
        ];
        counts.extend((4..EVERY_TERM).map(|number| count(1, &format!("zzoutro {number:02}"), 2)));
        commands.push(WriteCommand::MissedSearches(MissedSearchCommand::Keep(
            KeepMissedSearches {
                counts,
                before: ago(179),
            },
        )));
        for command in commands {
            store.submit(command).unwrap().wait().unwrap();
        }
        let subject = store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT s.heading FROM subjects s JOIN work_subjects w ON w.subject_id = s.id
                     JOIN instances i ON i.work_id = w.work_id AND i.opac_hidden = 0
                     WHERE s.heading NOT GLOB '*[^A-Za-z]*' AND length(s.heading) > 5
                     ORDER BY s.id LIMIT 1",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        store.shutdown().unwrap();
        let (server, address) = start_with(data.path(), &["--lang", "en"]);
        Self {
            _data: data,
            _server: server,
            address,
            subject,
        }
    }

    fn get(&self, path: &str, session: &str) -> String {
        request(self.address, "GET", path, session, "")
    }

    /// Sends a form and follows it to its page.
    fn post(&self, path: &str, (session, csrf): &(String, String), body: &str) -> String {
        let sent = request(
            self.address,
            "POST",
            path,
            &format!("{session}{FORM}"),
            &format!("csrf={csrf}&{body}"),
        );
        if !sent.starts_with("HTTP/1.0 303 ") {
            return sent;
        }
        self.get(between(&sent, "location: ", '\r'), session)
    }

    /// `path` once the server has indexed what it needs to hold `text`.
    fn soon(&self, path: &str, session: &str, text: &str) -> String {
        let deadline = Instant::now() + Duration::from_mins(1);
        loop {
            let page = self.get(path, session);
            if page.contains(text) {
                return page;
            }
            assert!(Instant::now() < deadline, "no `{text}` in {page}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[test]
fn the_page_shows_what_was_missed_and_each_action_to_who_may() {
    let portal = Portal::open();
    let ana = sign_in(portal.address, "ana", PASSWORD);
    // What the sample has is found today, once it is indexed.
    portal.soon("/search?q=anuario+estatistico", "", "/record/");
    let page = portal.get(PAGE, &ana.0);
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
    assert!(page.contains(&format!("{EVERY_TERM} terms")), "{page}");
    assert!(
        !page.contains("nome de alguem"),
        "searched once, it may be a name"
    );
    let row = |term: &str| {
        let (_, after) = page.split_once(&format!("<td>{term}</td>")).unwrap();
        after.split("</tr>").next().unwrap().to_owned()
    };
    let quimera = row("zzquimera ficticia");
    assert!(
        quimera.contains("<td>11</td>\n      <td>2</td>"),
        "{quimera}"
    );
    assert!(quimera.contains("<td>Nothing</td>"), "{quimera}");
    assert!(
        quimera.contains("/equipe/aquisicao/sugestoes/nova?titulo=zzquimera"),
        "{quimera}"
    );
    assert!(row("anuario estatistico").contains("<a href=\"/search?q=anuario"));
    assert!(row("9788535902778").contains("sugestoes/nova?isbn=9788535902778"));

    // Another period and the next page, from the address.
    let month = portal.get(&format!("{PAGE}?dias=30"), &ana.0);
    assert!(month.contains(&format!("{} terms", EVERY_TERM - 1)));
    assert!(!month.contains("zzantigo") && month.contains("<td>9</td>"));
    assert!(page.contains("rel=\"next\""));
    let next = portal.get(&format!("{PAGE}?dias=90&pagina=2"), &ana.0);
    assert_eq!(next.matches("name=\"linha\"").count(), EVERY_TERM - 50);
    assert!(next.contains("rel=\"prev\"") && !next.contains("rel=\"next\""));

    // The suggestion opens filled in, and is not saved.
    let suggestion = portal.get(
        "/equipe/aquisicao/sugestoes/nova?titulo=zzquimera%20ficticia",
        &ana.0,
    );
    assert!(
        suggestion.contains("value=\"zzquimera ficticia\""),
        "{suggestion}"
    );

    // Who keeps only the portal has only what they may do, and who only catalogs is told
    // which permission the page asks for.
    let eva = sign_in(portal.address, "eva", PASSWORD);
    let hub = portal.get("/equipe/modulo/portal", &eva.0);
    assert!(hub.contains(PAGE), "{hub}");
    let page = portal.get(PAGE, &eva.0);
    assert!(page.contains("name=\"termo\""));
    assert!(!page.contains("sugestoes/nova") && !page.contains(&format!("{PAGE}/autoridade")));
    let refused = portal.get(&format!("{PAGE}/autoridade?termo=zzantigo"), &eva.0);
    assert!(refused.starts_with("HTTP/1.0 403 "), "{refused}");
    let rui = sign_in(portal.address, "rui", PASSWORD);
    let refused = portal.get(PAGE, &format!("{}Accept: text/html\r\n", rui.0));
    assert!(refused.starts_with("HTTP/1.0 403 "), "{refused}");
    assert!(refused.contains("News and pages"), "{refused}");
    assert!(portal.get(PAGE, "").starts_with("HTTP/1.0 303 "));
}

#[test]
fn noise_leaves_the_list_and_comes_back() {
    let portal = Portal::open();
    let eva = sign_in(portal.address, "eva", PASSWORD);
    let noise = format!("{PAGE}/ruido");
    let marked = portal.post(
        &noise,
        &eva,
        "termo=zzquimera+ficticia&dias=90&pagina=1&linha=0",
    );
    assert!(
        marked.contains("Marked as noise, and no longer counted: zzquimera ficticia."),
        "{marked}"
    );
    assert!(!marked.contains("<td>zzquimera ficticia</td>"));
    assert!(marked.contains("autofocus"), "the next term has the focus");
    let list = portal.get(&noise, &eva.0);
    assert!(list.contains("<td>zzquimera ficticia</td>") && list.contains("1 term"));
    let again = portal.post(&noise, &eva, "termo=zzquimera+ficticia&contar=1");
    assert!(
        again.contains("Counted again from now on: zzquimera ficticia."),
        "{again}"
    );
    assert!(again.contains("No term is marked as noise."));
    // A form made by hand marks only what the list could have.
    for (term, answer) in [("Z%40example.org", "400"), ("ZZQuimera", "400")] {
        let refused = portal.post(&noise, &eva, &format!("termo={term}"));
        assert!(
            refused.starts_with(&format!("HTTP/1.0 {answer} ")),
            "{refused}"
        );
    }
    let forged = portal.post(
        &noise,
        &(eva.0.clone(), "forged".to_owned()),
        "termo=zzantigo",
    );
    assert!(forged.starts_with("HTTP/1.0 403 "), "{forged}");
}

#[test]
fn a_term_led_to_a_subject_finds_its_records() {
    let portal = Portal::open();
    let ana = sign_in(portal.address, "ana", PASSWORD);
    let step = format!("{PAGE}/autoridade");
    let opened = portal.get(&format!("{step}?termo=zzquimera%20ficticia"), &ana.0);
    assert!(opened.contains("“zzquimera ficticia”"), "{opened}");
    let asked = format!(
        "{step}?termo=zzquimera%20ficticia&q={}",
        portal.subject.to_lowercase()
    );
    let button = format!("aria-label=\"Choose {}\"", portal.subject);
    let found = portal.soon(&asked, &ana.0, &button);
    let (before, _) = found.split_once(&button).unwrap();
    let form = before.rsplit("<form").next().unwrap();
    let id = between(form, "name=\"autoridade\" value=\"", '"');
    let class = between(form, "name=\"classe\" value=\"", '"');
    let body = format!("termo=zzquimera+ficticia&q=x&classe={class}&autoridade={id}");
    let added = portal.post(&step, &ana, &body);
    assert!(
        added.contains("Term added to the authority: zzquimera ficticia."),
        "{added}"
    );
    // The public finds the records from then on, and the list says so.
    portal.soon("/search?q=zzquimera+ficticia", "", "/record/");
    let page = portal.get(PAGE, &ana.0);
    assert!(page.contains("<a href=\"/search?q=zzquimera"), "{page}");

    let twice = portal.post(&step, &ana, &body);
    assert!(twice.starts_with("HTTP/1.0 409 "), "{twice}");
    assert!(twice.contains("this authority already has this term"));
    let gone = portal.post(
        &step,
        &ana,
        &format!("termo=zzantigo&q=&classe={class}&autoridade=999999"),
    );
    assert!(gone.contains("no longer in the catalog"), "{gone}");
}

/// Items 19 to 26: the period the library chooses, and what it says to who found nothing.
#[test]
fn the_library_chooses_the_period_and_what_to_say() {
    let portal = Portal::open();
    let ana = sign_in(portal.address, "ana", PASSWORD);
    let rules = "/equipe/admin/visibilidade";
    let choice = "/equipe/admin/visibilidade/buscas";
    let version = |page: &str| {
        let (_, form) = page.split_once("id=\"buscas\"").unwrap();
        between(form, "name=\"row_version\" value=\"", '"').to_owned()
    };
    let page = portal.get(rules, &ana.0);
    assert!(page.contains("In force: 180 days, from Elzevir."), "{page}");
    assert!(!page.contains("Go back to 180 days"));
    let first = version(&page);
    let send = |version: &str, action: &str, days: &str| {
        let body = format!("row_version={version}&acao={action}&dias={days}");
        portal.post(choice, &ana, &body)
    };
    // The preview says what goes and changes nothing.
    let preview = send(&first, "previa", "50");
    assert!(
        preview.contains("50 days: 1 term has searches or a mark past that period"),
        "{preview}"
    );
    assert!(preview.contains("In force: 180 days, from Elzevir."));
    for days in ["366", "-1", "", "muitos"] {
        let refused = send(&first, "salvar", days);
        assert!(refused.starts_with("HTTP/1.0 422 "), "{refused}");
        assert!(refused.contains("type a number of days from 0 to 365"));
    }
    let saved = send(&first, "salvar", "50");
    assert!(
        saved.contains("Saved. The list already follows it"),
        "{saved}"
    );
    assert!(saved.contains("In force: 50 days, saved by the library."));
    let stale = send(&first, "salvar", "10");
    assert!(stale.starts_with("HTTP/1.0 422 "), "{stale}");
    // The list follows at once: the period is one of its own, and an older day is gone.
    let list = portal.get(PAGE, &ana.0);
    assert!(list.contains("Everything is kept for 50 days"), "{list}");
    assert!(list.contains("?dias=50\" aria-current=\"page\""), "{list}");
    assert!(!list.contains("?dias=90\"") && !list.contains("zzantigo"));
    assert!(list.contains("/equipe/admin/visibilidade#buscas"));
    let eva = sign_in(portal.address, "eva", PASSWORD);
    assert!(!portal.get(PAGE, &eva.0).contains("visibilidade#buscas"));
    let refused = portal.post(choice, &eva, "acao=salvar&dias=5&row_version=1");
    assert!(refused.starts_with("HTTP/1.0 403 "), "{refused}");
    let none = send(&version(&saved), "salvar", "0");
    assert!(
        none.contains("In force: no days, nothing counted"),
        "{none}"
    );
    let list = portal.get(PAGE, &ana.0);
    assert!(list.contains("The library chose not to keep these searches"));
    assert!(
        list.contains("No term was searched twice") && !list.contains("zzquimera"),
        "{list}"
    );
    let undone = send(&version(&none), "desfazer", "");
    assert!(undone.contains("In force: 50 days"), "{undone}");
    let back = send(&version(&undone), "padrao", "");
    assert!(back.contains("In force: 180 days, from Elzevir."), "{back}");
}

#[test]
fn who_found_nothing_reads_what_the_library_says() {
    let portal = Portal::open();
    let eva = sign_in(portal.address, "eva", PASSWORD);
    let missed = "/search?q=zzquimera+%3Cb%3E";
    assert!(!portal.get(missed, "").contains("no-results-block"));
    let form = portal.get("/equipe/conteudo/nova?kind=block", &eva.0);
    assert!(form.contains("OPAC search without a result"), "{form}");
    let created = portal.post(
        "/equipe/conteudo",
        &eva,
        "kind=block&title=Nada&place=opac_no_results&format=markdown\
         &text=Ask+us+for+*%7Bwords%7D*+or+%5Blook+elsewhere%5D(https%3A%2F%2Fexample.org%2Fs%3Fq%3D%7Bwords%7D).",
    );
    assert!(created.starts_with("HTTP/1.0 200 "), "{created}");
    let page = portal.get(missed, "");
    assert!(
        page.contains(
            "Ask us for <em>zzquimera &lt;b&gt;</em> or \
             <a href=\"https://example.org/s?q=zzquimera%20%3Cb%3E\">look elsewhere</a>."
        ),
        "{page}"
    );
    // Only for who searched and found nothing.
    portal.soon("/search?q=anuario+estatistico", "", "/record/");
    for path in ["/search?q=anuario+estatistico", "/search", "/"] {
        assert!(!portal.get(path, "").contains("no-results-block"), "{path}");
    }
}
