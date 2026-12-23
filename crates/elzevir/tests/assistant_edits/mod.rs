// SPDX-License-Identifier: GPL-3.0-or-later
//! The edit of a record that the assistant prepares and only the person's button does
//! (docs/specs/interface/assistant.md, sections 5.10 to 5.12 and 7).

use super::*;

const DESK: &str = "fictional-desk";
const LONG: &str = "Editora <Buriti> das Águas Fundas e Companhia Quixeramobinense de Livros";

/// The number of the only proposal of the last answer.
fn only_proposal(page: &str) -> String {
    let answer = page.rsplit("assistant-question").next().unwrap();
    let mut parts = answer.split("data-proposal-card=\"").skip(1);
    let card = parts.next().expect("a proposal");
    assert!(parts.next().is_none(), "one proposal: {answer}");
    card.split_once('"').unwrap().0.to_owned()
}

fn publisher(name: &str) -> Reply {
    let changes = json!([{ "field": "publisher", "value": name }]);
    Reply::Calls(
        "prepare_edit",
        json!({ "record": "r1", "changes": changes }),
    )
}

impl Site {
    /// Asks about "Varanda sem fim", open on the screen, and gives the number of what was
    /// prepared.
    pub(super) async fn proposed(&self, who: &Person, replies: Vec<Reply>) -> String {
        self.provider.will(replies);
        let asked = self.ask_about(who, "change it", 1).await;
        assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.body);
        only_proposal(&self.answer(who).await)
    }

    pub(super) async fn press(&self, who: &Person, number: &str, end: &str) -> Answer {
        let path = format!("{PANEL}/proposta/{number}{end}");
        self.send(&path, &who.cookie, &who.csrf, Some("")).await
    }

    pub(super) async fn proposal(&self, who: &Person, number: &str) -> Answer {
        self.get(who, &format!("{PANEL}/proposta/{number}")).await
    }

    fn publisher(&self) -> String {
        let sql = "SELECT publisher FROM instances WHERE id = 1";
        let db = self.database();
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    pub(super) fn audited(&self, kind: &str) -> i64 {
        let sql = "SELECT count(*) FROM audit_log WHERE kind = ?1";
        let db = self.database();
        db.query_row(sql, [kind], |row| row.get(0)).unwrap()
    }
}

