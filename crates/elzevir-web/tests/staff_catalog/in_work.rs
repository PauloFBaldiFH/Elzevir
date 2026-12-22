// SPDX-License-Identifier: GPL-3.0-or-later
//! Correcting a name in one Work only, from the authority's block
//! (docs/specs/catalog/authorities.md, items 49 to 54).

use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedWork};
use elzevir_domain::catalog::{AgentId, SubjectId};

use super::*;

#[tokio::test]
async fn a_name_is_corrected_in_the_work_chosen_in_the_dialog() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let block = body(
        send(
            &app,
            get("/equipe/acervo/autoridade/1/campos", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(block.contains(
        r#"data-action="name-in-work" data-in-work="/equipe/acervo/autoridade/1/so-esta-obra">Correct in one Work only…"#
    ));

    // Two Works name the agent: none is chosen, and the button waits for one.
    let uri = "/equipe/acervo/autoridade/1/so-esta-obra";
    let both = body(send(&app, get(&format!("{uri}?obras=1,2,3"), Some(&ana), None)).await).await;
    assert!(both.contains(&format!(r#"data-endpoint="{uri}""#)));
    assert!(both.contains(r#"<input type="radio" name="work" value="1" data-version="1">"#));
    assert!(both.contains("main entry, author · Work 1"));
    assert!(both.contains(r#"name="heading" value="Assis, Machado de, 1839-1908""#));
    assert!(both.contains(r#"<button type="button" class="move-confirm" disabled>"#));
    assert!(both.contains("The current authority and the other Works that name it do not change."));

    // One Work and a name already typed in the block, escaped.
    let one = format!("{uri}?obras=1&nome=Assis%20%3Cb%3E");
    let one = body(send(&app, get(&one, Some(&ana), None)).await).await;
    assert!(one.contains(r#"data-version="1" checked>"#));
    assert!(!one.contains("Assis <b>"));
    assert!(one.contains("required autofocus>"));

    let none = body(send(&app, get(&format!("{uri}?obras=7"), Some(&ana), None)).await).await;
    assert!(none.contains("No Work of this family names this authority any more."));
    let gone = "/equipe/acervo/autoridade/9/so-esta-obra?obras=1";
    let gone = send(&app, get(gone, Some(&ana), None)).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let named = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            Some(&token),
            r#"{"work": 1, "version": 1, "heading": " Assis, Joaquim "}"#,
        ),
    )
    .await;
    assert_eq!(named.status(), StatusCode::OK);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::NameInWork(change)))
            if change.authority == LinkedAuthority::Agent(AgentId(1))
                && change.work == UnlinkedWork { work: WorkId(1), version: 1 }
                && change.heading == "Assis, Joaquim"
    ));
}

#[tokio::test]
async fn a_name_refused_for_one_work_is_answered_in_words() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let uri = "/equipe/acervo/assunto/1/so-esta-obra";
    let post = |heading: &str, version: i64| {
        let json = format!(r#"{{"work": 2, "version": {version}, "heading": "{heading}"}}"#);
        post_json(uri, Some(&ana), Some(&token), &json)
    };
    for (heading, words) in [
        ("  ", "heading"),
        (
            "Assis, Machado de, 1839-1908",
            "add what tells them apart, such as their dates.",
        ),
        ("Smith, John", "More than one authority has this name"),
    ] {
        let refused = send(&app, post(heading, 1)).await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let refused = body(refused).await;
        assert!(refused.contains(words), "{refused}");
    }
    let stale = send(&app, post("Romance", 0)).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let named = send(&app, post("Romance", 1)).await;
    assert_eq!(named.status(), StatusCode::OK);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::NameInWork(change)))
            if change.authority == LinkedAuthority::Subject(SubjectId(1))
    ));
}

#[tokio::test]
async fn readers_cannot_correct_a_name_in_one_work() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    for class in ["autoridade", "assunto"] {
        let uri = format!("/equipe/acervo/{class}/1/so-esta-obra");
        let dialog = send(&app, get(&format!("{uri}?obras=1"), Some(&bia), None)).await;
        assert_eq!(dialog.status(), StatusCode::FORBIDDEN);
        let token = page_token(&app, &bia).await;
        let command = r#"{"work": 1, "version": 1, "heading": "Assis"}"#;
        let named = send(&app, post_json(&uri, Some(&bia), Some(&token), command)).await;
        assert_eq!(named.status(), StatusCode::FORBIDDEN);
        let nobody = send(&app, get(&format!("{uri}?obras=1"), None, None)).await;
        assert_ne!(nobody.status(), StatusCode::OK);
    }
}
