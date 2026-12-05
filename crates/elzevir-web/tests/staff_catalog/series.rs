// SPDX-License-Identifier: GPL-3.0-or-later
//! Turning a Hub into a series from the canvas (docs/specs/catalog/series.md, §2).

use elzevir_domain::catalog::HubId;

use super::*;

/// The fixture's families, with Hub 16 first: two volumes in one language with different
/// titles, as the import groups them by their shared `240`.
fn with_hub(editor: Arc<common::Editor>, languages: [&str; 2]) -> AppState {
    let volume = |n: i64, title: &str, language: &str| {
        let mut work = family(n, title, false).works.remove(0);
        work.languages = vec![language.to_owned()];
        work
    };
    let hub = Family {
        cursor: FamilyCursor {
            sort_key: "000".to_owned(),
            head: FamilyHead::Hub(HubId(16)),
        },
        hub_title: Some("Diary of a wimpy kid".to_owned()),
        works: vec![
            volume(
                202,
                "Diário de um banana : um romance em quadrinhos",
                languages[0],
            ),
            volume(203, "Diário de um banana : Rodrick é o cara", languages[1]),
        ],
    };
    let mut families = vec![hub];
    families.extend((1..=3).map(|n| family(n, &format!("Livro {n:03}"), false)));
    state_with(editor, families)
}

#[tokio::test]
async fn volumes_in_one_hub_are_flagged_and_turn_into_a_series() {
    let editor = Arc::new(common::Editor::default());
    let app = router(with_hub(Arc::clone(&editor), ["por", "por"]));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains("Different titles in one language: these may be volumes of a series."));
    assert!(page.contains(r#"data-action="hub-series" data-hub="16""#));

    // The dialog suggests the title the volumes share and lists each Work to number.
    let uri = "/equipe/acervo/matriz/16/serie";
    let dialog = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(dialog.contains(
        r#"data-endpoint="/equipe/acervo/matriz/16/serie" data-version="1" data-family="/equipe/acervo?after="#
    ));
    assert!(dialog.contains(r#"#f-w202""#));
    assert!(dialog.contains(r#"name="title" value="Diário de um banana""#));
    assert!(dialog.contains(r#"name="enumeration" data-work="202" data-version="1""#));
    assert!(dialog.contains(r#"name="enumeration" data-work="203" data-version="1""#));
    assert!(dialog.contains("Rodrick é o cara"));
    assert!(dialog.contains("Work 203"));
    let gone = send(
        &app,
        get("/equipe/acervo/matriz/99/serie", Some(&ana), None),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let json = r#"{"version": 1, "title": " Diário de um banana ", "volumes": [
        {"work": 202, "version": 1, "enumeration": "1"},
        {"work": 203, "version": 1, "enumeration": " "}]}"#;
    let made = send(&app, post_json(uri, Some(&ana), Some(&token), json)).await;
    assert_eq!(made.status(), StatusCode::OK);
    assert_eq!(body(made).await, r#"{"works":[202,203]}"#);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::HubToSeries(change))) = edits.last() else {
            panic!("not a series");
        };
        // Trimmed before it reaches the writer; a blank number is no number.
        assert_eq!(change.hub, HubId(16));
        assert_eq!(change.title, "Diário de um banana");
        assert_eq!(change.volumes[0].enumeration.as_deref(), Some("1"));
        assert_eq!(change.volumes[1].enumeration, None);
    }

    // An empty title and a long number are refused on their fields, nothing sent.
    let sent = editor.0.lock().unwrap().len();
    let long = "9".repeat(65);
    let bad = format!(
        r#"{{"version": 1, "title": "  ", "volumes": [{{"work": 202, "version": 1, "enumeration": "{long}"}}]}}"#
    );
    let refused = send(&app, post_json(uri, Some(&ana), Some(&token), &bad)).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let answer = body(refused).await;
    assert!(answer.contains("Type the series title."), "{answer}");
    assert!(answer.contains("A number in the series is too long"));
    assert_eq!(editor.0.lock().unwrap().len(), sent);

    let stale = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"version": 0, "title": "Série", "volumes": []}"#,
        ),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let forged = send(&app, post_json(uri, Some(&ana), None, json)).await;
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn translations_are_not_flagged_and_readers_have_no_button() {
    let app = router(with_hub(
        Arc::new(common::Editor::default()),
        ["eng", "por"],
    ));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(!page.contains("may be volumes of a series"));
    // A cataloguer may still turn a Hub into a series without the warning.
    assert!(page.contains(r#"data-action="hub-series""#));

    let app = router(with_hub(
        Arc::new(common::Editor::default()),
        ["por", "por"],
    ));
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(page.contains("may be volumes of a series"));
    assert!(!page.contains(r#"data-action="hub-series""#));
    let dialog = send(
        &app,
        get("/equipe/acervo/matriz/16/serie", Some(&bia), None),
    )
    .await;
    assert_eq!(dialog.status(), StatusCode::FORBIDDEN);
    let anonymous = send(&app, get("/equipe/acervo/matriz/16/serie", None, None)).await;
    assert!(anonymous.status().is_redirection());
}
