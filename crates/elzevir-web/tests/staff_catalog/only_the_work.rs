// SPDX-License-Identifier: GPL-3.0-or-later
//! Bringing only the Work of a record found elsewhere
//! (docs/specs/catalog/copy-cataloging.md, items 27e and 30).

use super::*;

#[tokio::test]
async fn only_the_work_of_a_draft_is_filled_in_and_stored() {
    let (app, editor) = station_app();
    let ana = signed_in(&app).await;
    let key = draft_key(&app, &ana).await;
    let uri = format!("/equipe/acervo/nova?rascunho={key}&so=obra");
    let form = body(send(&app, get(&uri, Some(&ana), None)).await).await;
    assert!(form.contains(r#"data-create="work""#), "{form}");
    assert!(form.contains(r#"value="Dom Casmurro""#), "{form}");
    assert!(form.contains("no Instance yet"), "{form}");
    // Neither the block of the Instance nor its Items.
    assert!(!form.contains(r#"data-part="instance""#), "{form}");
    assert!(!form.contains("draft-items"), "{form}");

    let token = page_token(&app, &ana).await;
    let create = async |body: &str| {
        let request = post_json("/equipe/acervo/obras", Some(&ana), Some(&token), body);
        send(&app, request).await
    };
    let work = format!(
        r#"{{"changes": [{{"Title": "Dom Casmurro"}}, {{"Classes": [{{"class": "Text"}}]}}], "draft": "{key}"}}"#
    );
    let created = create(&work).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(
        body(created).await,
        r#"{"family":"/equipe/acervo?at=w2#f-w2"}"#
    );
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::NewWork(record))) = edits.last() else {
            panic!("no new Work");
        };
        assert_eq!(record.work_title, "Dom Casmurro");
        assert_eq!(record.instance.origin.as_deref(), Some("sru:Exemplo"));
        assert!(record.source.is_some());
    }
    // A Work without a title, and a draft that expired, are refused.
    let untitled = create(r#"{"changes": []}"#).await;
    assert_eq!(untitled.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let expired = create(&work.replace(&key, "nope")).await;
    assert_eq!(expired.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(editor.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn creating_only_a_work_needs_an_editor() {
    let (app, editor) = station_app();
    let request = post_json("/equipe/acervo/obras", None, None, r#"{"changes": []}"#);
    let refused = send(&app, request).await;
    assert!(!refused.status().is_success());
    assert!(editor.0.lock().unwrap().is_empty());
}
