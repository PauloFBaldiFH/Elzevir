// SPDX-License-Identifier: GPL-3.0-or-later
//! Possible duplicates when a record is created (docs/specs/catalog/record-creation.md,
//! items 29 to 36).

use super::*;

/// The ISBN that the listing finds on Instance 10 of Work 1 ("Dom Casmurro").
const STORED_ISBN: &str = "9788535910667";

/// The fixture's families, with a search that finds "Dom Casmurro" by Machado de Assis
/// on Instance 11 of Work 1.
fn with_dom_casmurro(editor: Arc<common::Editor>) -> AppState {
    let found = SearchHit {
        instance: InstanceId(11),
        work: WorkId(1),
        title: "Dom Casmurro".to_owned(),
        main_contributor: Some("Assis, Machado de, 1839-1908".to_owned()),
        ..hit(1)
    };
    let families = (1..=3).map(|n| family(n, &format!("Livro {n:03}"), false));
    state_with_hits(
        editor,
        families.collect(),
        vec![found],
        WebConfig::default(),
    )
}

fn new_family(title: &str, author: &str, isbn: Option<&str>, confirmed: bool) -> String {
    let instance = isbn.map_or_else(Vec::new, |isbn| {
        vec![serde_json::json!({"Identifiers": [
            {"kind": "isbn", "value": isbn, "qualifier": null}]})]
    });
    serde_json::json!({
        "work": [
            {"Title": title},
            {"Classes": [{"class": "Text"}]},
            {"Contributions": [{"kind": "person", "heading": author, "role": null,
                "primary": true}]},
        ],
        "instance": instance,
        "confirmed": confirmed,
    })
    .to_string()
}

fn edits(editor: &common::Editor) -> usize {
    editor.0.lock().unwrap().len()
}

