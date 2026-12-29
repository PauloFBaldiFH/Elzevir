// SPDX-License-Identifier: GPL-3.0-or-later
//! The volumes of a set in an import (docs/specs/catalog/record-matching.md, items 3a and
//! 8a): the ISBN of the whole joins none, and a match is shown by its title.
use super::*;

/// One volume, with the ISBN of the whole and its own.
fn volume(number: u8, name: &str, own: &str) -> String {
    format!(
        concat!(
            "=LDR  00000nam a2200000 a 4500\n",
            "=020  \\\\$a9788531403675 (obra completa)\n",
            "=020  \\\\$a{own} (v. {number})\n",
            "=245  10$aHistória geral da África.$nv. {number}.$p{name}\n",
            "=260  \\\\$aBrasília :$bUNESCO,$c2010\n",
        ),
        own = own,
        number = number,
        name = name,
    )
}

/// How many records the catalog has.
fn stored(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
        .unwrap()
}

struct Desk {
    address: SocketAddr,
    cookie: String,
    token: String,
}

impl Desk {
    /// Uploads `source` to be matched by ISBN, and its reviewed page.
    fn review(&self, source: &str) -> (String, String) {
        let created = upload(self.address, &self.cookie, &self.token, source, false);
        assert_status(&created, 303);
        let url = header(&created, "location").to_owned();
        let token = &self.token;
        let matching = format!(
            "csrf={token}&revision=1&action=matching&rule=isbn&on_match=ignore&on_no_match=create&items=always"
        );
        let rule = format!("{url}/regra");
        assert_status(&form(self.address, &rule, &self.cookie, &matching), 303);
        let fields = format!("csrf={token}&revision=2");
        let review = form(
            self.address,
            &format!("{url}/prever"),
            &self.cookie,
            &fields,
        );
        assert_status(&review, 200);
        (url, review)
    }

    fn confirm(&self, url: &str) {
        let fields = format!("csrf={}&revision=2", self.token);
        let confirmed = form(
            self.address,
            &format!("{url}/confirmar"),
            &self.cookie,
            &fields,
        );
        assert_status(&confirmed, 303);
    }
}

#[test]
fn the_isbn_of_a_set_joins_no_volumes_and_a_match_is_shown_by_its_title() {
    let data = tempfile::tempdir().unwrap();
    account(data.path());
    let (_server, address) = start(data.path());
    let cookie = sign_in(address, "ana");
    let home = request(address, "GET", IMPORT, &format!("Cookie: {cookie}\r\n"), "");
    let desk = Desk {
        address,
        token: csrf(&home).to_owned(),
        cookie,
    };
    let t = elzevir_web_templates::I18n::english().unwrap();
    let (candidate, differs) = (t.get("import-candidate"), t.get("import-candidate-differs"));

    let first = volume(1, "Metodologia", "9788576521235");
    let (url, _) = desk.review(&first);
    desk.confirm(&url);
    // The second volume has the number of the whole in common, and is another record.
    let (url, review) = desk.review(&volume(2, "África antiga", "9788576521242"));
    assert!(!review.contains(&candidate), "{review}");
    desk.confirm(&url);
    assert_eq!(stored(data.path()), 2);

    // The same volume again is found, named and linked.
    let (_, review) = desk.review(&first);
    assert!(review.contains(&candidate), "{review}");
    let name = "História geral da África v. 1 Metodologia, 2010</a>";
    assert!(review.contains(name), "{review}");
    assert!(review.contains("<a href=\"/equipe/acervo?at="));
    assert!(!review.contains(&differs));
    // A number typed in the wrong volume is told before anything is confirmed.
    let (_, review) = desk.review(&volume(3, "África do século VII ao XI", "9788576521235"));
    assert!(
        review.contains(name) && review.contains(&differs),
        "{review}"
    );
}
