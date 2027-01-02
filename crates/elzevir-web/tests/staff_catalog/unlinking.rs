// SPDX-License-Identifier: GPL-3.0-or-later
//! Unlinking an authority from Works on the canvas (docs/specs/catalog/authorities.md,
//! items 17 to 27).

use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedEdition, UnlinkedWork};
use elzevir_domain::catalog::{AgentId, SubjectId};

use super::*;

#[tokio::test]
async fn an_agent_is_unlinked_from_the_works_checked_in_its_dialog() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(
        r#"data-action="unlink-authority" data-unlink="/equipe/acervo/autoridade/1/desvincular""#
    ));

    // Two Works name the agent: none is checked, and "Unlink" waits for one.
    let uri = "/equipe/acervo/autoridade/1/desvincular";
    let both = body(send(&app, get(&format!("{uri}?obras=1,2,3"), Some(&ana), None)).await).await;
    assert!(both.contains(r#"data-endpoint="/equipe/acervo/autoridade/1/desvincular""#));
    assert!(both.contains("Assis, Machado de, 1839-1908"));
    assert!(both.contains("Unlink from where?"));
    assert!(both.contains(
        r#"<input type="checkbox" name="work" value="1" data-version="1" data-main="1">"#
    ));
    assert!(both.contains("main entry, author · Work 1 · 2 records"));
    assert!(both.contains(r#"<input type="checkbox" name="work" value="2" data-version="1">"#));
    assert!(both.contains("illustrator · Work 2"));
    assert!(both.contains(r#"<p class="unlink-main" hidden>"#));
    assert!(both.contains(r#"<button type="button" class="move-confirm" disabled>"#));

    // One Work: it is checked, and its main entry is announced.
    let one = body(send(&app, get(&format!("{uri}?obras=1"), Some(&ana), None)).await).await;
    assert!(one.contains(r#"data-main="1" checked>"#));
    assert!(one.contains(r#"<p class="unlink-main">The Work loses its main entry"#));
    assert!(one.contains(r#"<button type="button" class="move-confirm" autofocus>"#));

    // No Work sent names it.
    let none = body(send(&app, get(&format!("{uri}?obras=7,x"), Some(&ana), None)).await).await;
    assert!(none.contains("No Work of this family names this authority any more."));
    assert!(!none.contains("type=\"checkbox\""));
    let gone = send(
        &app,
        get(
            "/equipe/acervo/autoridade/9/desvincular?obras=1",
            Some(&ana),
            None,
        ),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let unlinked = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"works": [{"work": 1, "version": 1}, {"work": 2, "version": 1}]}"#,
        ),
    )
    .await;
    assert_eq!(unlinked.status(), StatusCode::OK);
    assert_eq!(body(unlinked).await, r#"{"works":2,"editions":0}"#);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::Unlink(unlink)))
            if unlink.authority == LinkedAuthority::Agent(AgentId(1))
                && unlink.works == vec![
                    UnlinkedWork { work: WorkId(1), version: 1 },
                    UnlinkedWork { work: WorkId(2), version: 1 },
                ]
    ));
}

/// Item 95: an agent only an edition names has the edition to unlink, and no Work.
#[tokio::test]
async fn an_agent_is_unlinked_from_one_edition() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let uri = "/equipe/acervo/autoridade/3/desvincular";
    let dialog = body(send(&app, get(&format!("{uri}?obras=1"), Some(&ana), None)).await).await;
    assert!(!dialog.contains(r#"name="work""#));
    assert!(dialog.contains(r#"name="edition" value="10" data-version="4" checked>"#));
    assert!(dialog.contains("Only the edition"));
    assert!(dialog.contains("2nd ed., 1900"));
    assert!(dialog.contains("translator"));

    let token = page_token(&app, &ana).await;
    let unlinked = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"works": [], "editions": [{"instance": 10, "version": 4}]}"#,
        ),
    )
    .await;
    assert_eq!(unlinked.status(), StatusCode::OK);
    assert_eq!(body(unlinked).await, r#"{"works":0,"editions":1}"#);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::Unlink(unlink)))
            if unlink.works.is_empty()
                && unlink.editions == vec![UnlinkedEdition { instance: InstanceId(10), version: 4 }]
    ));
}

#[tokio::test]
async fn a_subject_is_unlinked_and_refusals_are_answered_in_words() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let uri = "/equipe/acervo/assunto/1/desvincular";
    let dialog = body(send(&app, get(&format!("{uri}?obras=2"), Some(&ana), None)).await).await;
    assert!(dialog.contains("Romance brasileiro"));
    assert!(dialog.contains("subject · Work 2"));
    assert!(!dialog.contains("data-main"));

    let token = page_token(&app, &ana).await;
    let post = |json: &'static str| post_json(uri, Some(&ana), Some(&token), json);
    let unlinked = send(&app, post(r#"{"works": [{"work": 2, "version": 1}]}"#)).await;
    assert_eq!(unlinked.status(), StatusCode::OK);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::Unlink(unlink)))
            if unlink.authority == LinkedAuthority::Subject(SubjectId(1))
    ));

    let stale = send(&app, post(r#"{"works": [{"work": 2, "version": 0}]}"#)).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let nothing = send(&app, post(r#"{"works": []}"#)).await;
    assert_eq!(nothing.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(nothing).await.contains("Choose a Work or an edition."));
    let not_linked = send(&app, post(r#"{"works": [{"work": 5, "version": 1}]}"#)).await;
    assert_eq!(not_linked.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(not_linked)
            .await
            .contains("A Work or an edition no longer names this authority. Reload the page.")
    );
    let many = (1..=65)
        .map(|n| format!(r#"{{"work": {n}, "version": 1}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let too_many = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            &format!(r#"{{"works": [{many}]}}"#),
        ),
    )
    .await;
    assert_eq!(too_many.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn readers_cannot_unlink_an_authority() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!page.contains(r#"data-action="unlink-authority""#));
    for uri in [
        "/equipe/acervo/autoridade/1/desvincular?obras=1",
        "/equipe/acervo/assunto/1/desvincular?obras=1",
    ] {
        let refused = send(&app, get(uri, Some(&bia), None)).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    let token = page_token(&app, &bia).await;
    let unlinked = send(
        &app,
        post_json(
            "/equipe/acervo/autoridade/1/desvincular",
            Some(&bia),
            Some(&token),
            r#"{"works": [{"work": 1, "version": 1}]}"#,
        ),
    )
    .await;
    assert_eq!(unlinked.status(), StatusCode::FORBIDDEN);
    // No session: the sign-in page.
    let anonymous = send(
        &app,
        get(
            "/equipe/acervo/autoridade/1/desvincular?obras=1",
            None,
            None,
        ),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
}