#[tokio::test]
async fn a_new_family_with_a_stored_isbn_is_held_until_confirmed() {
    let editor = Arc::new(common::Editor::default());
    let app = router(with_dom_casmurro(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let before = edits(&editor);

    // The ISBN-10 of the stored ISBN-13 is the same book.
    let typed = new_family("Memórias", "Silva, Ana", Some("8535910662"), false);
    let held = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &typed),
    )
    .await;
    let status = held.status();
    let text = body(held).await;
    assert_eq!(status, StatusCode::CONFLICT, "{text}");
    let answer: serde_json::Value = serde_json::from_str(&text).unwrap();
    let panel = answer["duplicates"].as_str().unwrap();
    assert!(panel.contains("This may already be in the catalog"));
    assert!(panel.contains(r#"<span class="duplicate-title">Dom Casmurro</span>"#));
    assert!(panel.contains("same ISBN"));
    assert!(panel.contains(r#"#f-w1" target="_blank""#));
    assert!(panel.contains(r#"data-action="create-anyway""#));
    // The stored Instance already carries this ISBN: adding it again repeats it.
    assert!(!panel.contains(r#"data-action="use-work""#));
    assert_eq!(
        edits(&editor),
        before,
        "nothing is written while it is held"
    );

    let confirmed = new_family("Memórias", "Silva, Ana", Some("8535910662"), true);
    let created = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &confirmed),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(edits(&editor), before + 1);
}

#[tokio::test]
async fn a_new_family_with_the_same_title_and_author_offers_the_stored_work() {
    let editor = Arc::new(common::Editor::default());
    let app = router(with_dom_casmurro(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let before = edits(&editor);

    // The stored title has no subtitle, so the title proper decides.
    let typed = new_family("Dom Casmurro : romance", "Assis, Machado de", None, false);
    let held = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &typed),
    )
    .await;
    let status = held.status();
    let text = body(held).await;
    assert_eq!(status, StatusCode::CONFLICT, "{text}");
    let answer: serde_json::Value = serde_json::from_str(&text).unwrap();
    let panel = answer["duplicates"].as_str().unwrap();
    assert!(panel.contains("same title and author"));
    assert!(panel.contains(r#"data-action="use-work" data-work="1""#));
    assert_eq!(edits(&editor), before);

    // Another author with the same title is another Work.
    for (title, author) in [
        ("Dom Casmurro", "Silva, Ana"),
        ("Memórias póstumas", "Assis, Machado de"),
    ] {
        let other = new_family(title, author, None, false);
        let created = send(
            &app,
            post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &other),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED, "{title} by {author}");
    }
    assert_eq!(edits(&editor), before + 2);
}

#[tokio::test]
async fn a_new_instance_is_held_only_by_a_stored_isbn() {
    let editor = Arc::new(common::Editor::default());
    let app = router(with_dom_casmurro(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let uri = "/equipe/acervo/obra/1/instancias";
    let before = edits(&editor);

    let same = format!(
        r#"{{"changes": [{{"Title": "Dom Casmurro"}}, {{"Identifiers": [{{"kind": "isbn", "value": "{STORED_ISBN}", "qualifier": null}}]}}]}}"#
    );
    let held = send(&app, post_json(uri, Some(&ana), Some(&token), &same)).await;
    assert_eq!(held.status(), StatusCode::CONFLICT);
    let answer: serde_json::Value = serde_json::from_str(&body(held).await).unwrap();
    assert!(answer["duplicates"].as_str().unwrap().contains("same ISBN"));
    assert_eq!(edits(&editor), before);

    let confirmed = same.replacen('{', r#"{"confirmed": true, "#, 1);
    let added = send(&app, post_json(uri, Some(&ana), Some(&token), &confirmed)).await;
    assert_eq!(added.status(), StatusCode::CREATED);

    // A new edition of the same Work shares its title and author on purpose.
    let edition = r#"{"changes": [{"Title": "Dom Casmurro"}, {"Edition": "2. ed."}]}"#;
    let added = send(&app, post_json(uri, Some(&ana), Some(&token), edition)).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    assert_eq!(edits(&editor), before + 2);
}

#[tokio::test]
async fn the_isbn_field_of_a_new_instance_names_the_stored_one() {
    let app = router(with_dom_casmurro(Arc::new(common::Editor::default())));
    let ana = signed_in(&app).await;
    let check = |uri: String| {
        let app = app.clone();
        let ana = ana.clone();
        async move { body(send(&app, get(&uri, Some(&ana), None)).await).await }
    };
    let creating = check(format!("/equipe/acervo/isbn?q={STORED_ISBN}&nova=1")).await;
    assert!(creating.starts_with(&format!(r#"{{"value":"{STORED_ISBN}","#)));
    assert!(creating.contains(
        r#""existing":{"label":"Already in the catalog:","title":"Dom Casmurro","page":"#
    ));
    assert!(creating.contains(r#"#f-w1","open":"Open"}"#));
    // Editing a stored Instance does not ask; nor does an ISBN no one has.
    let editing = check(format!("/equipe/acervo/isbn?q={STORED_ISBN}")).await;
    assert!(!editing.contains("existing"));
    let unknown = check("/equipe/acervo/isbn?q=9788560342013&nova=1".to_owned()).await;
    assert!(!unknown.contains("existing"));
}

#[tokio::test]
async fn a_check_digit_candidate_never_names_a_stored_instance_or_changes_the_value() {
    let editor = Arc::new(common::Editor::default());
    let app = router(with_dom_casmurro(Arc::clone(&editor)));
    let session = signed_in(&app).await;
    let before = edits(&editor);
    let uri = "/equipe/acervo/isbn?q=978-85-359-1066-8&nova=1";
    let response = send(&app, get(uri, Some(&session), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let answer: serde_json::Value = serde_json::from_str(&body(response).await).unwrap();
    assert_eq!(
        answer,
        serde_json::json!({"error": format!(
            "Invalid ISBN 9788535910668. If the preceding digits are correct, the check digit is 7. Compare {STORED_ISBN} with the full number on the publication."
        )})
    );
    for malformed in [
        "85603X2016",
        "9778535910668",
        "978853591066",
        "9790535910668",
    ] {
        let uri = format!("/equipe/acervo/isbn?q={malformed}&nova=1");
        let response = send(&app, get(&uri, Some(&session), None)).await;
        assert_eq!(
            body(response).await,
            r#"{"error":"This ISBN is not valid: check the digits."}"#
        );
    }
    assert_eq!(edits(&editor), before);
}
