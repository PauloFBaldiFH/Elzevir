// SPDX-License-Identifier: GPL-3.0-or-later
//! Reviewing every title a recipe has still to write, in Staff (ADR 0048,
//! items 1 to 3; spec `import-recipe.md`, "Reviewing everything at once").
use super::*;
use elzevir_app::import::recipe::Recipe;
use std::fmt::Write as _;

const ISBN: &str = "9780306406157";

/// A staff member before a staged set with its recipe.
struct Desk {
    address: SocketAddr,
    cookie: String,
    token: String,
    url: String,
    /// The recipe in canonical form, encoded for a form.
    recipe: String,
}

impl Desk {
    fn new(address: SocketAddr, cookie: &str, (id, recipe): (String, String)) -> Self {
        let url = format!("{IMPORT}/{id}");
        let page = request(address, "GET", &url, &format!("Cookie: {cookie}\r\n"), "");
        let canonical = Recipe::parse(recipe.as_bytes())
            .unwrap()
            .canonical()
            .unwrap();
        Self {
            address,
            cookie: cookie.to_owned(),
            token: csrf(&page).to_owned(),
            url,
            recipe: elzevir_web_templates::url_encode(&String::from_utf8(canonical).unwrap()),
        }
    }

    fn post(&self, route: &str, extra: &str) -> String {
        let (token, recipe) = (&self.token, &self.recipe);
        form(
            self.address,
            &format!("{}/receita/{route}", self.url),
            &self.cookie,
            &format!("csrf={token}&revision=1&recipe={recipe}{extra}"),
        )
    }

    fn page(&self) -> String {
        format!("{}/receita/conferencia", self.url)
    }

    /// The review's page, read again while it goes on, as the browser does.
    fn read(&self, query: &str) -> String {
        let deadline = Instant::now() + Duration::from_mins(1);
        loop {
            let page = request(
                self.address,
                "GET",
                &format!("{}{query}", self.page()),
                &format!("Cookie: {}\r\n", self.cookie),
                "",
            );
            if !page.contains("hx-trigger") {
                return page;
            }
            assert!(Instant::now() < deadline, "the review does not end");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Reviews everything and reads what it found.
    fn review(&self, extra: &str) -> String {
        let answer = self.post("conferir", extra);
        assert_status(&answer, 303);
        assert_eq!(header(&answer, "location"), self.page());
        self.read("")
    }
}

#[test]
fn staff_review_every_title_left_before_writing_one() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let source = writable_source(dir.path()).unwrap();
    let (_server, address) = start(dir.path());
    let desk = Desk::new(address, &sign_in(address, "bia"), source);
    let t = elzevir_web_templates::I18n::english().unwrap();

    // The recipe offers it beside the page by page writing.
    let rehearsal = form(
        address,
        &format!("{}/receita", desk.url),
        &desk.cookie,
        &format!("csrf={}&revision=1&recipe={}", desk.token, desk.recipe),
    );
    assert!(rehearsal.contains(&format!("formaction=\"{}/receita/conferir\"", desk.url)));

    // Who may not see the source set neither starts nor reads a review.
    let ana = sign_in(address, "ana");
    let home = request(address, "GET", IMPORT, &format!("Cookie: {ana}\r\n"), "");
    let start = format!("{}/receita/conferir", desk.url);
    let fields = format!("csrf={}&revision=1&recipe={}", csrf(&home), desk.recipe);
    assert_status(&form(address, &start, &ana, &fields), 403);
    let cookie = format!("Cookie: {ana}\r\n");
    assert_status(&request(address, "GET", &desk.page(), &cookie, ""), 403);
    let stale = format!("csrf=stale&revision=1&recipe={}", desk.recipe);
    assert_status(&form(address, &start, &desk.cookie, &stale), 403);
    // It confirms nothing, so it takes no stamp.
    assert_status(&desk.post("conferir", "&approval=0000"), 422);

    // With none asked, its page leads to the set.
    let nothing = desk.read("");
    assert_status(&nothing, 303);
    assert_eq!(header(&nothing, "location"), desk.url);

    let review = desk.review("");
    assert_status(&review, 200);
    assert_eq!(header(&review, "cache-control"), "no-store");
    assert!(review.contains(&t.get("import-recipe-whole-title")));
    assert!(review.contains(&t.get("import-recipe-whole-ready")));
    assert!(review.contains(&t.get("import-recipe-whole-nothing-written")));
    assert!(review.contains("Dom Casmurro") && review.contains("Iracema"));
    assert!(review.contains("<th scope=\"row\">id</th><td>2</td>"));
    assert_eq!(recipe_imports(dir.path()), (Vec::new(), 0));

    // Once a page is written, the review no longer says what is left.
    let page = desk.post("gravar", "");
    let stamp = approval(&page).unwrap();
    let written = desk.post("gravar", &format!("&approval={stamp}"));
    assert!(written.contains(&t.get("import-recipe-written")));
    assert!(desk.read("").contains(&t.get("import-recipe-whole-stale")));
}

#[test]
fn staff_page_through_the_titles_that_cannot_be_written() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    // Two records with the same ISBN make each title that has it ambiguous.
    let twice = format!("id,titulo,isbn\n1,Iracema,{ISBN}\n2,Ubirajara,{ISBN}\n");
    let twice = writable_rows(dir.path(), &twice).unwrap();
    let mut many = "id,titulo,isbn\n".to_owned();
    for id in 101..=250 {
        writeln!(many, "{id},Obra {id},{ISBN}").unwrap();
    }
    let many = writable_rows(dir.path(), &many).unwrap();
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let first = Desk::new(address, &bia, twice);
    let page = first.post("gravar", "&create=on");
    let stamp = approval(&page).unwrap();
    assert_status(
        &first.post("gravar", &format!("&create=on&approval={stamp}")),
        200,
    );

