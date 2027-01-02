// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of an authority, and the one that makes an authority
//! (docs/specs/catalog/authorities.md, items 105 to 111).

use elzevir_app::author_facts::FactKind;
use elzevir_app::authority_page::{AuthorityNote, AuthorityText};
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::catalog::SubjectKind;

use super::*;

const NEW: &str = "/equipe/acervo/autoridades/nova";
const PERSON: &str = "/equipe/acervo/autoridade/5/ficha";
const TOPIC: &str = "/equipe/acervo/assunto/4/ficha";

async fn shown(app: &Router, path: &str, who: &str) -> String {
    let response = send(app, get(path, Some(who), None)).await;
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    body(response).await
}

#[tokio::test]
async fn the_pages_need_a_session_and_the_cataloguing_permission() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let token = page_token(&app, &bia).await;
    for path in [NEW, PERSON, TOPIC] {
        let anonymous = send(&app, get(path, None, None)).await;
        assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
        let refused = send(&app, get(path, Some(&bia), None)).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        let form = format!("csrf={token}&version=1&classe=person&nome=X");
        let refused = send(&app, post_form(path, Some(&bia), &form)).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }
    let ana = signed_in(&app).await;
    let missing = get("/equipe/acervo/autoridade/99/ficha", Some(&ana), None);
    assert_eq!(send(&app, missing).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_page_shows_what_the_library_wrote_and_apart_what_the_record_says() {
    let app = app();
    let ana = signed_in(&app).await;
    let person = shown(&app, PERSON, &ana).await;
    assert!(person.contains("<h1>"));
    assert!(person.contains(">Botelho, A.</textarea>"), "{person}");
    assert!(
        person.contains("Conferir &#60;a data&#62;</textarea>"),
        "{person}"
    );
    assert!(person.contains("From the imported record"));
    assert!(person.contains("<dd>Aninha</dd>"));
    assert!(person.contains("<dd>Capa fictícia</dd>"));
    // No Work uses it: the name is corrected here. A person has facts.
    assert!(person.contains(r#"name="nome" value="Botelho, Ana""#));
    assert!(person.contains(r#"name="occupation""#));

    let topic = shown(&app, TOPIC, &ana).await;
    assert!(topic.contains("2 Works"));
    assert!(!topic.contains(r#"name="nome""#));
    assert!(!topic.contains(r#"name="occupation""#));
    assert!(!topic.contains("From the imported record"));
}

#[tokio::test]
async fn a_new_authority_is_sent_whole_and_opens_its_page() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = shown(&app, &format!("{NEW}?nome=Botelho"), &ana).await;
    assert!(page.contains(r#"name="nome" value="Botelho""#));
    let token = page_token(&app, &ana).await;
    let form = format!(
        "csrf={token}&classe=person&nome=+Botelho,++Ana&tesauro=&variants=Botelho,+A.%0D%0A%0D%0AAninha\
         &source=Capa&occupation=Escritora"
    );
    let saved = send(&app, post_form(NEW, Some(&ana), &form)).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        saved.headers()[header::LOCATION],
        format!("{PERSON}?salvo=1")
    );
    let note = |kind, text: &str| AuthorityNote {
        kind,
        text: text.to_owned(),
    };
    let (_, edit) = editor.0.lock().unwrap().last().cloned().unwrap();
    let Edit::MakeAuthority(new) = edit else {
        panic!("{edit:?}")
    };
    assert_eq!(new.kind, SubjectKind::Person);
    assert_eq!(new.heading, "Botelho, Ana");
    assert_eq!(
        new.text,
        AuthorityText {
            variants: vec!["Botelho, A.".to_owned(), "Aninha".to_owned()],
            notes: vec![
                note(AuthorityNoteKind::Source, "Capa"),
                note(AuthorityNoteKind::Fact(FactKind::Occupation), "Escritora"),
            ],
        }
    );
}

#[tokio::test]
async fn a_refusal_keeps_what_was_typed_and_says_why() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    for (form, said) in [
        (
            "classe=person&nome=",
            "The authorized name cannot be empty.",
        ),
        ("classe=x&nome=Ana", "choose the class"),
        (
            "classe=person&nome=Ana&tesauro=lcsh",
            "only a subject has a thesaurus",
        ),
        (
            "classe=topic&nome=Pontes&occupation=Algo",
            "this class has no",
        ),
    ] {
        let form = format!("csrf={token}&{form}&staff=O+que+digitei");
        let refused = send(&app, post_form(NEW, Some(&ana), &form)).await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let page = body(refused).await;
        assert!(page.contains(said), "{said}: {page}");
        assert!(page.contains(">O que digitei</textarea>"));
        assert!(page.contains(r#"data-leave-warning="typed""#));
    }
    assert!(editor.0.lock().unwrap().is_empty());

    let form = format!("csrf={token}&classe=person&nome=Cardoso,+Rui");
    let conflict = send(&app, post_form(NEW, Some(&ana), &form)).await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert!(
        body(conflict)
            .await
            .contains(r#"href="/equipe/acervo/autoridade/7/ficha""#)
    );
    let wrong = send(&app, post_form(NEW, Some(&ana), "csrf=x&nome=A")).await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_page_somebody_saved_meanwhile_is_not_overwritten() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let form = format!("csrf={token}&version=0&nome=Botelho,+Ana&staff=Minha+nota");
    let stale = send(&app, post_form(PERSON, Some(&ana), &form)).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let page = body(stale).await;
    assert!(page.contains("someone changed this authority meanwhile"));
    assert!(page.contains(">Minha nota</textarea>"));
    // Saving again carries the version now read.
    assert!(page.contains(r#"name="version" value="1""#));

    let form = form.replace("version=0", "version=1");
    let saved = send(&app, post_form(PERSON, Some(&ana), &form)).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    let (_, edit) = editor.0.lock().unwrap().last().cloned().unwrap();
    let Edit::DescribeAuthority(written) = edit else {
        panic!("{edit:?}")
    };
    // A name that did not change is not sent as a correction.
    assert_eq!(written.heading, None);
    assert!(
        send(
            &app,
            post_form(PERSON, Some(&ana), &format!("csrf={token}"))
        )
        .await
        .status()
        .is_client_error()
    );
}

#[tokio::test]
async fn the_unused_ones_lead_to_their_page() {
    let app = app();
    let ana = signed_in(&app).await;
    let unused = shown(&app, "/equipe/acervo/autoridades/sem-uso", &ana).await;
    assert!(unused.contains(&format!(r#"href="{PERSON}""#)));
    assert!(unused.contains(&format!(r#"href="{TOPIC}""#)));
}
