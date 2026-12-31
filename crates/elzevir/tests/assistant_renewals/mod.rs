// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal that the assistant prepares and only the person's button does
//! (docs/specs/interface/assistant.md, sections 5.9 and 7).

use super::*;

/// The loans as the database has them: Item, due date, and how many renewals.
type Loans = Vec<(String, String, i64)>;

fn prepare(arguments: Value) -> Reply {
    Reply::Calls("prepare_renewal", arguments)
}

/// The number of the only proposal of the last answer.
fn only_proposal(page: &str) -> String {
    let answer = page.rsplit("assistant-question").next().unwrap();
    let mut parts = answer.split("data-proposal-card=\"").skip(1);
    let card = parts.next().expect("a proposal");
    assert!(parts.next().is_none(), "one proposal: {answer}");
    card.split_once('"').unwrap().0.to_owned()
}

impl Site {
    fn loans(&self) -> Loans {
        let db = self.site.database();
        let sql =
            "SELECT i.barcode, l.due, l.renewals FROM loans l JOIN items i ON i.id = l.item_id
                   WHERE l.patron_id = ?1 ORDER BY i.barcode";
        let mut rows = db.prepare(sql).unwrap();
        let rows = rows
            .query_map([self.patron.0], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Asks for the renewal of what `arguments` say, and gives the page and the number.
    async fn proposed(&self, who: &Person, arguments: Value) -> (String, String) {
        let says = Reply::Says("One loan would be renewed. The button of the card does it.");
        self.site.provider.will([prepare(arguments), says]);
        let page = self.talk(who, "renew the loans").await;
        let number = only_proposal(&page);
        (page, number)
    }

    async fn proposal(&self, who: &Person, number: &str) -> Answer {
        self.site
            .get(who, &format!("{PANEL}/proposta/{number}"))
            .await
    }

    async fn press(&self, who: &Person, number: &str, end: &str) -> Answer {
        let path = format!("{PANEL}/proposta/{number}{end}");
        self.site
            .send(&path, &who.cookie, &who.csrf, Some(""))
            .await
    }

    fn audited(&self, kind: &str) -> i64 {
        let sql = "SELECT count(*) FROM audit_log WHERE kind = ?1";
        let db = self.site.database();
        db.query_row(sql, [kind], |row| row.get(0)).unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renewal_is_prepared_with_counts_and_done_once_by_the_button() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let before = library.loans();
    let (page, number) = library.proposed(&desk, json!({ "patron": "p1" })).await;

    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["loans"], 2, "{given}");
    assert_eq!(given["renewed_so_far"], 0, "{given}");
    assert_eq!(given["would_renew"], 2, "{given}");
    // Sixty days late, one is renewed from now, so none is late the moment it is renewed.
    assert_eq!(given["still_overdue"], 0, "{given}");
    for (name, value) in given.as_object().unwrap() {
        let date = |text: &str| text.parse::<jiff::civil::Date>().is_ok();
        let fits = value.is_u64() || value.is_null() || value.as_str().is_some_and(date);
        assert!(fits || name == "patron", "{name}: {value}");
    }
    let others = ["Varanda", "Serra", "FIC0"].map(str::to_owned);
    for value in library.personal().iter().chain(&others) {
        for request in &site.provider.requests() {
            assert!(!request.contains(value.as_str()), "{value} left");
        }
        assert!(!page.contains(value.as_str()), "{value} in {page}");
    }
    assert_eq!(library.loans(), before, "prepared, not renewed");
    assert_eq!(library.audited("circ.rehearse_renewals"), 1);

    let card = library.proposal(&desk, &number).await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    holds(
        &card.body,
        &[
            "Quintanilha Fictícia, Zuleica",
            "FIC00",
            "FIC01",
            "data-assistant=\"confirm\"",
            "Nothing was changed yet",
        ],
    );
    assert!(!card.body.contains("Still overdue after the renewal"));

    // Words confirm nothing, whatever they are.
    for typed in ["yes", "sim, pode fazer", "confirm the renewal"] {
        site.provider
            .will([Reply::Says("Only the button of the card renews.")]);
        library.talk(&desk, typed).await;
    }
    assert_eq!(library.loans(), before);

    let done = library.press(&desk, &number, "").await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    holds(&done.body, &["Confirmed.", "renewed until"]);
    assert!(!done.body.contains("data-assistant"), "{}", done.body);
    let after = library.loans();
    let renewed: i64 = after.iter().map(|(_, _, renewals)| renewals).sum();
    assert_eq!(renewed, given["would_renew"].as_i64().unwrap());
    assert_eq!(library.audited("circ.renew"), renewed);

    // Pressed again, or opened again, it says what was done and does nothing more.
    let again = library.press(&desk, &number, "").await;
    assert_eq!(again.body, done.body);
    let late = library.press(&desk, &number, "/descartar").await;
    assert_eq!(late.body, done.body);
    assert_eq!(library.loans(), after);
    let history = format!("/equipe/leitores/{}/historico", library.patron.0);
    holds(
        &site.get(&desk, &history).await.body,
        &["Renewal of the loans prepared, with nothing renewed yet"],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_changed_after_it_was_shown_is_not_renewed() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let (_, number) = library.proposed(&desk, json!({ "patron": "p1" })).await;
    // Someone renews at the desk in the meantime.
    site.database()
        .execute(
            "UPDATE loans SET renewals = renewals + 1,
                    due = '2099-01-05T23:59:00-03:00[America/Bahia]'
             WHERE item_id = (SELECT id FROM items WHERE barcode = 'FIC01')",
            [],
        )
        .unwrap();
    let before = library.loans();
    let refused = library.press(&desk, &number, "").await;
    holds(&refused.body, &["The loans changed after they were shown"]);
    assert_eq!(library.loans(), before);
    assert_eq!(library.audited("circ.renew"), 0);

    // Given up, it cannot be confirmed any more.
    let (_, number) = library.proposed(&desk, json!({ "patron": "p1" })).await;
    let discarded = library.press(&desk, &number, "/descartar").await;
    holds(&discarded.body, &["Discarded. Nothing was changed."]);
    let late = library.press(&desk, &number, "").await;
    assert_eq!(late.body, discarded.body);
    assert_eq!(library.loans(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_explains_itself_and_leaves_nothing_to_confirm() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let used = "UPDATE loans SET renewals = 2";
    assert_eq!(site.database().execute(used, []).unwrap(), 2);
    let (_, number) = library.proposed(&desk, json!({ "patron": "p1" })).await;
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["would_renew"], 0, "{given}");
    let card = library.proposal(&desk, &number).await.body;
    holds(
        &card,
        &[
            "Would not be renewed:",
            "the rule allows 2",
            "there is nothing to confirm",
        ],
    );
    assert!(!card.contains("data-assistant"), "{card}");

    // Only the loans due up to the day enter; with none, the model hears it.
    let day = Zoned::now().date().yesterday().unwrap();
    let late = json!({ "patron": "p1", "due_until": day.to_string() });
    library.proposed(&desk, late).await;
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["loans"], 1, "{given}");
    for wrong in [
        json!({ "patron": "p1", "due_until": "2001-01-01" }),
        json!({ "patron": "p9" }),
        json!({ "patron": "p1", "due_until": "soon" }),
        json!({ "patron": "p1", "confirm": true }),
    ] {
        site.provider
            .will([prepare(wrong.clone()), Reply::Says("I could not.")]);
        let page = library.talk(&desk, "renew").await;
        let turn = page.rsplit("assistant-question").next().unwrap();
        assert!(!turn.contains("data-proposal-card"), "{wrong}: {turn}");
        holds(&site.provider.given(), &["error"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_who_asked_and_may_still_operate_the_desk_confirms() {
    let library = Site::new(true);
    let site = &library.site;
    let desk = site.sign_in(DESK).await;
    let (_, number) = library.proposed(&desk, json!({ "patron": "p1" })).await;
    let before = library.loans();

    // Another person, another session of the same one, and a request without the token.
    site.grant("fictional-system", Permission::Assistant);
    site.grant("fictional-system", Permission::OperateDesk);
    for who in [
        site.sign_in("fictional-system").await,
        site.sign_in(DESK).await,
    ] {
        for answer in [
            library.press(&who, &number, "").await,
            library.press(&who, &number, "/descartar").await,
            library.proposal(&who, &number).await,
        ] {
            assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
            holds(&answer.body, &["no longer here"]);
        }
    }
    let path = format!("{PANEL}/proposta/{number}");
    let forged = site.send(&path, &desk.cookie, "forged", Some("")).await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);

    // The permission was taken while the card was on the screen.
    let sql = "DELETE FROM staff_permissions WHERE permission = 'operate_desk'";
    assert!(site.database().execute(sql, []).unwrap() > 0);
    let refused = library.press(&desk, &number, "").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    holds(&refused.body, &["may operate the circulation desk"]);
    assert_eq!(library.loans(), before);
    assert_eq!(library.audited("circ.renew"), 0);
}
