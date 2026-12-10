// SPDX-License-Identifier: GPL-3.0-or-later
//! The Work's classifications as rows of the form (docs/specs/catalog/editing.md,
//! items 49 and 50).

use elzevir_app::catalog::WorkChange;
use elzevir_domain::statement::Value;

use super::*;

#[tokio::test]
async fn classification_rows_store_the_main_number_and_the_edition_of_the_ddc() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let edit = r#"{"version": 1, "changes": [{"Classifications": [
        {"number": "869.3", "scheme": "ddc", "edition": "23", "version": "full", "kept": ""},
        {"number": "821.134.3", "scheme": "udc", "edition": "", "version": "", "kept": ""},
        {"number": "", "scheme": "ddc", "edition": "", "version": "", "kept": ""}]}]}"#;
    let accepted = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), edit),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let edits = editor.0.lock().unwrap();
    let Some((_, Edit::Work(update))) = edits.last() else {
        panic!("not a Work edit");
    };
    assert_eq!(
        update.changes[0],
        WorkChange::Classification {
            number: Some("869.3".to_owned()),
            scheme: Some("ddc".to_owned())
        }
    );
    let WorkChange::Statements {
        property,
        statements,
    } = &update.changes[1]
    else {
        panic!("not the classification statements");
    };
    assert_eq!(property, "classification");
    // The rest of the main one (its edition, full) and the UDC; the empty row is nothing.
    let classes: Vec<&str> = statements
        .iter()
        .map(|s| match &s.value {
            Value::Resource(resource) => resource.class.as_str(),
            _ => "",
        })
        .collect();
    assert_eq!(classes, ["ClassificationDdc", "ClassificationUdc"]);
}

#[tokio::test]
async fn a_version_outside_the_list_is_refused() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let edit = r#"{"version": 1, "changes": [{"Classifications": [
        {"number": "869.3", "scheme": "ddc", "version": "short"}]}]}"#;
    let refused = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), edit),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(refused)
            .await
            .contains(r#""field":"classification","key":"edit-error-classification""#)
    );
}
