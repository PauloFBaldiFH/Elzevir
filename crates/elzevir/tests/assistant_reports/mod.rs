// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of the Studio in the conversation: found, opened with the answers filled in,
//! or written anew for the editor, and never run, saved or read to the model
//! (docs/specs/interface/assistant.md, sections 5.16 to 5.19).

use elzevir_app::reports::ReportReader as _;
use elzevir_app::reports::studio::Draft;
use elzevir_app::staff::{StaffDirectory as _, StaffId};

use super::*;

const DESK: &str = "fictional-desk";

/// The value in the filter and the words of the author stay in the library.
const LATE: &str = r#"{
    "version": 2, "entity": "item",
    "questions": [
        {"name": "since", "title": "Bought <since> Iolanda left"},
        {"name": "where"}, {"name": "codes"}
    ],
    "show": {"rows": {"columns": [{"field": "barcode", "title": "Code for Iolanda"}]}},
    "filter": {"all": [
        {"where": {"field": "acquired_on", "is": {"at_least": {"question": "since"}}}},
        {"where": {"field": "home_branch.id", "is": {"equal": {"question": "where"}}}},
        {"where": {"field": "barcode", "is": {"one_of_answers": "codes"}}},
        {"not": {"where": {"field": "barcode", "is": {"equal": {"text": "SECRET-77"}}}}}
    ]}
}"#;

impl Site {
    fn account(&self, login: &str) -> StaffId {
        self.store.by_login(login).unwrap().unwrap().id
    }

    /// Saves a report of who sits at the desk, who may use the Studio from now on.
    fn report(&self, name: &str, body: &str) -> i64 {
        let draft = Draft {
            id: 0,
            revision: 0,
            name: name.to_owned(),
            mode: "blocks".to_owned(),
            body: body.to_owned(),
        };
        let owner = self.account(DESK);
        tokio::task::block_in_place(|| self.store.save_draft(owner, draft)).unwrap()
    }

    fn runs(&self) -> i64 {
        let sql = "SELECT count(*) FROM audit_log WHERE kind = 'reports.run'";
        self.database()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }
}

