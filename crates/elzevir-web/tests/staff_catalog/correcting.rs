// SPDX-License-Identifier: GPL-3.0-or-later
//! Correcting an agent or a subject from its block, knowing its reach
//! (docs/specs/catalog/authorities.md).

use super::*;

/// docs/specs/catalog/authorities.md.
#[tokio::test]
async fn the_block_of_an_agent_says_how_many_records_a_correction_changes() {
    let app = app();
    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-fields="/equipe/acervo/autoridade/1/campos""#));
    let bia = signed_in_as(&app, "bia").await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    // A reader opens no block: only the read-only Works dialog (authorities.md, item 28).
    assert!(!listing.contains("/equipe/acervo/autoridade/1/campos"));
    assert!(listing.contains(r#"data-works="/equipe/acervo/autoridade/1/obras""#));
    let refused = send(
        &app,
        get("/equipe/acervo/autoridade/1/campos", Some(&bia), None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let form = body(
        send(
            &app,
            get("/equipe/acervo/autoridade/1/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/autoridade/1" data-version="1""#));
    assert!(form.contains(r#"data-change="Heading""#));
    assert!(form.contains(r#"value="Assis, Machado de, 1839-1908""#));
    assert!(form.contains("Saving changes 3 Works and 4 records."));
    // How the Works name it, what else shows it, some of them, and a button with the
    // reach (authorities.md, items 42 to 45); nothing says who subscribed or ordered.
    for told in [
        r#"data-works="3""#,
        "<p>3 as author · 1 as subject</p>",
        "<p>Also shown by: 2 open subscriptions · 1 open order</p>",
        r#"<span class="move-title">Memórias da vila</span> <span class="muted">· 2000 · author · subject</span>"#,
        r#"<a href="/equipe/acervo?f=author%3AAssis"#,
        "See all 3 in the catalog",
        "Forget the old form.",
        "Correct in 3 Works",
    ] {
        assert!(form.contains(told), "{told} is not in {form}");
    }
    // Its identifiers elsewhere are chips: a web address opens under its dataset's name.
    assert!(form.contains(r#"<a class="chip chip-identifier" href="http://viaf.org/viaf/27068555" target="_blank" rel="noopener noreferrer" title="http://viaf.org/viaf/27068555">VIAF</a>"#));
    assert!(form.contains(
        r#"<span class="chip chip-identifier" title="(DLC)n  79021164">(DLC)n  79021164</span>"#
    ));
    let missing = send(
        &app,
        get("/equipe/acervo/autoridade/7/campos", Some(&ana), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_cataloguer_renames_an_agent_and_refusals_are_answered_in_words() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let post = |json: &'static str| {
        post_json(
            "/equipe/acervo/autoridade/1",
            Some(&ana),
            Some(&token),
            json,
        )
    };
    let empty = body(
        send(
            &app,
            post(r#"{"version": 1, "changes": [{"Heading": " "}]}"#),
        )
        .await,
    )
    .await;
    assert!(empty.contains(r#""field":"heading","key":"edit-error-heading-empty""#));
    let duplicate = body(
        send(
            &app,
            post(r#"{"version": 1, "changes": [{"Heading": "Taken"}]}"#),
        )
        .await,
    )
    .await;
    assert!(duplicate.contains(r#""key":"edit-error-heading-taken""#));
    // Merge with it… opens this agent's merge dialog with the one that has the heading
    // chosen (authority-merge.md, item 15).
    assert!(duplicate.contains(
        r#""merge":{"endpoint":"/equipe/acervo/autoridade/1/fundir","choose":"bf:Agent/2","label":"Merge with it…"}"#
    ));
    // Another number of Works than the form said: both go beside the field (item 47).
    let reach = body(
        send(
            &app,
            post(r#"{"version": 1, "works": 2, "changes": [{"Heading": "Assis, M."}]}"#),
        )
        .await,
    )
    .await;
    assert!(
        reach.contains("in 2 Works when the block was opened and is now in 3 Works"),
        "{reach}"
    );
    let stale = send(
        &app,
        post(r#"{"version": 7, "changes": [{"Heading": "Assis, M."}]}"#),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let saved = send(
        &app,
        post(r#"{"version": 1, "changes": [{"Heading": " Assis, M. "}]}"#),
    )
    .await;
    assert_eq!(body(saved).await, r#"{"version":2}"#);
}

#[tokio::test]
async fn a_cataloguer_renames_a_subject_from_the_authorities_column() {
    let app = app();
    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(r#"data-fields="/equipe/acervo/assunto/1/campos""#));
    assert!(listing.contains("elzevir-icons.svg#subject-topic"));
    let bia = signed_in_as(&app, "bia").await;
    let refused = send(
        &app,
        get("/equipe/acervo/assunto/1/campos", Some(&bia), None),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let form = body(
        send(
            &app,
            get("/equipe/acervo/assunto/1/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/assunto/1" data-version="1""#));
    assert!(form.contains(r#"value="Romance brasileiro""#));
    assert!(form.contains("Saving changes 2 Works and 2 records."));
    assert!(!form.contains("form-identifiers"));
    let missing = send(
        &app,
        get("/equipe/acervo/assunto/2/campos", Some(&ana), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let post =
        |json: &'static str| post_json("/equipe/acervo/assunto/1", Some(&ana), Some(&token), json);
    let duplicate = body(
        send(
            &app,
            post(r#"{"version": 1, "changes": [{"Heading": "Taken"}]}"#),
        )
        .await,
    )
    .await;
    assert!(duplicate.contains(r#""key":"edit-error-subject-taken""#));
    assert!(
        duplicate
            .contains(r#""endpoint":"/equipe/acervo/assunto/1/fundir","choose":"bf:Subject/2""#)
    );
    let saved = send(
        &app,
        post(r#"{"version": 1, "changes": [{"Heading": "Ficcao brasileira"}]}"#),
    )
    .await;
    assert_eq!(body(saved).await, r#"{"version":2}"#);
}
