// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of what enters without a purchase (docs/specs/acquisitions/gifts.md, items 27
//! to 30), with fictitious people and books.

use elzevir_app::order_record::ShortRecord;

use super::{Desk, LIST as DONORS, assert_status, library};
use crate::running_server::{header, start};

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
