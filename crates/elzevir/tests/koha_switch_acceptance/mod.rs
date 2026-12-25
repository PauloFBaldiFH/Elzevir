// SPDX-License-Identifier: GPL-3.0-or-later
//! The report before the switch from Koha, its acceptance and what the switch asks for
//! (docs/specs/migration/before-the-switch.md; task W3-01).

use elzevir_app::koha_switch_report::preview::{SwitchPreviews, SwitchStart};

use super::*;

/// What a run printed, both streams.
fn said(output: &Output) -> String {
    format!("{}{}", text(&output.stdout), text(&output.stderr))
}

fn has(text: &str, wanted: &[&str]) {
    for line in wanted {
        assert!(text.contains(line), "{line} not in\n{text}");
    }
}

/// The fields of the acceptance form on `page`, as the browser would post them.
fn form(page: &str) -> String {
    let field = |name: &str| after(page, &format!("name=\"{name}\" value=\""), '"').to_owned();
    format!(
        "csrf={}&relatorio={}&copia={}",
        field("csrf"),
        field("relatorio"),
        field("copia")
    )
}

fn accept(address: SocketAddr, cookie: &str, fields: &str) -> String {
    request(
        address,
        "POST",
        "/equipe/admin/troca-koha/aceite",
        &format!(
            "{cookie}Accept: text/html\r\nContent-Type: application/x-www-form-urlencoded\r\n"
        ),
        fields,
    )
}

fn accepted_entries(data: &Path) -> i64 {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'koha.switch_accepted'",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

struct Library {
    _dir: tempfile::TempDir,
    data: std::path::PathBuf,
    /// The dump the library reads about first.
    first: String,
    /// The same Koha dumped again: another copy.
    second: String,
    /// The second one, compressed.
    compressed: String,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path.to_str().unwrap().to_owned()
        };
        let sql = dump();
        let first = write("first.sql", sql.as_bytes());
        let later = format!("{sql}\n-- Dumped again\n");
        let second = write("second.sql", later.as_bytes());
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(later.as_bytes()).unwrap();
        let compressed = write("second.sql.gz", &gz.finish().unwrap());
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let store = open_store(&data);
        account(&store, "adm", Permission::System);
        account(&store, "cir", Permission::OperateDesk);
        studio(&store, "stu");
        store.shutdown().unwrap();
        Self {
            _dir: dir,
            data,
            first,
            second,
            compressed,
        }
    }

    fn run(&self, command: &str, more: &[&str]) -> Output {
        let mut args = vec![command, "--data-dir", self.data.to_str().unwrap()];
        args.extend(more);
        elzevir(&args)
    }

    /// The switch is refused, says `why` and writes nothing.
    fn refused(&self, dump: &str, why: &[&str]) {
        let switch = self.run("switch-from-koha", &[dump]);
        assert!(!switch.status.success(), "{}", said(&switch));
        has(&said(&switch), why);
        assert_eq!(recorded_entries(&self.data), 0);
        assert!(!self.data.join("elzevir.toml").exists());
    }
}

#[test]
fn the_switch_starts_with_the_report_about_its_copy_accepted() {
    let library = Library::new();
    library.refused(&library.first, &["report-koha-switch", "--rehearsal"]);

    let report = library.run(
        "report-koha-switch",
        &["--lang", "en", "--annex", &library.first],
    );
    assert!(report.status.success(), "{}", said(&report));
    the_report_says_what_does_not_come(&text(&report.stdout));
    library.refused(&library.first, &["was not accepted"]);
    the_texts_are_only_for_who_asks_for_them(&library);

    let (first_copy, second_copy) = the_page_accepts_the_latest_report(&library);
    assert_eq!(accepted_entries(&library.data), 1);

    // The report accepted is about the second copy; the first one is another.
    library.refused(
        &library.first,
        &[&first_copy, &second_copy, "Nothing was written"],
    );

    // The same copy, compressed, is the copy that was accepted.
    let switch = library.run("switch-from-koha", &[&library.compressed]);
    assert!(switch.status.success(), "{}", said(&switch));
    has(
        &text(&switch.stdout),
        &[&format!("report about the copy {second_copy} accepted on ")],
    );
    let store = open_store(&library.data);
    let recorded = store.latest_switch_report().unwrap().unwrap();
    assert!(
        matches!(&recorded.report.start, SwitchStart::Accepted { dump, acceptance }
            if dump.short() == second_copy && acceptance.by.as_deref() == Some("adm")),
        "{:?}",
        recorded.report.start
    );
    store.shutdown().unwrap();

    // After the switch the page opens on what was done, with the report one link away.
    let (server, address) = start(&library.data);
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/troca-koha", &adm, "");
    has(
        &page,
        &[
            "Stored without effect (",
            "It started with the report about the copy ",
            "?relatorio=antes",
        ],
    );
    let before = request(
        address,
        "GET",
        "/equipe/admin/troca-koha?relatorio=antes",
        &adm,
        "",
    );
    has(&before, &["What the switch did", " by adm."]);
    assert!(!before.contains("<form method=\"post\" action=\"/equipe/admin/troca-koha"));

    // Nothing is made or accepted about a library that already switched.
    drop(server);
    let late = library.run("report-koha-switch", &[&library.first]);
    assert!(!late.status.success());
    has(&said(&late), &["already has a catalog"]);
}

