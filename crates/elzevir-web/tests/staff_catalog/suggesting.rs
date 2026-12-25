// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority component of the form (docs/specs/catalog/editing.md, items 41 to 45
//! and 51 to 54).

use elzevir_app::catalog::WorkChange;
use elzevir_domain::catalog::AgentId;

use super::*;

async fn read(app: &Router, session: &str, uri: &str) -> String {
    body(send(app, get(uri, Some(session), None)).await).await
}

#[tokio::test]
async fn the_list_ends_with_creating_the_typed_name_as_the_row_s_kind() {
    let app = app();
    let ana = signed_in(&app).await;
    let typed = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/agentes?q=ass&kind=person",
    )
    .await;
    assert!(typed.ends_with(
        r#"{"heading":"ass","kind":"person","detail":"Create “ass” as person","create":true}]"#
    ));
    assert!(typed.starts_with(r#"[{"id":1,"#));
    // The typed name is already one of that kind: nothing to create.
    let exact = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/agentes?q=Assun%C3%A7%C3%A3o%2C%20Maria&kind=person",
    )
    .await;
    assert!(!exact.contains("create"), "{exact}");
    // Of another kind, it is another entity.
    let other = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/agentes?q=Assun%C3%A7%C3%A3o%2C%20Maria&kind=organization",
    )
    .await;
    assert!(other.contains(r#""detail":"Create “Assunção, Maria” as organization","create":true"#));
    // Nothing found still offers it; an unknown kind or none does not.
    let none = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/assuntos?q=Contos&kind=topic",
    )
    .await;
    assert_eq!(
        none,
        r#"[{"heading":"Contos","kind":"topic","detail":"Create “Contos” as topic","create":true}]"#
    );
    let unknown = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/assuntos?q=Contos&kind=x",
    )
    .await;
    assert_eq!(unknown, "[]");
    let short = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/assuntos?q=C&kind=topic",
    )
    .await;
    assert_eq!(short, "[]");
}

#[tokio::test]
async fn the_relator_cells_offer_the_lc_relators() {
    let app = app();
    let anonymous = send(&app, get("/equipe/acervo/relatores", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let ana = signed_in(&app).await;
    let list = read(&app, &ana, "/equipe/acervo/relatores").await;
    assert!(list.starts_with(r#"<datalist id="lc-relators">"#));
    assert!(list.contains(r#"<option value="aut">author</option>"#));
    assert!(list.contains(r#"<option value="ill">illustrator</option>"#));
    // Deprecated relators are read, never offered.
    assert!(!list.contains(r#"value="aui""#));
    // The form's relator cells name it, and each row keeps the entity chosen.
    let form = read(&app, &ana, "/equipe/acervo/instancia/10/campos?level=work").await;
    assert!(form.contains(r#"data-name="role" list="lc-relators""#));
    assert!(
        form.contains(r#"<input type="hidden" data-name="authority" data-type="number" value="">"#)
    );
}

#[tokio::test]
async fn an_edit_carries_the_chosen_agent_to_the_command() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let edit = r#"{"version": 1, "changes": [{"Contributions": [{"heading": "Assis, Machado de, 1839-1908",
        "kind": "person", "role": "aut", "primary": true, "authority": 1},
        {"heading": "Candido, Antonio", "kind": "person", "role": null, "primary": false, "authority": null}]}]}"#;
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
    let WorkChange::Contributions(rows) = &update.changes[0] else {
        panic!("not the contributions");
    };
    assert_eq!(rows[0].authority, Some(AgentId(1)));
    assert_eq!(rows[1].authority, None);
}

#[tokio::test]
async fn an_edit_carries_the_kind_of_every_subdivision() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let edit = r#"{"version": 1, "changes": [{"Subjects": [{"heading": "Contos -- Brasil -- Século XX",
        "kind": "topic", "thesaurus": null, "subdivisions": ["place", "temporal"], "authority": null}]}]}"#;
    let accepted = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), edit),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::Work(update))) = edits.last() else {
            panic!("not a Work edit");
        };
        let WorkChange::Subjects(rows) = &update.changes[0] else {
            panic!("not the subjects");
        };
        assert_eq!(
            rows[0].subdivisions,
            [
                elzevir_domain::catalog::SubjectKind::Place,
                elzevir_domain::catalog::SubjectKind::Temporal
            ]
        );
    }
    // A kind for each subdivision, and one a subdivision can have.
    let wrong = r#"{"version": 1, "changes": [{"Subjects": [{"heading": "Contos -- Brasil",
        "kind": "topic", "thesaurus": null, "subdivisions": ["place", "temporal"]}]}]}"#;
    let refused = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), wrong),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(refused).await.contains(
        r#""field":"subjects","key":"edit-error-subdivision-kind","message":"Each subdivision is a topic, a place, a period or a genre/form.""#
    ));
}

