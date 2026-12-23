// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works dialog of an authority (docs/specs/catalog/authorities.md, items 28 to 32)
//! and the search-only terms and own identifiers of its block (items 56 to 73).

use super::*;

#[tokio::test]
async fn an_agent_s_works_link_to_their_families_and_the_catalog_search_finds_the_rest() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(
        r#"data-action="authority-works" data-works="/equipe/acervo/autoridade/1/obras""#
    ));
    // The suggestions' "Works" button takes its label from the page (item 31).
    assert!(page.contains(r#"data-works-label="Works""#));

    let dialog = body(
        send(
            &app,
            get("/equipe/acervo/autoridade/1/obras", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(dialog.contains("Assis, Machado de, 1839-1908"));
    assert!(dialog.contains("named by 60 Works"));
    assert!(dialog.contains(r#"class="move-title">Dom Casmurro</a>"#));
    assert!(dialog.contains("· 1881 · main entry, author · 2 records"));
    // A Work outside any Hub opens its own family, one in a Hub the Hub's.
    assert!(dialog.contains("#f-w1\""));
    assert!(dialog.contains("#f-h4\""));
    assert!(dialog.contains("· illustrator · 2 records"));
    assert!(dialog.contains("The first 50 by title are listed"));
    assert!(
        dialog
            .contains(r#"href="/equipe/acervo?f=author%3AAssis%2C%20Machado%20de%2C%201839-1908""#)
    );
}

#[tokio::test]
async fn a_subject_s_works_are_searched_by_the_subject_facet() {
    let app = app();
    let ana = signed_in(&app).await;
    let dialog = body(
        send(
            &app,
            get("/equipe/acervo/assunto/1/obras", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(dialog.contains("Romance brasileiro"));
    assert!(dialog.contains("named by 2 Works"));
    assert!(dialog.contains("· subject · 2 records"));
    assert!(!dialog.contains("The first 50 by title"));
    assert!(dialog.contains(r#"href="/equipe/acervo?f=subject%3ARomance%20brasileiro""#));
}

#[tokio::test]
async fn every_staff_member_reads_the_dialog_and_nobody_else() {
    let app = app();
    // A reader without the cataloguing permission sees the button and the dialog.
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(page.contains(r#"data-action="authority-works""#));
    assert!(page.contains(r#"<dialog class="move-dialog""#));
    let read = send(
        &app,
        get("/equipe/acervo/autoridade/1/obras", Some(&bia), None),
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    for uri in [
        "/equipe/acervo/autoridade/9/obras",
        "/equipe/acervo/assunto/9/obras",
    ] {
        let gone = send(&app, get(uri, Some(&bia), None)).await;
        assert_eq!(gone.status(), StatusCode::NOT_FOUND, "{uri}");
    }
    let anonymous = send(&app, get("/equipe/acervo/autoridade/1/obras", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
}

/// The search-only terms of an authority, edited in its block (docs/specs/catalog/
/// authorities.md, items 56, 59 and 62).
#[tokio::test]
async fn the_block_of_an_authority_edits_its_search_only_terms() {
    let app = app();
    let ana = signed_in(&app).await;
    let form = body(
        send(
            &app,
            get("/equipe/acervo/autoridade/1/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-change="SearchTerms" data-error="search-terms""#));
    assert!(form.contains("Also find it by (search only)"));
    assert!(form.contains(r#"<input type="text" value="Machadinho""#));
    let token = page_token(&app, &ana).await;
    let post = |terms: &[&str]| {
        let json = format!(
            r#"{{"version": 1, "changes": [{{"SearchTerms": {}}}]}}"#,
            serde_json::to_string(terms).unwrap()
        );
        post_json(
            "/equipe/acervo/autoridade/1",
            Some(&ana),
            Some(&token),
            &json,
        )
    };
    let long = "a".repeat(201);
    let many: Vec<String> = (0..51).map(|n| format!("termo {n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    for refused in [&[long.as_str()][..], &many] {
        let answer = send(&app, post(refused)).await;
        assert_eq!(answer.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body(answer)
                .await
                .contains(r#""field":"search-terms","key":"edit-error-search-terms""#)
        );
    }
    // A name of the authority is refused with the name that already finds it.
    let name = body(send(&app, post(&["taken"])).await).await;
    assert!(name.contains(r#""field":"search-terms","key":"edit-error-search-term-name""#));
    assert!(name.contains("“taken” is already a name of this authority (Taken)"));
    // Repeats and blanks are dropped, so fifty distinct terms are saved.
    let mut fifty = many[..50].to_vec();
    fifty.extend(["TERMO  1", " "]);
    let saved = send(&app, post(&fifty)).await;
    assert_eq!(saved.status(), StatusCode::OK);
}

/// The authority's own identifiers, edited in its block (docs/specs/catalog/authorities.md,
/// items 65 to 67).
#[tokio::test]
async fn the_block_of_an_authority_edits_its_own_identifiers() {
    let app = app();
    let ana = signed_in(&app).await;
    let path = "/equipe/acervo/autoridade/1/campos";
    let form = body(send(&app, get(path, Some(&ana), None)).await).await;
    assert!(form.contains(r#"data-change="Identifiers" data-error="identifiers""#));
    assert!(form.contains("Identifiers in other databases"));
    assert!(form.contains(r#"<input type="text" value="http://viaf.org/viaf/49225309""#));
    let token = page_token(&app, &ana).await;
    let post = |values: &[String]| {
        let json = format!(
            r#"{{"version": 1, "changes": [{{"Identifiers": {}}}]}}"#,
            serde_json::to_string(values).unwrap()
        );
        post_json(
            "/equipe/acervo/autoridade/1",
            Some(&ana),
            Some(&token),
            &json,
        )
    };
    let refused = send(&app, post(&["12".to_owned()])).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let refused = body(refused).await;
    assert!(refused.contains(r#""field":"identifiers","key":"edit-error-identifier""#));
    assert!(refused.contains("“12” is not an identifier this field can read"));
    let many: Vec<String> = (0..51).map(|n| format!("Q{n}")).collect();
    let refused = body(send(&app, post(&many)).await).await;
    assert!(refused.contains(r#""field":"identifiers","key":"edit-error-identifiers""#));
    let saved = send(&app, post(&many[..50])).await;
    assert_eq!(saved.status(), StatusCode::OK);
}