/// docs/specs/migration/koha-left-behind.md, item 22.
fn the_texts_are_only_for_who_asks_for_them(library: &Library) {
    let asked = library.run(
        "report-koha-switch",
        &["--lang", "en", "--saved-sql", &library.first],
    );
    assert!(asked.status.success(), "{}", said(&asked));
    let printed = text(&asked.stdout);
    let (report, texts) = printed
        .split_once("The saved SQL reports, with their text\n")
        .unwrap();
    assert!(!report.contains("example_column"), "{report}");
    has(
        texts,
        &[
            "\n== \"Loans of the month\" (report 2 in Koha): last run on 2026-11-30. ",
            "\nSELECT example_column FROM issues\n",
        ],
    );
    let store = open_store(&library.data);
    let recorded = store.latest_switch_preview().unwrap().unwrap();
    let recorded = serde_json::to_string(&recorded.preview).unwrap();
    assert!(!recorded.contains("example_column"), "{recorded}");
    store.shutdown().unwrap();
}

/// Items 5 to 8.
fn the_report_says_what_does_not_come(report: &str) {
    has(
        report,
        &[
            "What does not come from Koha, and what comes differently\n",
            "\nSaved SQL reports (2)\n  - \"Loans of the month\" (report 2 in Koha): last run on 2026-11-30. Ready report in Elzevir: \"Open loans\"\n  - \"Shelf check\" (report 1 in Koha): never run. To assemble in Elzevir, with: Item, Order line\n",
            "\nPreferences Koha 26.05 does not have (55)\n  - LocalPreference01: ",
            "\n  and 52 more\n",
            "\nOverdue notice rules that do not come (2)\n  - Rule 2: Not brought: its patron category has overdue notices turned off in Koha.\n",
            "Files kept inside the Koha database (1)\n  - files attached to patrons: 1\n",
            "Nothing in: To finish in Koha before the switch; ",
            "G1. Patron attributes: Resolved\n",
            "G6. News and appearance of the OPAC: Accepted. ",
            "G11. Desk speed at the library's real volume: Pending. ",
            // Only the annex names it.
            "  - LocalPreference55: ",
            "Next: start the server",
        ],
    );
    let (short, _) = report.split_once("Every line of each group").unwrap();
    assert!(!short.contains("LocalPreference04"), "{short}");
    for private in [
        "three years",
        "fictional",
        "example_column",
        "An example text",
        "example-patron.pdf",
    ] {
        assert!(!report.contains(private), "{private} in\n{report}");
    }
}