#[tokio::test]
async fn with_authority_sources_the_list_ends_with_searching_them() {
    // Without a source there is nothing to search: no entry, no box to clone.
    let plain = app();
    let ana = signed_in(&plain).await;
    let typed = read(
        &plain,
        &ana,
        "/equipe/acervo/sugestoes/agentes?q=Portinari&kind=person",
    )
    .await;
    assert!(!typed.contains("sources"), "{typed}");
    let page = read(&plain, &ana, "/equipe/acervo").await;
    assert!(!page.contains(r#"<template id="row-sources">"#));

    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_authority_sources(Arc::new(authority_form::Authorities)));
    let ana = signed_in(&app).await;
    let typed = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/agentes?q=Portinari&kind=person",
    )
    .await;
    assert!(typed.ends_with(
        r#"{"heading":"Portinari","kind":"person","detail":"Create “Portinari” as person","create":true},{"heading":"Portinari","kind":"person","detail":"Search “Portinari” in the authority sources","sources":true}]"#
    ), "{typed}");
    let subject = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/assuntos?q=Contos&kind=topic",
    )
    .await;
    assert!(subject.ends_with(
        r#"{"heading":"Contos","kind":"topic","detail":"Search “Contos” in the authority sources","sources":true}]"#
    ), "{subject}");
    // Without a kind the row cannot say what to search for.
    let unknown = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/assuntos?q=Contos&kind=x",
    )
    .await;
    assert_eq!(unknown, "[]");
    let short = read(
        &app,
        &ana,
        "/equipe/acervo/sugestoes/assuntos?q=C&kind=topic",
    )
    .await;
    assert_eq!(short, "[]");
    // The page holds one box per source for the rows to clone, and the rows a cell for
    // the approved record's number.
    let page = read(&app, &ana, "/equipe/acervo").await;
    assert!(page.contains(r#"<template id="row-sources">"#));
    assert!(page.contains(
        r#"<li class="draft-source" data-server="0">
        <h4 class="draft-source-name">Nomes</h4>"#
    ));
    let form = read(&app, &ana, "/equipe/acervo/instancia/10/campos?level=work").await;
    assert!(
        form.contains(
            r#"<input type="hidden" data-name="identifiers" data-type="links" value="">"#
        )
    );
}

#[tokio::test]
async fn an_edit_carries_the_approved_control_number() {
    use elzevir_domain::catalog::AuthorityLinkKind;

    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let edit = r#"{"version": 1, "changes": [{"Contributions": [{"heading": "Portinari, Candido, 1903-1962",
        "kind": "person", "role": "ill", "primary": false, "authority": null,
        "identifiers": [{"kind": "authority_record", "value": " (XX-Ex)n  00000003 "}]}]}]}"#;
    let accepted = send(
        &app,
        post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), edit),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::Work(update))) = edits.last() else {
            panic!("not a Work edit");
        };
        let WorkChange::Contributions(rows) = &update.changes[0] else {
            panic!("not the contributions");
        };
        assert_eq!(rows[0].identifiers.len(), 1);
        assert_eq!(
            rows[0].identifiers[0].kind,
            AuthorityLinkKind::AuthorityRecord
        );
        assert_eq!(rows[0].identifiers[0].value, "(XX-Ex)n  00000003");
    }
    // A number longer than any control number is refused, and so is an empty one.
    let long = "9".repeat(257);
    for value in [long.as_str(), "  "] {
        let wrong = format!(
            r#"{{"version": 1, "changes": [{{"Subjects": [{{"heading": "Contos", "kind": "topic",
            "thesaurus": null, "identifiers": [{{"kind": "authority_record", "value": "{value}"}}]}}]}}]}}"#
        );
        let refused = send(
            &app,
            post_json("/equipe/acervo/obra/1", Some(&ana), Some(&token), &wrong),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body(refused).await.contains(
            r#""field":"subjects","key":"edit-error-authority-link","message":"The control number of an approved authority record is empty or longer than 256 characters.""#
        ));
    }
}