fn find(text: &str) -> Reply {
    Reply::Calls("find_report", json!({ "text": text }))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_report_opens_with_the_answers_and_runs_only_when_the_person_says() {
    let site = site();
    site.grant(DESK, Permission::ReportStudio);
    let id = site.report("Bought <lately>", LATE);
    let desk = site.sign_in(DESK).await;
    let answers = json!([
        { "question": 1, "values": ["2026-11-01"] },
        { "question": 2, "values": ["biblioteca ficticia"] },
        { "question": 3, "values": ["FIC00", "FIC01"] },
    ]);
    site.provider.will([
        find("bought"),
        Reply::Calls("open_report", json!({ "report": "b1", "answers": answers })),
        Reply::Says("It lists Items [b1]. Press the button."),
    ]);
    let page = site.talk(&desk, "what did we buy since november").await;
    let action = format!("/equipe/relatorios/estudio/{id}/rodar");
    holds(
        &page,
        &[
            "<bdi>Bought &#60;lately&#62;</bdi>",
            "Bought &#60;since&#62; Iolanda left",
            "2026-11-01",
            "Biblioteca Fictícia",
            "FIC00; FIC01",
            &format!("<form method=\"post\" action=\"{action}\""),
            "Open the report",
            "Nothing was run.",
        ],
    );
    assert!(!page.contains("estudio?id="), "the card is its only link");
    kept(
        "assistant-report-en.html",
        &page.replace(&desk.csrf, "token"),
        include_str!("../snapshots/assistant-report-en.html"),
    );
    for request in site.provider.requests() {
        for private in ["Iolanda", "SECRET-77", DESK, "/equipe/"] {
            assert!(!request.contains(private), "{private} left the library");
        }
    }

    let branch = value(&page, "q.where");
    let form = format!(
        "csrf={}&fill=1&q.since=2026-11-01&q.where={branch}&q.codes=FIC00%0D%0AFIC01",
        desk.csrf
    );
    let opened = site
        .send(&action, &desk.cookie, &desk.csrf, Some(&form))
        .await;
    assert_eq!(opened.status, StatusCode::OK, "{}", opened.body);
    holds(
        &opened.body,
        &[
            "value=\"2026-11-01\"",
            "FIC00\r\nFIC01</textarea>",
            " selected>Biblioteca Fictícia",
        ],
    );
    assert_eq!(site.runs(), 0, "it was only filled in");
    let run = form.replace("&fill=1", "");
    let ran = site
        .send(&action, &desk.cookie, &desk.csrf, Some(&run))
        .await;
    assert_eq!(ran.status, StatusCode::OK, "{}", ran.body);
    assert_eq!(site.runs(), 1);
    let forged = form.replace(&desk.csrf, "other");
    let forged = site
        .send(&action, &desk.cookie, &desk.csrf, Some(&forged))
        .await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_reports_of_who_asks_are_found_and_a_named_one_is_linked() {
    let site = site();
    site.grant(DESK, Permission::ReportStudio);
    site.grant("fictional-shelver", Permission::ReportStudio);
    site.grant("fictional-shelver", Permission::Assistant);
    let id = site.report("Zebra list", LATE);
    let desk = site.sign_in(DESK).await;
    let other = site.sign_in("fictional-shelver").await;

    site.provider
        .will([find("zebra"), Reply::Says("There is Zebra list [b1].")]);
    let page = site.talk(&desk, "do I have the zebra report").await;
    let link = format!("<a href=\"/equipe/relatorios/estudio?id={id}\">Zebra list</a>");
    holds(&page, &[&link, "<p>There is Zebra list.</p>"]);

    site.provider
        .will([find("zebra"), Reply::Says("You have none.")]);
    site.talk(&other, "do I have the zebra report").await;
    let given: Value = serde_json::from_str(&site.provider.given()).unwrap();
    assert_eq!(given["reports"], json!([]));
    let names = given["every_name"].to_string();
    assert!(!names.contains("Zebra"), "{names}");
    holds(&names, &["Titles by author"]);

    site.provider.will([
        find("titles by author"),
        Reply::Calls("open_report", json!({ "report": "b1" })),
        Reply::Says("Here it is."),
    ]);
    let page = site.talk(&other, "titles by author").await;
    let link = "href=\"/equipe/relatorios/estudio/modelos#studio-ready\"";
    holds(&page, &[link, "take your copy"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_studio_nothing_is_read_and_the_page_says_why() {
    let site = site();
    let desk = site.sign_in(DESK).await;
    site.provider.will([find("titles")]);
    let page = site.talk(&desk, "any report").await;
    holds(&page, &["may use the Report Studio"]);
    assert_eq!(site.provider.requests().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_report_opens_in_the_editor_and_nothing_is_saved_until_the_person_does() {
    let site = site();
    site.grant(DESK, Permission::ReportStudio);
    let desk = site.sign_in(DESK).await;
    let new = json!({
        "title": "Dear <items>",
        "rows": "item",
        "questions": [{ "name": "price", "title": "Dearer <than>" }],
        "show": { "rows": { "columns": [
            { "field": "barcode", "title": "Made up" }, { "field": "instance.work.title" },
        ] } },
        "filter": { "all": [
            { "where": { "field": "home_branch.id", "is": { "equal": { "named": "biblioteca ficticia" } } } },
            { "where": { "field": "price", "is": { "more": { "question": "price" } } } },
        ] },
    });
    site.provider.will([
        Reply::Calls(
            "report_parts",
            json!({ "rows": ["item", "branch", "patron"] }),
        ),
        Reply::Calls("prepare_report", new),
        Reply::Says("It lists Items of one branch."),
    ]);
    let page = site.talk(&desk, "a list of our dear items").await;
    holds(
        &page,
        &[
            "<bdi>Dear &#60;items&#62;</bdi>",
            "Each line is one: Item",
            "Barcode; ",
            "Asks each time: <bdi>Dearer &#60;than&#62;</bdi>",
            "<form method=\"post\" action=\"/equipe/relatorios/estudio/montar\"",
            "Open in the editor",
            "Nothing was saved or run.",
        ],
    );
    let card = page.split_once("Nothing was saved").unwrap().0;
    assert!(!card.contains("Shows: <bdi>Made up"), "{card}");
    kept(
        "assistant-new-report-en.html",
        &page.replace(&desk.csrf, "token"),
        include_str!("../snapshots/assistant-new-report-en.html"),
    );
    // What a report is made of, and never the number of a branch or an account's data.
    let told = site.provider.requests().concat();
    holds(
        &told,
        &["Biblioteca Fictícia", "acquired_on", "needs_the_permission"],
    );
    assert!(!told.contains(DESK) && !told.contains("/equipe/"));

    let definition = value(&page, "definition")
        .replace("&#34;", "\"")
        .replace("&#60;", "<")
        .replace("&#62;", ">");
    let written: Value = serde_json::from_str(&definition).unwrap();
    let branch = &written["filter"]["all"][0]["where"]["is"]["equal"]["number"];
    assert!(branch.is_i64(), "{definition}");
    let opening = async |token: &str, name: &str, definition: &str| {
        let form = [
            ("csrf", token),
            ("check", "true"),
            ("revision", "0"),
            ("name", name),
            ("definition", definition),
        ];
        let encoded = |text: &str| -> String {
            let bytes = text.bytes().map(|byte| format!("%{byte:02X}"));
            bytes.collect::<Vec<_>>().concat()
        };
        let form = form.map(|(name, value)| format!("{name}={}", encoded(value)));
        let form = form.join("&");
        let to = "/equipe/relatorios/estudio/montar";
        site.send(to, &desk.cookie, &desk.csrf, Some(&form)).await
    };
    let opened = opening(&desk.csrf, "Dear <items>", &definition).await;
    assert_eq!(opened.status, StatusCode::OK, "{}", opened.body);
    holds(
        &opened.body,
        &["value=\"Dear &#60;items&#62;\"", "Dearer", "data-unsaved"],
    );
    let refused = opening(&desk.csrf, "Dear <items>", "{}").await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    let forged = opening("other", "Dear <items>", &definition).await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN);
    let owner = site.account(DESK);
    let saved = tokio::task::block_in_place(|| site.store.library(owner, false)).unwrap();
    assert!(saved.is_empty(), "nothing is saved");
    assert_eq!(site.runs(), 0, "nothing ran");
}