    let desk = Desk::new(address, &bia, many);
    let t = elzevir_web_templates::I18n::english().unwrap();
    let review = desk.review("");
    let refused = t.get_numbers("import-recipe-whole-refused", &[("count", 150)]);
    assert!(review.contains(&refused), "{review}");
    assert!(!review.contains(&t.get("import-recipe-whole-ready")));
    // With a refused title there is nothing to confirm.
    assert!(approval(&review).is_none());
    let row = |number: u32| format!("<tr><th scope=\"row\">{number}</th>");
    assert!(review.contains(&row(2)) && review.contains(&row(101)));
    assert!(!review.contains(&row(102)));
    assert!(review.contains("positions 1 to 100, in the order of the source file."));
    assert!(review.contains("<h1 tabindex=\"-1\" autofocus>"));
    assert!(review.contains("?pagina=2\" rel=\"next\""));
    let rest = desk.read("?pagina=2");
    assert!(rest.contains(&row(102)) && rest.contains(&row(151)));
    assert!(!rest.contains(&row(101)));
    assert!(rest.contains("?pagina=1\" rel=\"prev\"") && !rest.contains("rel=\"next\""));

    // Another matching is another review, in place of the first.
    let review = desk.review("&match=none");
    assert!(review.contains(&t.get("import-recipe-whole-ready")));
}

/// The canonical recipe a review page sends back.
fn canonical_on(page: &str) -> String {
    let (_, rest) = page.split_once("name=\"recipe\" value=\"").unwrap();
    let (value, _) = rest.split_once('"').unwrap();
    value.replace("&#34;", "\"").replace("&#38;", "&")
}

#[test]
fn staff_leave_out_the_rows_without_a_title_and_import_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let mut rows = "id,titulo,isbn\n1,Iracema,\n2,,\n3,<br /><b>Warning</b>,\n".to_owned();
    for id in 4..=103 {
        writeln!(rows, "{id},,").unwrap();
    }
    rows.push_str("104,Senhora,\n");
    let source = writable_rows(dir.path(), &rows).unwrap();
    let (_server, address) = start(dir.path());
    let mut desk = Desk::new(address, &sign_in(address, "bia"), source);
    let t = elzevir_web_templates::I18n::english().unwrap();

    // Nothing is chosen for the person: the rows stop the import.
    let rehearse = |desk: &Desk, extra: &str| {
        let (token, recipe) = (&desk.token, &desk.recipe);
        form(
            address,
            &format!("{}/receita", desk.url),
            &desk.cookie,
            &format!("csrf={token}&revision=1&recipe={recipe}{extra}"),
        )
    };
    let stopped = rehearse(&desk, "");
    assert!(stopped.contains(&t.get("import-recipe-blocked")));
    let count = |key: &str, rows: u32| format!("<dt>{}</dt><dd>{rows}</dd>", t.get(key));
    assert!(stopped.contains(&count("import-recipe-untitled-blank", 101)));
    assert!(stopped.contains(&count("import-recipe-untitled-refused", 1)));
    assert!(stopped.contains(&count("import-recipe-untitled-first", 3)));
    assert!(!stopped.contains("value=\"leave_out\" selected"));
    assert_status(&rehearse(&desk, "&untitled=other"), 422);

    let ready = rehearse(&desk, "&untitled=leave_out");
    assert!(ready.contains(&t.get("import-recipe-offerable")));
    assert!(ready.contains("value=\"leave_out\" selected"));
    assert!(ready.contains(&count("import-recipe-left-out", 102)));
    desk.recipe = elzevir_web_templates::url_encode(&canonical_on(&ready));
    // The choice can be taken back.
    let back = rehearse(&desk, "&untitled=stop");
    assert!(back.contains(&t.get("import-recipe-blocked")));

    let listed = |row: u32, key: &str| {
        format!(
            "<tr><th scope=\"row\">{row}</th><td>{}</td></tr>",
            t.get(key)
        )
    };
    let blank = |row: u32| listed(row, "import-recipe-untitled-blank");
    let refused = listed(4, "import-recipe-untitled-refused");
    let page = desk.post("gravar", "");
    assert!(page.contains(&blank(3)) && page.contains(&refused) && page.contains(&blank(104)));

    let review = desk.review("");
    assert!(review.contains(&t.get("import-recipe-whole-ready")));
    assert!(review.contains(&blank(3)) && review.contains(&refused));
    assert!(review.contains(&blank(102)) && !review.contains(&blank(103)));
    let rest = desk.read("?pagina=2");
    assert!(rest.contains(&blank(103)) && rest.contains(&blank(104)));
    assert!(!rest.contains(&blank(102)));

    let stamp = approval(&review).unwrap();
    assert_status(&desk.post("confirmar", &format!("&approval={stamp}")), 303);
    let done = desk.read("");
    assert!(done.contains(&t.get("import-recipe-whole-done")));
    let left = t.get_numbers("import-recipe-untitled-done", &[("count", 102)]);
    assert!(done.contains(&left) && done.contains(&blank(3)) && done.contains(&refused));
    assert!(desk.read("?pagina=2").contains(&blank(104)));
    assert_eq!(records_in(dir.path()), 2);
}