/// A person who may catalogue, on a site where nobody accepts questions about patrons.
pub(super) async fn cataloguer(site: &Site) -> Person {
    site.grant(DESK, Permission::Cataloguing);
    site.sign_in(DESK).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_field_is_changed_once_by_the_button_and_can_be_undone() {
    let site = site();
    let desk = cataloguer(&site).await;
    let says = || Reply::Says("The publisher would change. The button of the card does it.");
    let number = site.proposed(&desk, vec![publisher(LONG), says()]).await;
    let card = site.proposal(&desk, &number).await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    holds(
        &card.body,
        &[
            "Varanda sem fim",
            "Publisher",
            "Now: Editora Igarapé",
            "After: Editora &#60;Buriti&#62; das",
            "Change 1 field",
            "Nothing was changed yet",
        ],
    );
    let (card, until) = card.body.split_once("confirmed until ").unwrap();
    let (_, rest) = until.split_once('.').unwrap();
    kept(
        "assistant-edit-en.html",
        &format!("{card}confirmed until 10:00.{rest}"),
        include_str!("../snapshots/assistant-edit-en.html"),
    );
    // Words confirm nothing, whatever they are.
    for typed in ["yes", "sim, pode fazer"] {
        site.provider
            .will([Reply::Says("Only the button of the card does it.")]);
        site.talk(&desk, typed).await;
    }
    assert_eq!(site.publisher(), "Editora Igarapé");

    // Pressed twice at once, it is done once, and both say what was done.
    let (one, two) = tokio::join!(
        site.press(&desk, &number, ""),
        site.press(&desk, &number, "")
    );
    assert_eq!((one.status, two.status), (StatusCode::OK, StatusCode::OK));
    let done = site.press(&desk, &number, "").await.body;
    holds(&done, &["Confirmed.", "The record was changed."]);
    assert!(!done.contains("data-assistant"), "{done}");
    assert_eq!(site.publisher(), LONG);
    assert_eq!(site.audited("catalog.update_instance"), 1);

    // It is in the history of the record, and the page that undoes it is the usual one.
    let undo = done.split("/equipe/acervo/desfazer/").nth(1).unwrap();
    let path = format!(
        "/equipe/acervo/desfazer/{}",
        undo.split_once('"').unwrap().0
    );
    let page = site.get(&desk, &path).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let form = format!("csrf={}", desk.csrf);
    let undone = site
        .send(&path, &desk.cookie, &desk.csrf, Some(&form))
        .await;
    assert_eq!(undone.status, StatusCode::OK, "{}", undone.body);
    assert_eq!(site.publisher(), "Editora Igarapé");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subject_is_found_and_added_and_what_changed_is_refused() {
    let site = site();
    let desk = cataloguer(&site).await;
    let find = || Reply::Calls("find_subjects", json!({ "words": "educa" }));
    let add = || {
        let asked = json!({ "record": "r1", "subjects": ["a1"] });
        Reply::Calls("prepare_subjects", asked)
    };
    let says = || Reply::Says("One subject [a1] would be added.");
    let number = site.proposed(&desk, vec![find(), add(), says()]).await;
    let card = site.proposal(&desk, &number).await.body;
    holds(
        &card,
        &[
            "Educação",
            "<small>topic</small>",
            "which stay: Botânica",
            "Add 1 subject",
            "1 edition of it",
        ],
    );
    assert!(!site.get(&desk, PANEL).await.body.contains("[a1]"));

    // Two proposals of the same thing: once one is done, the other is no longer as shown.
    let second = site.proposed(&desk, vec![find(), add(), says()]).await;
    let done = site.press(&desk, &second, "").await.body;
    holds(&done, &["The record was changed."]);
    let late = site.press(&desk, &number, "").await.body;
    holds(&late, &["changed after this was shown"]);
    assert_eq!(site.audited("catalog.update_work"), 1);

    // Given up, it cannot be confirmed any more.
    let number = site
        .proposed(&desk, vec![publisher("Editora Buriti"), says()])
        .await;
    let discarded = site.press(&desk, &number, "/descartar").await.body;
    holds(&discarded, &["Discarded. Nothing was changed."]);
    assert_eq!(site.press(&desk, &number, "").await.body, discarded);
    assert_eq!(site.publisher(), "Editora Igarapé");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_who_asked_and_may_still_catalogue_confirms() {
    let site = site();
    let desk = site.sign_in(DESK).await;
    // Without the permission nothing is prepared, and the answer says what is missing.
    site.provider.will([publisher("Editora Buriti")]);
    site.ask_about(&desk, "change it", 1).await;
    let page = site.answer(&desk).await;
    holds(&page, &["only for people whose account may catalog"]);
    assert!(!page.contains("data-proposal-card"), "{page}");

    let desk = cataloguer(&site).await;
    let replies = vec![publisher("Editora Buriti"), Reply::Says("The button.")];
    let number = site.proposed(&desk, replies).await;
    site.grant("fictional-shelver", Permission::Assistant);
    for who in [
        site.sign_in("fictional-shelver").await,
        site.sign_in(DESK).await,
    ] {
        for answer in [
            site.press(&who, &number, "").await,
            site.press(&who, &number, "/descartar").await,
            site.proposal(&who, &number).await,
        ] {
            assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
        }
    }
    let path = format!("{PANEL}/proposta/{number}");
    let forged = site.send(&path, &desk.cookie, "forged", Some("")).await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);
    let sql = "DELETE FROM staff_permissions WHERE permission = 'cataloguing'";
    assert!(site.database().execute(sql, []).unwrap() > 0);
    let refused = site.press(&desk, &number, "").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    holds(&refused.body, &["may catalog"]);
    assert_eq!(site.publisher(), "Editora Igarapé");
}
