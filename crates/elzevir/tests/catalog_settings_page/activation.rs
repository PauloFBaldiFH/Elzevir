// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-04d through the running server: an author table section is published only from a
//! comparison held in the administrator's session, once, and only while the section and
//! its profiles are what was reviewed; rollback names what the administrator saw.
//! Saved Items keep their call numbers throughout.
use super::*;
use serde_json::Value;

const REVIEW: &str = "/equipe/admin/catalogo/tabela/revisao";
const PUBLISH: &str = "/equipe/admin/catalogo/tabela/publicar";
const ROLLBACK: &str = "/equipe/admin/catalogo/tabela/reverter";

/// Synthetic rows for every initial, so the default record heading matches.
fn rows(first: u32) -> String {
    ('a'..='z')
        .zip(first..)
        .fold(String::new(), |mut text, (letter, number)| {
            writeln!(text, "{letter}a {number}").unwrap();
            text
        })
}

fn saved_call_numbers(data: &Path) -> Vec<(i64, Option<String>)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare("SELECT id, call_number FROM items ORDER BY id")
        .unwrap();
    statement
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The latest event of `section`: (revision, selected version), if managed.
fn selected(data: &Path, section: &str) -> Option<(i64, i64)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT revision, version FROM author_table_events WHERE section = ?1
         ORDER BY revision DESC LIMIT 1",
        [section],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .ok()
}

/// One signed-in session on the running server.
struct Admin {
    address: SocketAddr,
    session: String,
    token: String,
}

impl Admin {
    fn sign_in(address: SocketAddr, login: &str) -> Self {
        let session = sign_in(address, login);
        let page = request(address, "GET", PAGE, &session, "");
        let token = if page.contains("name=\"csrf\"") {
            csrf(&page)
        } else {
            String::new()
        };
        Self {
            address,
            session,
            token,
        }
    }

    fn send(&self, path: &str, csrf: &str, body: &str) -> String {
        let headers = format!(
            "{}X-CSRF-Token: {csrf}\r\nContent-Type: application/octet-stream\r\n",
            self.session
        );
        request(self.address, "POST", path, &headers, body)
    }

    fn review(&self, section: &str, body: &str) -> String {
        let path =
            format!("{REVIEW}?encoding=utf8&section={section}&source=Synthetic%20list&edition=2");
        self.send(&path, &self.token, body)
    }

    /// The token and the profile impact fingerprint of a successful comparison.
    fn reviewed(&self, section: &str, body: &str) -> (String, String) {
        let answer = self.review(section, body);
        assert_status(&answer, 200);
        let json = parsed(&answer);
        let token = json.pointer("/token").unwrap().as_str().unwrap().to_owned();
        let impact = json
            .pointer("/report/impact/sha256")
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned();
        (token, impact)
    }

    fn publish(&self, token: &str, body: &str) -> String {
        self.send(&format!("{PUBLISH}?token={token}"), &self.token, body)
    }

    fn roll_back(&self, section: &str, expected: i64, version: i64, impact: &str) -> String {
        let path = format!(
            "{ROLLBACK}?section={section}&expected={expected}&version={version}&impact={impact}"
        );
        self.send(&path, &self.token, "")
    }
}

fn parsed(response: &str) -> Value {
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    serde_json::from_str(body).unwrap()
}