/// How many records the catalog has.
fn records_in(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn one_press_writes_every_title_reviewed() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let source = writable_source(dir.path()).unwrap();
    let (_server, address) = start(dir.path());
    let desk = Desk::new(address, &sign_in(address, "bia"), source);
    let t = elzevir_web_templates::I18n::english().unwrap();

    let review = desk.review("");
    let button = t.get_numbers("import-recipe-whole-confirm", &[("count", 2)]);
    assert!(review.contains(&button), "{review}");
    let stamp = approval(&review).unwrap().to_owned();

    // Without the stamp, with another one, or without the permission,
    // nothing is written.
    assert_status(&desk.post("confirmar", ""), 422);
    assert_status(&desk.post("confirmar", "&approval=0000"), 303);
    assert_status(&desk.read(""), 409);
    let ana = sign_in(address, "ana");
    let home = request(address, "GET", IMPORT, &format!("Cookie: {ana}\r\n"), "");
    let token = csrf(&home);
    let fields = format!(
        "csrf={token}&revision=1&recipe={}&approval={stamp}",
        desk.recipe
    );
    let route = format!("{}/receita/confirmar", desk.url);
    assert_status(&form(address, &route, &ana, &fields), 403);
    let stop = format!("{}/receita/parar", desk.url);
    assert_status(&form(address, &stop, &ana, &format!("csrf={token}")), 403);
    assert_eq!(recipe_imports(dir.path()), (Vec::new(), 0));

    let answer = desk.post("confirmar", &format!("&approval={stamp}"));
    assert_status(&answer, 303);
    let done = desk.read("");
    assert!(done.contains(&t.get("import-recipe-whole-done")), "{done}");
    assert!(done.contains("href=\"/equipe/acervo/importacoes/"));
    assert!(approval(&done).is_none());
    assert_eq!(recipe_imports(dir.path()), (vec![Some(2)], 2));
}

const TITLES: i64 = 3_000;

/// A set of [`TITLES`] titles.
fn many_titles(data: &Path) -> (String, String) {
    let mut rows = "id,titulo,isbn\n".to_owned();
    for id in 1..=TITLES {
        writeln!(rows, "{id},Obra {id},").unwrap();
    }
    writable_rows(data, &rows).unwrap()
}

impl Desk {
    /// Confirms with `approval` and stops from another tab as soon as there is something to
    /// stop; the page that says so, and how many titles were written.
    fn stop_midway(&self, data: &Path, approval: &str) -> (String, i64) {
        let stopped = std::thread::scope(|scope| {
            let writing = scope.spawn(|| self.post("confirmar", approval));
            while records_in(data) == 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            let route = format!("{}/receita/parar", self.url);
            let fields = format!("csrf={}", self.token);
            assert_status(&form(self.address, &route, &self.cookie, &fields), 303);
            assert_status(&writing.join().unwrap(), 303);
            self.read("")
        });
        let written = records_in(data);
        assert!(written < TITLES, "{written}");
        (stopped, written)
    }
}

