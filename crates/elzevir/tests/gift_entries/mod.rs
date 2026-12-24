// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of what enters without a purchase (docs/specs/acquisitions/gifts.md, items 27
//! to 30), with fictitious people and books.

use std::path::Path;

use elzevir_app::order_record::ShortRecord;

use super::{Desk, LIST as DONORS, assert_status, library};
use crate::running_server::{header, start};
use crate::sru_stand_in::{ANSWER, ISBN, draft_key, sru};

const GIFTS: &str = "/equipe/aquisicao/doacoes";

impl Desk {
    /// Where a form sent to `path` leads.
    fn sent(&self, path: &str, fields: &[(&str, &str)]) -> String {
        let done = self.post(path, fields);
        assert_status(&done, 303);
        header(&done, "location").unwrap().to_owned()
    }

    /// Registers what came from `donor` and returns the page.
    fn give(&self, kind: &str, donor: &str) -> String {
        self.sent(&format!("{GIFTS}/nova"), &entry(kind, donor))
    }

    /// Writes `title` down and returns its page.
    fn write_down(&self, page: &str, title: &str) -> String {
        let fields = [("title", title), ("copies", "1")];
        let done = self.sent(&format!("{page}/titulos"), &fields);
        let (_, id) = done.split_once("?incluido=").unwrap();
        format!("{page}/titulos/{id}")
    }
}

fn entry<'a>(kind: &'a str, donor: &'a str) -> [(&'a str, &'a str); 4] {
    [
        ("kind", kind),
        ("donor", donor),
        ("branch", "1"),
        ("received_on", "2026-03-10"),
    ]
}