/// Items 10 to 15; the short names of the two copies.
fn the_page_accepts_the_latest_report(library: &Library) -> (String, String) {
    let copy = |page: &str| after(page, "about the copy ", ' ').to_owned();
    let (server, address) = start(&library.data);
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/troca-koha", &adm, "");
    has(
        &page,
        &[
            "Not accepted yet.",
            "<li>&#34;Shelf check&#34; (report 1 in Koha): never run. To assemble in Elzevir, with: Item, Order line</li>",
            "See all 55",
            "G11. ",
        ],
    );
    let first_copy = copy(&page);

    // Where each saved report goes, and where its text is; the ready reports only to whom
    // may open them.
    let saved = "/equipe/admin/troca-koha?grupo=relatorios-sql";
    let reports = "href=\"/equipe/relatorios/estudio/modelos#studio-ready\"";
    let list = request(address, "GET", saved, &adm, "");
    has(&list, &["Ready report in Elzevir", "--saved-sql"]);
    assert!(!list.contains(reports) && !list.contains("example_column"));
    let studio = sign_in(address, "stu");
    has(&request(address, "GET", saved, &studio, ""), &[reports]);

    // The whole list of a group, 50 lines to a page.
    let unknown = "/equipe/admin/troca-koha?grupo=preferencias-desconhecidas";
    has(
        &request(address, "GET", unknown, &adm, ""),
        &["Lines 1 to 50 of 55.", "pagina=2"],
    );
    has(
        &request(address, "GET", &format!("{unknown}&pagina=2"), &adm, ""),
        &["Lines 51 to 55 of 55."],
    );
    let past = request(address, "GET", &format!("{unknown}&pagina=9"), &adm, "");
    assert!(past.starts_with("HTTP/1.0 303 "), "{past}");

    // Without the permission nothing is accepted, nor with a forged form.
    let cir = sign_in(address, "cir");
    assert!(accept(address, &cir, &form(&page)).starts_with("HTTP/1.0 403 "));
    let forged = form(&page).replacen("csrf=", "csrf=x", 1);
    assert!(accept(address, &adm, &forged).starts_with("HTTP/1.0 403 "));
    drop(server);

    // A newer report was made while the page was open: the one read is not accepted, and
    // the newer one is shown to be read. The pt-BR report has the same groups.
    let again = library.run("report-koha-switch", &["--lang", "pt-BR", &library.second]);
    assert!(again.status.success(), "{}", said(&again));
    has(
        &text(&again.stdout),
        &[
            "O que não vem do Koha e o que vem diferente",
            "Relatórios SQL guardados (2)",
        ],
    );
    let (_server, address) = start(&library.data);
    let adm = sign_in(address, "adm");
    let latest = request(address, "GET", "/equipe/admin/troca-koha", &adm, "");
    let second_copy = copy(&latest);
    assert_ne!(first_copy, second_copy);
    let token = |fields: &str| after(fields, "csrf=", '&').to_owned();
    let stale = form(&page).replace(&token(&form(&page)), &token(&form(&latest)));
    let refused = accept(address, &adm, &stale);
    assert!(refused.starts_with("HTTP/1.0 409 "), "{refused}");
    has(
        &refused,
        &[
            &first_copy,
            &second_copy,
            "read it, then accept it",
            "Not accepted yet.",
        ],
    );
    assert_eq!(accepted_entries(&library.data), 0);

    // The second time records nothing and shows the acceptance there is.
    for _ in 0..2 {
        let done = accept(address, &adm, &form(&latest));
        assert!(done.starts_with("HTTP/1.0 303 "), "{done}");
    }
    let accepted = request(address, "GET", "/equipe/admin/troca-koha", &adm, "");
    has(
        &accepted,
        &["Accepted on ", " by adm.", "Next: stop the server"],
    );
    assert!(!accepted.contains("name=\"copia\""));
    (first_copy, second_copy)
}

/// Item 14: a report made again asks for a new acceptance, even of the same copy.
#[test]
fn a_new_report_of_the_same_copy_asks_for_a_new_acceptance() {
    use elzevir_app::koha_switch_report::preview::AcceptSwitch;
    use elzevir_app::staff::StaffId;

    let library = Library::new();
    let make = || {
        let report = library.run("report-koha-switch", &[&library.first]);
        assert!(report.status.success(), "{}", said(&report));
    };
    make();
    let store = open_store(&library.data);
    let read = store.latest_switch_preview().unwrap().unwrap();
    store
        .accept_switch(
            StaffId(1),
            AcceptSwitch {
                dump: read.preview.dump,
                report: read.entry,
            },
        )
        .unwrap();
    assert!(
        store
            .latest_switch_preview()
            .unwrap()
            .unwrap()
            .acceptance
            .is_some()
    );
    store.shutdown().unwrap();
    make();
    library.refused(&library.first, &["was not accepted"]);
}

/// Item 17.
#[test]
fn a_rehearsal_says_so() {
    let library = Library::new();
    let switch = library.run("switch-from-koha", &["--rehearsal", &library.first]);
    assert!(switch.status.success(), "{}", said(&switch));
    has(
        &text(&switch.stdout),
        &["rehearsal: the switch ran without"],
    );
    let (_server, address) = start(&library.data);
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/admin/troca-koha", &adm, "");
    has(&page, &["It was a rehearsal"]);
    assert!(!page.contains("?relatorio=antes"));
}
