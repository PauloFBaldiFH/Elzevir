// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-16 part 1 through the running server: a list of Items beside the numbers the profiles
//! give them, by result and as a file. Nothing is written.
use super::trial::books;
use super::*;

const AUDIT: &str = "/equipe/acervo/exemplares/lote/conferencia";

/// The books of the trial, with copies of the first whose numbers were written by hand, and
/// one of the last that repeats a number of the first.
pub(super) fn shelf(data: &Path) {
    books(data);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for (title, barcode, number) in [
        ("Tratado", "B4", Some("340 ASS")),
        ("Tratado", "B5", Some("340.1 ASS")),
        ("Tratado", "B6", Some("340/ass")),
        ("Tratado", "B7", Some("340 ASS 1998")),
        ("Tratado", "B8", Some("Reference")),
        ("Tratado", "B9", None),
        ("Sem classe", "B10", Some("340 ASS")),
    ] {
        db.execute(
            "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode,
                 call_number)
             SELECT id, 1, 1, 1, ?2, ?3 FROM instances WHERE title = ?1",
            rusqlite::params![title, barcode, number],
        )
        .unwrap();
    }
    db.execute(
        "UPDATE items SET call_number = '869.3 ASS' WHERE barcode = 'B2'",
        [],
    )
    .unwrap();
}

/// The cells of the row of `barcode`, without their tags.
pub(super) fn row(page: &str, barcode: &str) -> String {
    let cell = format!("<span class=\"currency-code\">{barcode}</span></th>");
    let after = page.split_once(&cell).unwrap().1;
    let row = after.split_once("</tr>").unwrap().0;
    let mut text = String::new();
    let mut inside = false;
    for c in row.chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                text.push(' ');
            }
            _ if !inside => text.push(c),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The value of the box of an Item, as the page writes it.
pub(super) fn pick(page: &str, barcode: &str) -> String {
    let label = format!("\" aria-label=\"Pick {barcode}\"");
    let before = page.split_once(&label).unwrap().0;
    before.rsplit_once("value=\"").unwrap().1.to_owned()
}

/// The chief's session, its token and the server's address.
pub(super) struct Desk {
    pub(super) address: SocketAddr,
    pub(super) chief: String,
    pub(super) token: String,
}

impl Desk {
    pub(super) fn open(address: SocketAddr) -> Self {
        let chief = sign_in(address, "chief");
        let token = csrf(&request(address, "GET", PAGE, &chief, ""));
        Self {
            address,
            chief,
            token,
        }
    }

    /// The answer for every book of the shelf and a barcode no Item has.
    pub(super) fn ask(&self, more: &[(&str, &str)]) -> String {
        let list = "B1 B2 B3 B4 B5 B6 B7 B8 B9 B10 NONE";
        let mut fields = vec![
            ("csrf", self.token.as_str()),
            ("kind", "barcodes"),
            ("list", list),
        ];
        fields.extend(more);
        post(self.address, &self.chief, AUDIT, &fields)
    }

    /// `Main`, which every Item takes, and `Free`, which lets books share a number.
    pub(super) fn create_profiles(&self) {
        for (version, name, scope, shelf) in
            [("1", "Main", "*", "library"), ("2", "Free", "", "off")]
        {
            let fields = [
                ("csrf", self.token.as_str()),
                ("row_version", version),
                ("name", name),
                ("action", "create"),
                ("scope", scope),
                ("scheme", "ddc"),
                ("method", "letters"),
                ("mark", "none"),
                ("shelf", shelf),
                ("edition", "never"),
                ("copy", "never"),
                ("layout", "{class};{notation}"),
                ("separator", " "),
            ];
            let to = "/equipe/admin/catalogo/chamada";
            assert_status(&post(self.address, &self.chief, to, &fields), 303);
        }
    }
}

/// The audited commands of the staff and the call number of every Item. The tasks the server
/// runs by itself after it starts are audited with no actor, so they do not count.
pub(super) fn written(data: &Path) -> (i64, String) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT (SELECT count(*) FROM audit_log
                  WHERE actor IS NOT NULL AND kind NOT LIKE 'staff%'),
                (SELECT group_concat(coalesce(call_number, '-'), '|') FROM items)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