#[test]
fn a_gift_is_registered_its_titles_written_down_and_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    let empty = desk.get(GIFTS);
    assert!(empty.contains("Nothing is registered yet"), "{empty}");
    let donor = desk.add("Ágata Fictícia");

    // The donor's name, whole or in part, or the number.
    let page = desk.give("gift", "agata");
    let shown = desk.get(&page);
    assert!(shown.contains("<h1>Gift 1</h1>"), "{shown}");
    assert!(shown.contains(r#"value="1 · Ágata Fictícia""#), "{shown}");
    assert!(shown.contains(&format!(r#"href="{donor}""#)));
    assert!(shown.contains("No title written down yet."));
    // Ready for the first book.
    assert!(shown.contains(r#"name="isbn" value="" maxlength="40" autocomplete="off" autofocus"#));

    let title = desk.write_down(&page, "O rio fictício");
    let listed = desk.get(&page);
    assert!(listed.contains("Copies: 1 waiting, 0 accepted, 0 refused."));
    let waiting = desk.get(GIFTS);
    assert!(waiting.contains("Gift 1</a>"), "{waiting}");
    assert!(waiting.contains("Ágata Fictícia"));

    // Where a refused title goes is always said.
    let nowhere = desk.post(&format!("{title}/recusar"), &[("row_version", "1")]);
    assert_status(&nowhere, 422);
    assert!(nowhere.contains("Choose where the title goes."));
    let fields = [("row_version", "1"), ("destination", "passed_on")];
    let done = desk.sent(&format!("{title}/recusar"), &fields);
    let after = desk.get(&done);
    assert!(after.contains("On to another library"), "{after}");
    assert!(after.contains("0 waiting, 0 accepted, 1 refused."));
    // Sent twice, the second is told that the page is old.
    let twice = desk.post(&format!("{title}/recusar"), &fields);
    assert_status(&twice, 422);
    assert!(twice.contains("changed by someone else"), "{twice}");
    assert!(desk.get(GIFTS).contains("None found."));
    assert!(desk.get(&format!("{GIFTS}?ver=todas")).contains("Gift 1"));

    // The decision goes back, the title is corrected and then taken out.
    let version = |number| [("row_version", number)];
    assert_eq!(desk.sent(&format!("{title}/reabrir"), &version("2")), title);
    let fields = [
        ("row_version", "3"),
        ("title", "O rio corrigido"),
        ("copies", "2"),
    ];
    desk.sent(&title, &fields);
    assert!(desk.get(&page).contains("Copies: 2 waiting"));
    desk.sent(&format!("{title}/retirar"), &version("4"));
    assert_status(&desk.get(&title), 404);

    let history = desk.get(&format!("{page}/historico"));
    for line in [
        "Gift or exchange registered",
        "Title added",
        "Title refused",
        "Title put back to wait",
        "Title changed",
        "Title taken out",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
    assert!(!history.contains("gata"));
    // The donor's own history shows the gift, and the donor stays while it does.
    assert!(
        desk.get(&format!("{donor}/historico"))
            .contains("Gift or exchange registered")
    );
    let kept = desk.post(&format!("{donor}/apagar"), &version("1"));
    assert_status(&kept, 422);
    assert!(kept.contains("One gift or exchange names this donor"));

    let deleted = desk.sent(&format!("{page}/apagar"), &version("1"));
    assert_eq!(deleted, format!("{GIFTS}?apagada=1"));
    assert_status(&desk.get(&page), 404);
}

#[test]
fn an_entry_that_is_not_clear_is_asked_again_with_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    desk.add("Ana Fictícia");
    desk.add("Ana Fictícia Souza");
    let new = format!("{GIFTS}/nova");
    let refused = |fields: &[(&str, &str)], why: &str| {
        let page = desk.post(&new, fields);
        assert_status(&page, 422);
        assert!(page.contains(why), "{why}: {page}");
        page
    };
    refused(&entry("exchange", ""), "An exchange needs to say who");
    refused(&entry("gift", "Bento"), "No donor has this name or number");
    refused(&entry("gift", "99"), "No donor has this name or number");
    let mut late = entry("gift", "");
    late[3].1 = "2999-01-01";
    let kept = refused(&late, "The day it came is after today");
    assert!(kept.contains(r#"value="2999-01-01""#), "{kept}");

    // A name of two donors asks which, and the answer keeps the rest of the form.
    let asked = refused(&entry("exchange", "ana"), "More than one donor");
    assert!(asked.contains("Ana Fictícia Souza (Person, number 2)</button>"));
    assert!(asked.contains(r#"value="exchange" checked"#));
    let mut chosen = entry("exchange", "ana").to_vec();
    chosen.push(("chosen", "2"));
    let page = desk.sent(&new, &chosen);
    assert!(desk.get(&page).contains("<h1>Exchange 1</h1>"));
    assert!(desk.get(&page).contains("2 · Ana Fictícia Souza"));
    // The whole name is one donor's, though it is part of another's.
    let page = desk.give("gift", "ana fictícia");
    assert!(desk.get(&page).contains(r#"value="1 · Ana Fictícia""#));
    // From the donor's page, the donor is already there.
    let from = desk.get(&format!("{new}?doador=2"));
    assert!(from.contains(r#"value="2 · Ana Fictícia Souza""#));
    let of = desk.get(&format!("{GIFTS}?ver=todas&doador=2"));
    assert!(of.contains("Exchange 1") && !of.contains("Gift 2"), "{of}");

    // A title without a name stays typed, and the name is asked for.
    let titles = format!("{page}/titulos");
    let nameless = desk.post(&titles, &[("author", "Souza, Bia"), ("copies", "1")]);
    assert_status(&nameless, 422);
    assert!(nameless.contains("Type the title of the book."));
    assert!(nameless.contains(r#"value="Souza, Bia""#));
}

#[test]
fn an_isbn_of_the_catalog_brings_its_title() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let short = ShortRecord {
        title: "Atlas fictício das marés".to_owned(),
        author: "Souza, Bia Fictícia".to_owned(),
        isbn: "978-85-359-0277-8".to_owned(),
        year: "2020".to_owned(),
        ..ShortRecord::default()
    };
    super::with_record(data.path(), short.record().unwrap());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    let page = desk.give("gift", "");
    assert!(desk.get(&page).contains("Gift 1"));
    let titles = format!("{page}/titulos");
    let done = desk.sent(&titles, &[("isbn", "9788535902778"), ("copies", "1")]);
    let added = desk.get(&done);
    assert!(added.contains("Added: Atlas fictício das marés"), "{added}");
    assert!(added.contains("Souza, Bia Fictícia · 2020 · 9788535902778"));
    // One the catalog does not have keeps the ISBN and asks for the title.
    let unknown = desk.post(&titles, &[("isbn", "9788535910667"), ("copies", "1")]);
    assert_status(&unknown, 422);
    assert!(unknown.contains("does not have this ISBN yet"));
    assert!(unknown.contains(r#"value="9788535910667""#));
}

#[test]
fn the_entries_need_the_permission_and_hide_a_patron() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let both = Desk::sign_in(address, "both");
    let card = [("kind", "person"), ("cardnumber", "FIC100")];
    both.sent(&format!("{DONORS}/novo"), &card);
    let page = both.give("gift", "quintanilha");
    assert!(both.get(&page).contains("Zebedeu Quintanilha"));
    let gifts = Desk::sign_in(address, "gifts");
    for path in [
        page.clone(),
        GIFTS.to_owned(),
        format!("{GIFTS}?doador=1"),
        format!("{GIFTS}/nova?doador=1"),
    ] {
        let withheld = gifts.get(&path);
        assert_status(&withheld, 200);
        assert!(!withheld.contains("Quintanilha"), "{path}: {withheld}");
    }
    // The name finds nobody, so it does not say that the person is a patron.
    let by_name = gifts.post(&format!("{GIFTS}/nova"), &entry("gift", "quintanilha"));
    assert_status(&by_name, 422);
    assert!(by_name.contains("No donor has this name or number"));
    // Saving the page as it is keeps the donor.
    let mut same = entry("gift", "1").to_vec();
    same.push(("row_version", "1"));
    gifts.sent(&page, &same);
    assert!(both.get(&page).contains("1 · Zebedeu Quintanilha"));

    let hub = gifts.get("/equipe/modulo/aquisicoes");
    assert!(hub.contains(&format!(r#"href="{GIFTS}""#)), "{hub}");
    let cat = Desk::sign_in(address, "cat");
    for path in [GIFTS.to_owned(), format!("{GIFTS}/nova"), page.clone()] {
        assert_status(&cat.get(&path), 403);
    }
    let forged = Desk {
        csrf: "forged".to_owned(),
        ..gifts
    };
    let version = [("row_version", "2")];
    assert_status(&forged.post(&format!("{page}/apagar"), &version), 403);
}

#[test]
fn an_entry_prints_its_agreement_and_letter_of_thanks() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    desk.add("Ágata Fictícia");
    let page = desk.give("gift", "agata");
    let papers = [format!("{page}/termo"), format!("{page}/agradecimento")];
    let none = |why: &str| {
        let shown = desk.get(&page);
        assert!(shown.contains(why), "{why}: {shown}");
        assert!(!shown.contains(&papers[0]), "{shown}");
        for paper in &papers {
            assert_status(&desk.get(paper), 404);
        }
    };
    none("once a title is written down");
    let title = desk.write_down(&page, "O rio fictício");
    let shown = desk.get(&page);
    for paper in &papers {
        assert!(shown.contains(&format!(r#"href="{paper}""#)), "{shown}");
        let pdf = desk.get(paper);
        assert_status(&pdf, 200);
        assert_eq!(header(&pdf, "content-type"), Some("application/pdf"));
        assert!(pdf.contains("%PDF-"));
    }
    let refuse = |version, destination| {
        let fields = [("row_version", version), ("destination", destination)];
        desk.sent(&format!("{title}/recusar"), &fields);
    };
    refuse("1", "discarded");
    assert_status(&desk.get(&papers[0]), 200);
    desk.sent(&format!("{title}/reabrir"), &[("row_version", "2")]);
    refuse("3", "returned");
    none("once a title is written down");

    // Nobody signs an anonymous gift.
    let anonymous = desk.give("gift", "");
    desk.write_down(&anonymous, "O mar fictício");
    assert!(desk.get(&anonymous).contains("since nobody was named"));
    assert_status(&desk.get(&format!("{anonymous}/termo")), 404);
}

#[test]
fn the_papers_of_a_patron_are_for_who_may_see_patrons_and_are_logged() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let both = Desk::sign_in(address, "both");
    let gifts = Desk::sign_in(address, "gifts");
    let card = [("kind", "person"), ("cardnumber", "FIC100")];
    both.sent(&format!("{DONORS}/novo"), &card);
    let page = both.give("gift", "1");
    both.write_down(&page, "O rio fictício");
    let paper = format!("{page}/termo");
    let opened = "SELECT count(*) FROM audit_log WHERE kind = 'patrons.view'";

    let withheld = gifts.get(&page);
    assert!(withheld.contains("your account may not see patrons"));
    assert!(!withheld.contains(&paper), "{withheld}");
    assert_status(&gifts.get(&paper), 403);
    assert_eq!(number(data.path(), opened), 0);

    assert!(both.get(&page).contains(&paper));
    assert_status(&both.get(&paper), 200);
    assert_eq!(number(data.path(), opened), 1);
}

#[test]
fn the_report_has_a_line_for_each_entry_and_names_no_donor() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    desk.add("Ágata Fictícia");
    let page = desk.give("gift", "agata");
    desk.write_down(&page, "O rio fictício");
    let refused = desk.write_down(&page, "O mar fictício");
    let fields = [("row_version", "1"), ("destination", "discarded")];
    desk.sent(&format!("{refused}/recusar"), &fields);
    let asked = |from, to| {
        let query = format!("relatorio=entradas&de={from}&ate={to}");
        format!("/equipe/relatorios?{query}")
    };
    let report = desk.get(&asked("2026-03-10", "2026-03-10"));
    assert_status(&report, 200);
    assert!(
        report.contains("<td>Gift 1</td><td>2026-03-10</td>"),
        "{report}"
    );
    assert!(report.contains("<td>2</td><td>0</td><td>1</td><td>1</td>"));
    assert!(!report.contains("gata"), "{report}");
    let csv = desk.get(&format!(
        "{}&formato=csv",
        asked("2026-03-01", "2026-03-31")
    ));
    assert!(csv.contains("relatorio-entradas.csv"));
    let lines: Vec<&str> = csv.lines().rev().take(3).collect();
    assert_eq!(lines[0], "Total,,,2,0,1,1");
    assert!(lines[1].starts_with("Gift 1,2026-03-10,") && lines[1].ends_with(",2,0,1,1"));
    assert!(lines[2].ends_with("Copies that came,Accepted,Refused,Copies waiting"));
    let before = desk.get(&asked("2026-01-01", "2026-03-09"));
    assert!(before.contains("<td>Total</td><td></td><td></td><td>0</td>"));
    let backwards = desk.get(&asked("2026-03-10", "2026-03-01"));
    assert_status(&backwards, 422);
}

/// What the database of `data` answers to `sql`.
fn number(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

/// The place of the Items, with `more`.
fn placed<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut fields = vec![
        ("row_version", "1"),
        ("accepted", "1"),
        ("item_branch", "1"),
        ("item_policy", "1"),
    ];
    fields.extend_from_slice(more);
    fields
}

#[test]
fn a_title_the_catalog_has_is_accepted_and_the_next_starts_in_the_same_place() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    super::with_policy(data.path(), "Livro");
    let short = ShortRecord {
        title: "Atlas fictício das marés".to_owned(),
        isbn: "9788535902778".to_owned(),
        ..ShortRecord::default()
    };
    super::with_record(data.path(), short.record().unwrap());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    let page = desk.give("gift", "");
    let titles = format!("{page}/titulos");
    desk.sent(&titles, &[("isbn", "9788535902778"), ("copies", "3")]);
    let title = format!("{titles}/1");

    // The ISBN names the record, so its form comes at once, with what the library has.
    let form = desk.get(&title);
    assert_status(&form, 200);
    for part in [
        "Accept this title",
        r#"name="record" value="1""#,
        "<dt>Items in the library</dt><dd>0</dd>",
        r#"name="accepted" value="3" min="1" max="3""#,
        // The branch is the entry's, so the policy is asked first.
        r#"<select name="item_policy" autofocus>"#,
    ] {
        assert!(form.contains(part), "{part}: {form}");
    }

    // Without a policy, with more copies than came or of no record, nothing is made.
    let accept = format!("{title}/aceitar");
    let refused = |fields: &[(&str, &str)], why: &str| {
        let page = desk.post(&accept, fields);
        assert_status(&page, 422);
        assert!(page.contains(why), "{why}: {page}");
        page
    };
    let stored = [("record", "1")];
    let mut no_policy = placed(&stored);
    no_policy[3].1 = "";
    refused(&no_policy, "Choose the library and the circulation policy");
    let mut many = placed(&stored);
    many[1].1 = "4";
    let kept = refused(&many, "no more than came");
    assert!(kept.contains(r#"value="4" min="1""#), "{kept}");
    refused(&placed(&[("record", "99")]), "no longer in the catalog");
    let items = || number(data.path(), "SELECT count(*) FROM items");
    assert_eq!(items(), 0);

    // Two of three stay: the third waits, and starts where the others went.
    let mut two = placed(&stored);
    two[1].1 = "2";
    let done = desk.sent(&accept, &two);
    assert_eq!(done, format!("{page}?decidido=1"));
    let after = desk.get(&done);
    assert!(after.contains("1 waiting, 2 accepted, 0 refused."));
    let gifts = "SELECT count(*) FROM item_sources WHERE source = 'gift'";
    assert_eq!(number(data.path(), gifts), 2);
    // The same form sent twice makes the Items once.
    assert_status(&desk.post(&accept, &two), 422);
    assert_eq!(items(), 2);
    let accepted = desk.get(&title);
    assert!(!accepted.contains("Accept this title"), "{accepted}");
    assert!(accepted.contains("/equipe/acervo/instancia/1/exemplares"));
    let rest = desk.get(&format!("{titles}/2"));
    assert!(rest.contains("<dt>Items in the library</dt><dd>2</dd>"));
    assert!(rest.contains(r#"<option value="1" selected>Livro</option>"#));
    assert!(rest.contains(r#"aria-describedby="order-line-barcode-hint" autofocus>"#));

    let history = desk.get(&format!("{page}/historico"));
    assert!(history.contains("Title accepted"), "{history}");
    let cat = Desk::sign_in(address, "cat");
    assert_status(&cat.post(&accept, &two), 403);
}

#[test]
fn a_new_title_is_accepted_as_typed_unless_it_repeats_a_record() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    super::with_policy(data.path(), "Livro");
    let short = ShortRecord {
        title: "O rio fictício".to_owned(),
        author: "Souza, Bia Fictícia".to_owned(),
        ..ShortRecord::default()
    };
    super::with_record(data.path(), short.record().unwrap());
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    let page = desk.give("gift", "");
    let title = desk.write_down(&page, "O rio fictício");
    // The catalog is searched by what was written down; no draft source is configured.
    let search = desk.get(&title);
    assert!(search.contains(r#"name="busca" value="O rio fictício""#));
    assert!(!search.contains("draft-source"));
    let typing = desk.get(&format!("{title}?novo=1"));
    assert!(typing.contains(r#"name="title" value="O rio fictício""#));

    let accept = format!("{title}/aceitar");
    let author = ("author", "Souza, Bia Fictícia");
    let nameless = desk.post(&accept, &placed(&[("novo", "1"), ("title", ""), author]));
    assert_status(&nameless, 422);
    assert!(nameless.contains(r#"value="Souza, Bia Fictícia""#));
    let mut typed = placed(&[("novo", "1"), ("title", "O rio fictício"), author]);
    let repeats = desk.post(&accept, &typed);
    assert_status(&repeats, 422);
    assert!(repeats.contains("This may already be in the catalog"));
    assert!(repeats.contains(&format!(r#"href="{title}?registro=1""#)));
    let records = || number(data.path(), "SELECT count(*) FROM instances");
    assert_eq!(records(), 1);
    typed.push(("confirmed", "1"));
    desk.sent(&accept, &typed);
    assert_eq!(records(), 2);
    assert_eq!(number(data.path(), "SELECT count(*) FROM items"), 1);
}

#[test]
fn a_title_is_accepted_as_a_source_describes_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    super::with_policy(data.path(), "Livro");
    std::fs::write(
        data.path().join("elzevir.toml"),
        format!(
            "[[draft_sources]]\nname = \"Local\"\nkind = \"sru\"\nurl = \"{}\"\nown_network = true\n\
             [draft_sources.fields]\nisbn = \"bath.isbn\"\n",
            // Every record it has fits the page: a page that did not come whole is not kept.
            sru(ANSWER.replace(">37<", ">3<"))
        ),
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let desk = Desk::sign_in(address, "gifts");
    let page = desk.give("gift", "");
    let fields = [("isbn", ISBN), ("title", "O rio"), ("copies", "1")];
    desk.sent(&format!("{page}/titulos"), &fields);
    let title = format!("{page}/titulos/1");
    // An ISBN the catalog does not have is asked of the source by the page itself.
    assert!(desk.get(&title).contains("hx-trigger=\"load\""));
    let search = format!("{title}?busca={ISBN}&fonte=1");
    let key = draft_key(&desk.get(&search));
    // The answer is kept, and the link beside it asks the source again (copy-cataloging.md,
    // item 16).
    let kept = desk.get(&search);
    assert!(kept.contains("Kept answer"), "{kept}");
    let again = desk.get(&format!("{search}&denovo=1"));
    assert!(!again.contains("Kept answer"), "{again}");
    assert!(again.contains("O rio das águas claras"), "{again}");
    let form = desk.get(&format!("{title}?rascunho={key}"));
    assert!(form.contains("Record described by Local"), "{form}");
    let accept = format!("{title}/aceitar");
    let lost = desk.post(&accept, &placed(&[("rascunho", "unknown")]));
    assert_status(&lost, 422);
    assert!(lost.contains("The draft expired"), "{lost}");
    assert!(lost.contains(r#"name="title" value="O rio""#), "{lost}");
    desk.sent(&accept, &placed(&[("rascunho", &key)]));
    let brought = "SELECT count(*) FROM instances";
    assert_eq!(number(data.path(), brought), 1);
    let after = desk.get(&format!("{page}?decidido=1"));
    assert!(after.contains("0 waiting, 1 accepted"), "{after}");
}