/// An import that the end of the server left midway says how far it went and leads to its
/// going on, from the list of the batches, from the set and from its own page (item 8a).
#[test]
fn an_import_the_server_left_midway_shows_where_it_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let source = many_titles(dir.path());
    let t = elzevir_web_templates::I18n::english().unwrap();
    let (server, address) = start(dir.path());
    let desk = Desk::new(address, &sign_in(address, "bia"), source.clone());
    let review = desk.review("");
    let approval = format!("&approval={}", approval(&review).unwrap());
    let (_, written) = desk.stop_midway(dir.path(), &approval);
    assert_eq!(written % 64, 0);
    drop(server);
    // The process that ends by itself leaves the confirmation as it was after a part.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE recipe_confirmations SET state = 'writing'", [])
        .unwrap();

    let (_server, address) = start(dir.path());
    let desk = Desk::new(address, &sign_in(address, "bia"), source);
    let far = t.get_numbers(
        "past-import-written-of",
        &[
            ("done", written.unsigned_abs()),
            ("of", TITLES.unsigned_abs()),
        ],
    );
    let link = format!("href=\"{}\"", desk.page());
    let get = |path: &str, cookie: &str| {
        let page = request(address, "GET", path, &format!("Cookie: {cookie}\r\n"), "");
        assert_status(&page, 200);
        page
    };
    let import = "/equipe/acervo/importacoes/1";
    for path in [IMPORT, &desk.url, import] {
        let page = get(path, &desk.cookie);
        assert!(
            page.contains(&far) && page.contains(&link),
            "{path}: {page}"
        );
    }
    assert!(!get(IMPORT, &desk.cookie).contains(&t.get("import-review")));
    // Another person sees how far it went, and that it is not theirs to go on with.
    let other = get(import, &sign_in(address, "ana"));
    assert!(other.contains(&far) && !other.contains(&link), "{other}");
    assert!(other.contains(&t.get("past-import-go-on-other")));

    assert!(desk.read("").contains(&t.get("import-recipe-whole-go-on")));
    assert_status(&desk.post("confirmar", &approval), 303);
    assert!(desk.read("").contains(&t.get("import-recipe-whole-done")));
    assert_eq!(records_in(dir.path()), TITLES);
    for path in [IMPORT, &desk.url, import] {
        assert!(!get(path, &desk.cookie).contains(&link), "{path}");
    }
}

#[test]
fn staff_stop_the_writing_and_go_on() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let source = many_titles(dir.path());
    let (_server, address) = start(dir.path());
    let desk = Desk::new(address, &sign_in(address, "bia"), source);
    let t = elzevir_web_templates::I18n::english().unwrap();
    let review = desk.review("");
    let approval = format!("&approval={}", approval(&review).unwrap());
    let (stopped, written) = desk.stop_midway(dir.path(), &approval);
    assert_eq!(written % 64, 0);
    let asked = t.get_numbers(
        "import-recipe-whole-asked",
        &[
            ("done", written.unsigned_abs()),
            ("of", TITLES.unsigned_abs()),
        ],
    );
    assert!(stopped.contains(&asked), "{stopped}");
    assert!(stopped.contains(&t.get("import-recipe-whole-go-on")));

    assert_status(&desk.post("confirmar", &approval), 303);
    let done = desk.read("");
    assert!(done.contains(&t.get("import-recipe-whole-done")), "{done}");
    assert_eq!(records_in(dir.path()), TITLES);
}

/// The first parts go past rows that are left out, so how far the import is counts more rows than
/// it wrote, and going on starts after all of them.
#[test]
fn an_import_goes_on_past_the_rows_it_left_out() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let mut rows = "id,titulo,isbn\n".to_owned();
    for id in 1..=900_u32 {
        writeln!(rows, "{id},Obra {id},\nsem-{id},,").unwrap();
    }
    let (id, recipe) = writable_rows(dir.path(), &rows).unwrap();
    let mut recipe: serde_json::Value = serde_json::from_str(&recipe).unwrap();
    recipe["mapping"]["untitled"] = serde_json::json!("leave_out");
    let (_server, address) = start(dir.path());
    let desk = Desk::new(address, &sign_in(address, "bia"), (id, recipe.to_string()));
    let t = elzevir_web_templates::I18n::english().unwrap();
    let review = desk.review("");
    let approval = format!("&approval={}", approval(&review).unwrap());
    let (stopped, written) = desk.stop_midway(dir.path(), &approval);
    assert!(written < 900);
    let asked = t.get_numbers(
        "import-recipe-whole-asked",
        &[("done", 2 * written.unsigned_abs()), ("of", 1_800)],
    );
    assert!(stopped.contains(&asked), "{stopped}");

    assert_status(&desk.post("confirmar", &approval), 303);
    let done = desk.read("");
    assert!(done.contains(&t.get("import-recipe-whole-done")), "{done}");
    assert_eq!(records_in(dir.path()), 900);
}