#[test]
fn a_list_is_compared_with_its_profiles_and_nothing_changes() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);

    // Without a profile, nothing is judged but what is missing.
    let bare = desk.ask(&[]);
    assert_status(&bare, 200);
    assert!(bare.contains("All items: 10"), "{bare}");
    assert!(bare.contains("Not compared: 8"), "{bare}");
    assert!(row(&bare, "B4").contains("No profile covers this item."));

    desk.create_profiles();
    let before = written(data.path());
    let page = desk.ask(&[]);
    assert_status(&page, 200);
    for (barcode, told) in [
        (
            "B1",
            "Tratado Centro 340 OLD 340 ASS Main Same classification, another ending",
        ),
        (
            "B2",
            "Duas classes Centro 869.3 ASS 869.3 ASS Main Same number",
        ),
        ("B3", "No call number"),
        (
            "B4",
            "340 ASS 340 ASS Main Same number Other books with this number: 1.",
        ),
        ("B5", "340.1 ASS 340 ASS Main Another classification"),
        (
            "B6",
            "340/ass 340 ASS Main Same number, written differently",
        ),
        (
            "B7",
            "340 ASS 1998 340 ASS Main The number of the profile with more after it",
        ),
        ("B8", "Reference 340 ASS Main No classification to read"),
        ("B9", "Tratado Centro 340 ASS Main No call number"),
        ("B10", "Sem classe Centro 340 ASS Main Not compared"),
    ] {
        let read = row(&page, barcode);
        assert!(read.contains(told), "{barcode}: {read}");
    }
    assert!(row(&page, "B10").contains("lacks the selected classification"));
    assert!(page.contains("<code>NONE</code>"), "{page}");
    assert!(page.contains("No call number: 2"), "{page}");
    assert!(page.contains("Mark of the profiles and author tables used:"));

    // One result at a time, on the page and in the file.
    let shared = desk.ask(&[("show", "shared")]);
    assert_eq!(shared.matches("<tr>").count(), 3, "{shared}");
    let file = desk.ask(&[("show", "shared"), ("format", "csv")]);
    assert_status(&file, 200);
    assert!(file.contains("filename=\"call-numbers.csv\""), "{file}");
    let (_, rows) = file.split_once("\r\n\r\n").unwrap();
    assert_eq!(rows.lines().count(), 3, "{rows}");

    // A profile that lets books share a number says nothing of it.
    let free = desk.ask(&[("profile", "Free")]);
    assert!(row(&free, "B4").ends_with("Free Same number"), "{free}");
    assert_eq!(written(data.path()), before);
}

#[test]
fn the_comparison_is_offered_with_a_list_and_refused_without_one_or_the_permission() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    let ask = |session: &str, token: &str, list: &str| {
        let fields = [("csrf", token), ("kind", "barcodes"), ("list", list)];
        post(address, session, AUDIT, &fields)
    };
    let empty = ask(&desk.chief, &desk.token, " ");
    assert_status(&empty, 422);
    assert!(empty.contains("role=\"alert\""), "{empty}");
    assert_status(&ask(&desk.chief, "wrong", "B1"), 403);
    let editor = sign_in(address, "editor");
    assert_status(&ask(&editor, &desk.token, "B1"), 403);

    let batch = "/equipe/acervo/exemplares/lote";
    let empty = request(address, "GET", batch, &desk.chief, "");
    assert!(!empty.contains(AUDIT), "{empty}");
    let part = |name: &str, value: &str| {
        format!("--x\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
    };
    let body = part("csrf", &desk.token) + &part("list", "B1 B4") + "--x--\r\n";
    let headers = format!(
        "{}Content-Type: multipart/form-data; boundary=x\r\n",
        desk.chief
    );
    let read = request(
        address,
        "POST",
        &format!("{batch}/leitura"),
        &headers,
        &body,
    );
    assert_status(&read, 200);
    assert!(read.contains(&format!("action=\"{AUDIT}\"")), "{read}");
}

