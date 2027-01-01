// SPDX-License-Identifier: GPL-3.0-or-later
//! The same reading made twice, and a page reloaded after an operation: nothing is done
//! again (docs/specs/catalog/barcode-scan.md, items 30 and 31; evolution roadmap item
//! W2-07).

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::circulation_rules::RuleScopeKey;

use super::super::{late_return, open, send, store_access, value_of};
use super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

/// One session at a page that takes operations.
struct Desk {
    address: SocketAddr,
    session: String,
    form: String,
    token: String,
    branch: String,
}

impl Desk {
    fn at(address: SocketAddr, page: &str) -> Self {
        let session = sign_in(address, "cir");
        let shown = request(address, "GET", page, &session, "");
        Self {
            address,
            form: format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
            token: csrf(&shown).to_owned(),
            branch: selected_desk(&shown).to_owned(),
            session,
        }
    }

    fn get(&self, page: &str) -> String {
        request(self.address, "GET", page, &self.session, "")
    }

    /// Sends an operation without following its answer.
    fn sent(&self, path: &str, fields: &str) -> String {
        let body = format!("csrf={}&desk={}&{fields}", self.token, self.branch);
        send(self.address, "POST", path, &self.form, &body)
    }

    /// Sends an operation, checks that it answers with an address, and opens it twice: as
    /// the browser does, and as a reload does. The first says `said`; the second does not,
    /// and neither address says anything of it.
    fn done(&self, path: &str, fields: &str, page: &str, said: &str) -> String {
        let answer = self.sent(path, fields);
        assert_status(&answer, 303);
        assert!(
            answer.contains(&format!("location: {page}\r\n")),
            "{answer}"
        );
        let first = self.get(page);
        assert_status(&first, 200);
        assert!(first.contains(said), "{said}: {first}");
        let reloaded = self.get(page);
        assert_status(&reloaded, 200);
        assert!(!reloaded.contains(said), "{said}: {reloaded}");
        reloaded
    }
}

fn count(data: &Path, query: &str) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(query, [], |row| row.get(0)).unwrap()
}

/// Lets every loan be renewed `allowed` times.
fn renewals(data: &Path, allowed: &str) {
    let store = open(data);
    store_access::submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some(allowed.to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    store.shutdown().unwrap();
}

/// `minutes` before now, as the store reads a moment.
pub(super) fn before(minutes: i64) -> String {
    jiff::Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_mins(minutes))
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

#[test]
fn reloading_after_an_operation_on_the_record_never_repeats_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    renewals(data.path(), "1");
    let (server, address) = start(data.path());
    let record = format!("/equipe/leitores/{ana}");
    let desk = Desk::at(address, &record);
    let action = format!("{record}/circulacao");

    desk.done(&action, "op=lend&barcode=0001", &record, "Lent until ");
    let renewed = "Renewed until ";
    let loans = format!("{record}?secao=emprestimos");
    desk.done(
        &format!("{action}?secao=emprestimos"),
        "op=renew%3A0001",
        &loans,
        renewed,
    );
    assert_eq!(count(data.path(), "SELECT renewals FROM loans"), 1);
    desk.done(&action, "op=return%3A0001", &record, "Returned: 0001");
    assert_eq!(count(data.path(), "SELECT count(*) FROM loans"), 0);
    // A list of codes too: what was not lent is still in it, and a reload lends nothing.
    let list = "op=lend-list&codes=0001%0D%0A9999";
    let answer = desk.sent(&action, list);
    assert_status(&answer, 303);
    let shown = desk.get(&record);
    assert!(shown.contains("Lent from the list: 1 of 2."), "{shown}");
    assert!(shown.contains("\n9999</textarea>"), "{shown}");
    assert!(!desk.get(&record).contains("Lent from the list"));
    assert_eq!(count(data.path(), "SELECT count(*) FROM loans"), 1);
    // A refusal did nothing, so it answers at once, with the status that says so.
    assert_status(&desk.sent(&action, "op=lend&barcode=9999"), 422);
    drop(server);
}

