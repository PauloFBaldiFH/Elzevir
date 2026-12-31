// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements of a nested resource as named lines (docs/specs/catalog/editing.md,
//! items 57 to 60).

use elzevir_app::catalog::WorkChange;
use elzevir_domain::statement::Value;

use super::*;

async fn read(app: &Router, session: &str, uri: &str) -> Response<Body> {
    send(app, get(uri, Some(session), None)).await
}

#[tokio::test]
async fn a_nested_resource_shows_one_named_line_per_detail_not_a_text_box() {
    let app = app();
    let ana = signed_in(&app).await;
    let form = body(read(&app, &ana, "/equipe/acervo/exemplar/3/campos").await).await;
    assert!(form.contains(
        r#"<div class="cell cell-details" data-name="details" data-type="details" data-class="Note">"#
    ));
    assert!(form.contains(r#"<div class="detail-line" data-depth="0" data-property="noteType">"#));
    assert!(form.contains(r#"<span class="detail-label" title="bf:noteType">Note type</span>"#));
    assert!(form.contains(r#"data-kind="literal" value="binding""#));
    assert!(form.contains(
        r#"data-action="detail-add" data-depth="0" data-class="Note">+ Detail</button>"#
    ));
    // The old box of "property: value" lines is gone.
    assert!(!form.contains("noteType: binding"));
    assert!(!form.contains(r#"<textarea class="cell cell-details""#));
}

#[tokio::test]
async fn the_detail_picker_offers_the_class_s_own_properties_then_the_general_ones() {
    let app = app();
    let anonymous = send(&app, get("/equipe/acervo/detalhes/Publication", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let ana = signed_in(&app).await;
    let unknown = read(&app, &ana, "/equipe/acervo/detalhes/Nonsense").await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    let picker = body(read(&app, &ana, "/equipe/acervo/detalhes/Title").await).await;
    assert!(picker.starts_with(r#"<select class="detail-pick""#));
    let at = |text: &str| {
        picker
            .find(text)
            .unwrap_or_else(|| panic!("{text} not in {picker}"))
    };
    let own = at(r#"<optgroup label="Title entity">"#);
    let anywhere = at(r#"<optgroup label="Of any resource">"#);
    let main_title = at(r#"<option value="mainTitle">"#);
    let date = at(r#"<option value="date">"#);
    assert!(own < main_title && main_title < anywhere && anywhere < date);
    // A class with no properties of its own offers only the general ones.
    let publication = body(read(&app, &ana, "/equipe/acervo/detalhes/Publication").await).await;
    assert_eq!(publication.matches("<optgroup").count(), 1);
    assert!(publication.contains(r#"<option value="place">Place</option>"#));
}

#[tokio::test]
async fn a_new_line_takes_the_field_its_property_s_value_needs() {
    let app = app();
    let anonymous = send(&app, get("/equipe/acervo/detalhe/date?depth=0", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let ana = signed_in(&app).await;
    let date = body(read(&app, &ana, "/equipe/acervo/detalhe/date?depth=1").await).await;
    assert!(date.contains(r#"<div class="detail-line" data-depth="1" data-property="date">"#));
    assert!(date.contains(r#"data-kind="literal" value="""#));
    // A resource line names its class and offers its own "+".
    let agent = body(read(&app, &ana, "/equipe/acervo/detalhe/agent?depth=0").await).await;
    assert!(
        agent.contains(r#"data-kind="named" data-class="Agent""#),
        "{agent}"
    );
    assert!(agent.contains(r#"data-action="detail-add" data-depth="1" data-class="Agent""#));
    let unknown = read(&app, &ana, "/equipe/acervo/detalhe/nonsense?depth=0").await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    // The store refuses a resource nested past its depth; the form does not offer one.
    let deep = read(&app, &ana, "/equipe/acervo/detalhe/date?depth=4").await;
    assert_eq!(deep.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_lines_are_saved_as_the_resource_s_statements_and_unknown_ones_refused() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    // An existing note keeps its class; its lines become its statements, nested ones
    // under the line above them.
    let lines = r#"{"version": 1, "changes": [{"Statements": {"property": "note", "rows": [
        {"text": "Lombada restaurada", "details": [
            {"property": "noteType", "value": {"Literal": {"text": "binding", "language": null}}},
            {"property": "agent", "value": {"Resource": {"class": "Agent", "label": "Ateliê Baldi",
                "statements": [{"property": "date", "value": {"Literal": {"text": "2020", "language": null}}}]}}}],
         "kept": "{\"Resource\":{\"class\":\"Note\",\"label\":\"Lombada\",\"statements\":[]}}"},
        {"text": "Nova", "details": [
            {"property": "noteType", "value": {"Literal": {"text": "general", "language": null}}}]}]}}]}"#;
    let saved = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), lines),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let stored = {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::Work(update))) = edits.last() else {
            panic!("not a Work edit");
        };
        let WorkChange::Statements { statements, .. } = &update.changes[0] else {
            panic!("not statements");
        };
        statements.clone()
    };
    let Value::Resource(kept) = &stored[0].value else {
        panic!("not a resource");
    };
    assert_eq!(kept.class, "Note");
    assert_eq!(kept.label.as_deref(), Some("Lombada restaurada"));
    assert_eq!(kept.statements.len(), 2);
    let Value::Resource(agent) = &kept.statements[1].value else {
        panic!("not a nested resource");
    };
    assert_eq!(agent.statements[0].property, "date");
    // A new row takes the class the property's range names.
    let Value::Resource(new) = &stored[1].value else {
        panic!("not a resource");
    };
    assert_eq!(new.class, "Note");
    let unknown = r#"{"version": 1, "changes": [{"Statements": {"property": "note", "rows": [
        {"text": "x", "details": [
            {"property": "nonsense", "value": {"Literal": {"text": "y", "language": null}}}]}]}}]}"#;
    let refused = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), unknown),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(refused)
            .await
            .contains(r#""field":"note","key":"edit-error-statement""#)
    );
}

/// The study's probe (BF-3) with its assertion inverted: the printer and the number of a
/// disc were always refused, with a message that said neither the row nor what was missing.
#[tokio::test]
async fn the_printer_and_the_number_of_a_disc_are_saved_and_a_refusal_names_its_row() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let rows = r#"{"version": 1, "changes": [
        {"Statements": {"property": "provisionActivity", "rows": [
            {"class": "Manufacture", "details": [
                {"property": "agent", "value": {"Resource": {"class": "Agent", "label": "Gráfica Fictícia", "statements": []}}}]}]}},
        {"Statements": {"property": "identifiedBy", "rows": [
            {"class": "Isrc", "text": "BR-ABC-12-00001"}]}}]}"#;
    let uri = "/equipe/acervo/instancia/10";
    let saved = send(&app, post_json(uri, Some(&ana), Some(&token), rows)).await;
    assert_eq!(saved.status(), StatusCode::OK);
    let refused = r#"{"version": 2, "changes": [
        {"Statements": {"property": "identifiedBy", "rows": [
            {"class": "Isrc", "text": "BR-ABC-12-00001"}, {"class": "", "text": "123"}]}}]}"#;
    let refused = send(&app, post_json(uri, Some(&ana), Some(&token), refused)).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let answer: serde_json::Value = serde_json::from_str(&body(refused).await).unwrap();
    assert_eq!(
        answer["errors"][0],
        serde_json::json!({
            "field": "identifiedBy", "key": "edit-error-row-class",
            "message": "Row 2: Choose the type.", "row": 1, "part": "Instance",
        })
    );
}
