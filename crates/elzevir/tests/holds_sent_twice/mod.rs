// SPDX-License-Identifier: GPL-3.0-or-later
//! The forms that place holds, sent twice by a double click or by the page sent again, place
//! each hold once, and a form opened anew asks for another
//! (docs/specs/circulation/holds.md, item 3c). Probe T18 of the code audit, inverted.

use super::several_titles::four_titles;
use super::*;

/// A library where a patron may keep several holds of one title, so that no rule stops the
/// second sending.
fn several_per_title(data: &Path) -> i64 {
    let ana = four_titles(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: ["reservesallowed", "holds_per_record"]
                .map(|rule| (rule.to_owned(), Some("20".to_owned())))
                .into(),
        })),
    );
    store.shutdown().unwrap();
    ana
}

/// How many holds there are.
fn holds(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM holds", [], |row| row.get(0))
        .unwrap()
}

/// Who sends the forms, and where.
struct Sender<'a> {
    address: SocketAddr,
    who: &'a str,
}

impl Sender<'_> {
    fn page(&self, path: &str) -> String {
        let page = request(self.address, "GET", path, self.who, "");
        assert_status(&page, 200);
        page
    }

    /// The token and the name of the sending of the form in `page`, with `fields`.
    fn form(page: &str, fields: &str) -> String {
        let (token, send) = (csrf(page), value_of(page, "send"));
        format!("csrf={token}&send={send}&{fields}")
    }

    fn post(&self, path: &str, body: &str) -> String {
        let who = self.who;
        let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
        request(self.address, "POST", path, &headers, body)
    }
}

#[test]
fn a_hold_form_the_patron_sends_twice_places_each_hold_once() {
    let data = tempfile::tempdir().unwrap();
    let ana = several_per_title(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let who = patron_sign_in(address);
    let reader = Sender { address, who: &who };

    let form = reader.page("/conta/reservar/1");
    let pickup = format!("pickup={}", selected_option(&form));
    let body = Sender::form(&form, &pickup);
    for _ in 0..2 {
        let placed = reader.post("/conta/reservar/1", &body);
        assert_status(&placed, 303);
        assert!(placed.contains("/conta?aviso=reserva#"), "{placed}");
    }
    assert_eq!(holds(data.path()), 1);
    // The same page with another day typed, and the form opened anew, ask for others.
    let later = format!("{body}&last_day=2099-01-31");
    assert_status(&reader.post("/conta/reservar/1", &later), 303);
    let anew = Sender::form(&reader.page("/conta/reservar/1"), &pickup);
    assert_status(&reader.post("/conta/reservar/1", &anew), 303);
    assert_eq!(holds(data.path()), 3);

    // Several titles at once; the same sending with one more, which has no Item to hold.
    let titles = "registro=2&registro=3";
    let several = reader.page(&format!("/conta/reservar?{titles}"));
    let body = Sender::form(&several, &format!("{pickup}&{titles}"));
    for _ in 0..2 {
        let placed = reader.post("/conta/reservar", &body);
        assert_status(&placed, 303);
    }
    let with_refused = format!("{body}&registro=4");
    let some = reader.post("/conta/reservar", &with_refused);
    assert_status(&some, 422);
    assert!(some.contains("2 holds placed;"), "{some}");
    assert_eq!(holds(data.path()), 5);
}

#[test]
fn a_hold_form_the_staff_send_twice_places_each_hold_once() {
    let data = tempfile::tempdir().unwrap();
    let ana = several_per_title(data.path());
    let (_server, address) = start(data.path());
    let who = sign_in(address, "cir");
    let desk = Sender { address, who: &who };

    let record = format!("/equipe/leitores/{ana}");
    let action = format!("{record}/reservas");
    let page = desk.page(&record);
    let at = selected_desk(&page).to_owned();
    let asked = format!("desk={at}&op=place&barcode=0002&level=record&pickup={at}&note=");
    let body = Sender::form(&page, &asked);
    let first = desk.post(&action, &body);
    assert_status(&first, 200);
    assert!(first.contains("Hold placed"), "{first}");
    let again = desk.post(&action, &body);
    assert_status(&again, 200);
    assert!(
        again.contains("This was already recorded: the form was sent twice."),
        "{again}"
    );
    assert_eq!(holds(data.path()), 1);
    // The page that answered has a form of its own, for a second hold asked for on purpose.
    let anew = Sender::form(&again, &asked);
    assert!(desk.post(&action, &anew).contains("Hold placed"));
    assert_eq!(holds(data.path()), 2);

    // The titles selected in the catalog, for the patron whose card number was typed.
    let titles = "registro=1&registro=3";
    let selected = desk.page(&format!("/equipe/circulacao/reservar?{titles}"));
    let asked = format!("op=place&{titles}&pickup={at}&leitor=000123");
    let body = Sender::form(&selected, &asked);
    for _ in 0..2 {
        let placed = desk.post("/equipe/circulacao/reservar", &body);
        assert_status(&placed, 303);
        assert!(placed.contains("feitas=2&"), "{placed}");
    }
    assert_eq!(holds(data.path()), 4);
}