#[test]
fn a_number_the_library_keeps_is_marked_on_the_list_and_in_the_history() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    let numbers = written(data.path()).1;
    let page = desk.ask(&[]);
    let [hand, bare] = ["B7", "B9"].map(|barcode| pick(&page, barcode));
    assert!(hand.ends_with(" 340 ASS 1998"), "{hand}");

    let none = desk.ask(&[("mark", "keep"), ("item", &bare)]);
    assert!(none.contains("Pick at least one item with a call number."));
    let marked = desk.ask(&[("mark", "keep"), ("item", &hand), ("item", &bare)]);
    assert_status(&marked, 200);
    assert!(marked.contains("Numbers kept from now on: 1."), "{marked}");
    assert!(marked.contains("Without a call number to keep: 1."));
    assert!(marked.contains("Kept by the library: 1"), "{marked}");
    let told = row(&marked, "B7");
    assert!(
        told.contains("340 ASS 1998 340 ASS Main Kept by the library"),
        "{told}"
    );
    let again = desk.ask(&[("mark", "keep"), ("item", &hand)]);
    assert!(again.contains("Already so: 1."), "{again}");

    // The page was open while somebody changed the number.
    let stale = hand.replace("1998", "1999");
    let left = desk.ask(&[("mark", "release"), ("item", &stale)]);
    assert!(left.contains("and left alone: 1."), "{left}");
    let freed = desk.ask(&[("mark", "release"), ("item", &hand)]);
    assert!(freed.contains("Numbers no longer kept: 1."), "{freed}");
    assert!(!freed.contains("Kept by the library: "), "{freed}");
    assert_eq!(written(data.path()).1, numbers, "no number changed");

    let id = hand.split_once(' ').unwrap().0;
    let trail = format!("/equipe/circulacao/exemplar/{id}/historico");
    let trail = request(address, "GET", &trail, &desk.chief, "");
    assert_status(&trail, 200);
    assert!(
        trail.contains("Marked the call number as chosen by the library"),
        "{trail}"
    );
    assert!(
        trail.contains("Took away the mark of a call number"),
        "{trail}"
    );

    // Items picked in the reading of a whole collection open as a list.
    let fields = [
        ("csrf", desk.token.as_str()),
        ("item", &hand),
        ("item", &bare),
    ];
    let opened = post(address, &desk.chief, AUDIT, &fields);
    assert!(opened.contains("All items: 2"), "{opened}");
    let refused = [("csrf", "wrong"), ("mark", "keep"), ("item", hand.as_str())];
    assert_status(&post(address, &desk.chief, AUDIT, &refused), 403);
}

/// Asked once for the many books that have it, the number of each still says how many others.
#[test]
fn a_number_of_many_books_says_how_many_others_have_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Centro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 30)
             INSERT INTO works (id, title) SELECT i, printf('Conto %02d', i) FROM n;
         INSERT INTO instances (id, work_id, title) SELECT id, id, title FROM works;
         INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode,
             call_number, withdrawn)
             SELECT id, 1, 1, 1, 'F' || id, 'F', id = 30 FROM instances ORDER BY id;",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    let list: Vec<String> = (1..=30).map(|book| format!("F{book}")).collect();
    let list = list.join(" ");
    let fields = [
        ("csrf", desk.token.as_str()),
        ("kind", "barcodes"),
        ("list", list.as_str()),
    ];
    let page = post(address, &desk.chief, AUDIT, &fields);
    assert_status(&page, 200);
    for book in 1..=30 {
        // The withdrawn one is not on the shelf, so the others are all the 29 that are.
        let others = if book == 30 { 29 } else { 28 };
        let told = row(&page, &format!("F{book}"));
        let expected = format!("Other books with this number: {others}.");
        assert!(told.contains(&expected), "{book}: {told}");
        let itself = format!("{expected} For example, “Conto {book:02}”");
        assert!(!told.contains(&itself), "{book}: {told}");
    }
}