#[test]
fn reloading_after_a_payment_never_repeats_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    let (server, address) = start(data.path());
    let record = format!("/equipe/leitores/{ana}");
    let desk = Desk::at(address, &record);
    let name = value_of(&desk.get(&record), "send");
    let page = desk.done(
        &format!("{record}/conta"),
        &format!("op=pay&amount=2&send={name}"),
        &format!("{record}?secao=conta"),
        "Paid 2.00. The patron owes 3.00.",
    );
    assert!(page.contains("Owes 3.00."), "{page}");
    assert_eq!(page.matches("<td>Payment</td>").count(), 1, "{page}");
    drop(server);
}

#[test]
fn reloading_the_desks_never_repeats_the_reading() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    renewals(data.path(), "1");
    let store = open(data.path());
    store_access::lend_first_item(&store, ana, &before(60));
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let checkin = "/equipe/circulacao/devolucao";
    let renewal = "/equipe/circulacao/renovacao";
    let desk = Desk::at(address, checkin);

    desk.done(renewal, "barcode=0001", renewal, "0001");
    assert_eq!(count(data.path(), "SELECT renewals FROM loans"), 1);
    desk.done(checkin, "barcode=0001", checkin, "Returned: 0001");
    // What one page left never shows on the other, nor in another session.
    assert_status(&desk.sent(checkin, "barcode=0001"), 303);
    let other = sign_in(address, "cir");
    let said = "had already been returned at ";
    for (session, page) in [(&desk.session, renewal), (&other, checkin)] {
        let shown = request(address, "GET", page, session, "");
        assert!(!shown.contains(said), "{shown}");
    }
    assert!(desk.get(checkin).contains(said));
    drop(server);
}

#[test]
fn an_item_read_twice_in_renewal_is_renewed_once() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    renewals(data.path(), "5");
    let store = open(data.path());
    store_access::lend_first_item(&store, ana, &before(60));
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let renewal = "/equipe/circulacao/renovacao";
    let desk = Desk::at(address, "/equipe/circulacao/devolucao");
    let already = "0001 had already been renewed at ";

    desk.done(renewal, "barcode=0001", renewal, "Renewed: 0001");
    desk.done(renewal, "barcode=0001", renewal, already);
    assert_eq!(count(data.path(), "SELECT renewals FROM loans"), 1);
    // The button of the loan on the record still gives it more time.
    let record = format!("/equipe/leitores/{ana}");
    let action = format!("{record}/circulacao");
    assert_status(&desk.sent(&action, "op=renew%3A0001&barcode="), 303);
    assert_eq!(count(data.path(), "SELECT renewals FROM loans"), 2);
    drop(server);
}

#[test]
fn an_item_read_twice_is_told_so_and_an_older_loan_still_asks() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let record = format!("/equipe/leitores/{ana}");
    let desk = Desk::at(address, &record);
    let action = format!("{record}/circulacao");
    let already = "had already been lent to this patron at ";

    desk.done(&action, "op=lend&barcode=0001", &record, "Lent until ");
    // Read twice, or a confirmation sent twice: neither asks nor refuses.
    for again in ["op=lend&barcode=0001", "op=confirm%3A0001&barcode="] {
        let page = desk.done(&action, again, &record, already);
        assert!(!page.contains("pending-code"), "{page}");
    }
    assert_eq!(
        count(data.path(), "SELECT count(*) + sum(renewals) FROM loans"),
        1
    );
    let checkin = "/equipe/circulacao/devolucao";
    desk.done(checkin, "barcode=0001", checkin, "Returned: 0001");
    let twice = "0001 had already been returned at ";
    desk.done(checkin, "barcode=0001", checkin, twice);
    assert_eq!(count(data.path(), "SELECT count(*) FROM returned_loans"), 1);
    drop(server);

    let store = open(data.path());
    store_access::lend_first_item(&store, ana, &before(6));
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let desk = Desk::at(address, &record);
    let asks = desk.sent(&action, "op=lend&barcode=0001");
    assert_status(&asks, 422);
    assert!(
        asks.contains("pending-code") && !asks.contains(already),
        "{asks}"
    );
    drop(server);
}