/// The refusal code of a JSON refusal, after checking the status.
fn refusal(response: &str, status: u16) -> String {
    assert_status(response, status);
    let json = parsed(response);
    assert!(
        json.pointer("/message")
            .and_then(Value::as_str)
            .is_some_and(|m| m.starts_with("Nothing")),
        "{json}"
    );
    json.pointer("/refusal")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

fn server(data: &Path) -> (Server, SocketAddr) {
    std::fs::write(
        data.join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    std::fs::write(
        data.join("authors.txt"),
        format!("{}@table kids\n{}", rows(100), rows(200)),
    )
    .unwrap();
    start(data)
}

#[test]
fn publication_needs_the_held_comparison_once_and_rollback_what_was_seen() {
    let data = tempfile::tempdir().unwrap();
    catalog(data.path());
    let saved = saved_call_numbers(data.path());
    let (_server, address) = server(data.path());
    let admin = Admin::sign_in(address, "admin");
    let other = Admin::sign_in(address, "chief");
    let editor = Admin::sign_in(address, "editor");
    let new = rows(300);

    // Without the CSRF header, or without administration, nothing is compared.
    let path = format!("{REVIEW}?encoding=utf8&section=kids&source=S&edition=1");
    assert_status(&admin.send(&path, "", &new), 403);
    assert_status(&editor.send(&path, &editor.token, &new), 403);

    // The comparison does not write; provenance and destination are required.
    let (token, impact) = admin.reviewed("kids", &new);
    assert_eq!(selected(data.path(), "kids"), None);
    let blank = admin.send(
        &format!("{REVIEW}?encoding=utf8&section=kids&source=%20&edition=1"),
        &admin.token,
        &new,
    );
    assert_eq!(refusal(&blank, 422), "invalid");
    // Rows that cannot be read are explained by the comparison report, not a code alone.
    let unread = admin.review("kids", "no number here\n");
    assert_status(&unread, 422);
    assert!(parsed(&unread).pointer("/issues/0").is_some(), "{unread}");

    // A token from another session, or this session's token with another session's
    // CSRF header, publishes nothing; neither uses up the comparison.
    assert_eq!(refusal(&other.publish(&token, &new), 409), "expired");
    let swapped = admin.send(&format!("{PUBLISH}?token={token}"), &other.token, &new);
    assert_status(&swapped, 403);
    assert_eq!(selected(data.path(), "kids"), None);

    // The comparison held above was replaced by the newer one: only the latest counts.
    let (stale_token, _) = admin.reviewed("kids", &new);
    assert_eq!(refusal(&admin.publish(&token, &new), 409), "expired");
    // Other bytes than the ones reviewed are refused, and the comparison is used up.
    assert_eq!(
        refusal(&admin.publish(&stale_token, &rows(301)), 409),
        "stale"
    );
    assert_eq!(refusal(&admin.publish(&stale_token, &new), 409), "expired");
    assert_eq!(selected(data.path(), "kids"), None);

    // Two administrators compare the same section; the first to publish wins and the
    // other comparison is refused as out of date, not applied over it.
    let (first, _) = admin.reviewed("kids", &new);
    let (second, _) = other.reviewed("kids", &rows(400));
    let published = admin.publish(&first, &new);
    assert_status(&published, 200);
    assert_eq!(
        parsed(&published).pointer("/revision"),
        Some(&Value::from(1))
    );
    assert_eq!(refusal(&admin.publish(&first, &new), 409), "expired");
    assert_eq!(refusal(&other.publish(&second, &rows(400)), 409), "stale");
    assert_eq!(selected(data.path(), "kids"), Some((1, 1)));

    // Rollback must name the revision and the profiles the administrator saw.
    let forged = "0".repeat(64);
    assert_eq!(
        refusal(&admin.roll_back("kids", 1, 0, &forged), 409),
        "stale"
    );
    assert_eq!(
        refusal(&admin.roll_back("kids", 0, 0, &impact), 409),
        "stale"
    );
    assert_eq!(
        refusal(&admin.roll_back("kids", 1, 1, &impact), 422),
        "target"
    );
    assert_status(&editor.roll_back("kids", 1, 0, &impact), 403);
    let unsigned = admin.send(
        &format!("{ROLLBACK}?section=kids&expected=1&version=0&impact={impact}"),
        "",
        "",
    );
    assert_status(&unsigned, 403);
    assert_eq!(selected(data.path(), "kids"), Some((1, 1)));
    let rolled = admin.roll_back("kids", 1, 0, &impact);
    assert_status(&rolled, 200);
    assert_eq!(parsed(&rolled).pointer("/revision"), Some(&Value::from(2)));
    // Replaying the same rollback is out of date.
    assert_eq!(
        refusal(&admin.roll_back("kids", 1, 0, &impact), 409),
        "stale"
    );
    assert_eq!(selected(data.path(), "kids"), Some((2, 0)));

    let history = request(
        address,
        "GET",
        &format!("{PAGE}/historico"),
        &admin.session,
        "",
    );
    assert_status(&history, 200);
    for line in [
        "Author table section published",
        "Author table section rolled back to an earlier version",
    ] {
        assert!(history.contains(line), "{line}");
    }
    assert_eq!(saved_call_numbers(data.path()), saved);
}

#[test]
fn a_damaged_selection_must_be_rolled_back_before_publishing_over_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = server(data.path());
    let admin = Admin::sign_in(address, "admin");
    let (token, impact) = admin.reviewed("junior", &rows(400));
    assert_status(&admin.publish(&token, &rows(400)), 200);
    // The declared system is recorded with the version; an unknown one is refused.
    let declared = |system: &str| {
        let path =
            format!("{REVIEW}?encoding=utf8&section=junior&source=S&edition=1&system={system}");
        admin.send(&path, &admin.token, &rows(500))
    };
    assert_eq!(refusal(&declared("sanborn"), 422), "invalid");
    let reviewed = declared("pha");
    assert_status(&reviewed, 200);
    let token = parsed(&reviewed)["token"].as_str().unwrap().to_owned();
    assert_status(&admin.publish(&token, &rows(500)), 200);
    assert_eq!(selected(data.path(), "junior"), Some((2, 2)));
    drop(server);

    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE author_table_versions SET content = 'damaged'
             WHERE section = 'junior' AND version = 2",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let admin = Admin::sign_in(address, "admin");
    let refused = admin.review("junior", &rows(600));
    assert_eq!(refusal(&refused, 409), "unverified");
    // The page lists the saved versions with what a rollback names, damaged or not.
    let page = request(
        address,
        "GET",
        &format!("{PAGE}?section=junior"),
        &admin.session,
        "",
    );
    assert_status(&page, 200);
    for text in [
        "Saved versions",
        "failed verification",
        r#"data-versions="junior""#,
        r#"data-expected="2""#,
        &format!(r#"data-impact="{impact}""#),
        r#"data-rollback="1""#,
        "Generation reads this version",
        "Notation system: PHA (Heloísa de Almeida Prado), declared by the library.",
        "<td>Not declared</td>",
    ] {
        assert!(page.contains(text), "{text}");
    }
    assert!(
        !page.contains(r#"data-rollback="2""#),
        "the selected version"
    );
    // The damaged version cannot be selected again, the verified one can.
    let rolled = admin.roll_back("junior", 2, 1, &impact);
    assert_status(&rolled, 200);
    let notice = request(
        address,
        "GET",
        &format!("{PAGE}?section=junior&feito=tabela"),
        &admin.session,
        "",
    );
    assert!(notice.contains("The author table section changed"));
    assert!(notice.contains(r#"data-rollback="2""#) && notice.contains(r#"data-expected="3""#));
    assert_eq!(
        refusal(&admin.roll_back("junior", 3, 2, &impact), 422),
        "corrupt"
    );
    let (token, _) = admin.reviewed("junior", &rows(600));
    assert_status(&admin.publish(&token, &rows(600)), 200);
    assert_eq!(selected(data.path(), "junior"), Some((4, 4)));
}

#[test]
fn a_pha_rule_on_a_table_declared_cutter_sanborn_is_advised_and_changes_nothing() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = server(data.path());
    let admin = Admin::sign_in(address, "admin");
    let create = |name: &str, digits: &str, version: &str| {
        let fields = [
            ("csrf", admin.token.as_str()),
            ("row_version", version),
            ("name", name),
            ("digits", digits),
            ("action", "create"),
            ("scheme", "primary"),
            ("method", "table"),
            ("mark", "one"),
            ("edition", "later"),
            ("copy", "later"),
            ("layout", "{notation}"),
            ("separator", " "),
            ("table_name", "kids"),
        ];
        let path = "/equipe/admin/catalogo/chamada";
        assert_status(&post(address, &admin.session, path, &fields), 303);
    };
    create("Short", "pha_two", "1");
    create("Whole", "original", "2");
    let page = || {
        let path = format!("{PAGE}?section=kids");
        let page = request(address, "GET", &path, &admin.session, "");
        assert_status(&page, 200);
        page
    };
    let review = |system: &str, body: &str| {
        let path =
            format!("{REVIEW}?encoding=utf8&section=kids&source=S&edition=1&system={system}");
        let answer = admin.send(&path, &admin.token, body);
        assert_status(&answer, 200);
        parsed(&answer)
    };
    let in_form = "This number option is for PHA";
    let in_list = "these profiles use a number option made for PHA: Short.";
    assert!(!page().contains(in_form), "the startup file declares none");

    // A table declared as PHA, or as nothing, has nothing to advise.
    for system in ["", "pha"] {
        let reviewed = review(system, &rows(300));
        assert_eq!(reviewed.pointer("/warning"), Some(&Value::Null), "{system}");
    }
    let reviewed = review("cutter_sanborn", &rows(300));
    let warning = reviewed.pointer("/warning").unwrap().as_str().unwrap();
    assert!(warning.contains(in_list), "{warning}");
    assert!(warning.contains("Cutter-Sanborn"), "{warning}");
    // Advice, not a refusal: the same comparison publishes.
    let token = reviewed.pointer("/token").unwrap().as_str().unwrap();
    assert_status(&admin.publish(token, &rows(300)), 200);

    let shown = page();
    assert_eq!(shown.matches(in_form).count(), 1, "only the profile Short");
    assert!(shown.contains("Short — check the author table number</summary>"));
    assert!(shown.contains("Whole</summary>"));
    assert!(shown.contains(in_list), "the inspection names it too");
    // The profile keeps the rule it was saved with.
    assert!(shown.contains(r#"<option value="pha_two" selected>"#));

    // Going back to the undeclared file version ends the advice on the form, and the
    // rollback question for the declared version carries it.
    let impact = reviewed.pointer("/report/impact/sha256").unwrap();
    let rolled = admin.roll_back("kids", 1, 0, impact.as_str().unwrap());
    assert_status(&rolled, 200);
    let shown = page();
    assert!(!shown.contains(in_form));
    assert!(shown.contains(r#"data-rollback="1" data-misfit="This version is declared"#));
}
