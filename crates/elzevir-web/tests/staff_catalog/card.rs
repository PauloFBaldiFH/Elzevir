// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog card and reference dialog (docs/specs/catalog/catalog-card.md).

use super::*;

#[tokio::test]
async fn the_dialog_shows_the_instance_s_card_and_reference() {
    let app = app();
    let uri = "/equipe/acervo/instancia/10/ficha";
    assert_eq!(
        send(&app, get(uri, None, None)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let session = signed_in(&app).await;
    // The toolbar button opens it for the family's Instance, and each Instance's menu for
    // its own.
    let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(page.contains(r#"data-action="card-dialog" data-from="10""#));
    assert!(page.contains(r#"data-action="card-dialog" data-instance="10""#));
    assert!(page.contains(r#"<dialog class="card-dialog" aria-labelledby="card-dialog-title">"#));
    assert!(!page.contains(r#"disabled title="Coming soon"><svg class="badge-icon" aria-hidden="true" focusable="false"><use href="/static/elzevir-icons.svg#circ-slip">"#));

    let dialog = body(send(&app, get(uri, Some(&session), None)).await).await;
    assert!(dialog.contains(r#"<h2 id="card-dialog-title">Catalog card and reference</h2>"#));
    assert!(
        dialog.contains(r#"<p class="catalog-card-body">Dom Casmurro"#),
        "{dialog}"
    );
    assert!(dialog.contains("<strong>Dom Casmurro</strong>"), "{dialog}");
    assert!(dialog.contains(r#"href="/equipe/acervo/instancia/10/ficha.pdf""#));
    assert!(dialog.contains(r#"href="/equipe/acervo/instancia/10/citacao?format=ris""#));
    let missing = send(
        &app,
        get("/equipe/acervo/instancia/20/ficha", Some(&session), None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_card_is_printed_as_a_pdf() {
    let uri = "/equipe/acervo/instancia/10/ficha.pdf";
    let without = app();
    let session = signed_in(&without).await;
    assert_eq!(
        send(&without, get(uri, Some(&session), None))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let app = router(state(Arc::new(common::Editor::default())).with_printer(Arc::new(Labels)));
    assert_eq!(
        send(&app, get(uri, None, None)).await.status(),
        StatusCode::SEE_OTHER
    );
    let session = signed_in(&app).await;
    let pdf = send(&app, get(uri, Some(&session), None)).await;
    assert_eq!(pdf.status(), StatusCode::OK);
    assert_eq!(pdf.headers()[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(
        pdf.headers()[header::CONTENT_DISPOSITION],
        r#"inline; filename="ficha-10.pdf""#
    );
    assert!(body(pdf).await.starts_with("%PDF-\nDom Casmurro"));
    let missing = send(
        &app,
        get(
            "/equipe/acervo/instancia/20/ficha.pdf",
            Some(&session),
            None,
        ),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_librarian_who_made_the_card_is_named_under_it() {
    let uri = "/equipe/acervo/instancia/10/ficha";
    // Without a cataloguer the dialog asks for one, and the card has no line.
    let app = app();
    let session = signed_in(&app).await;
    let dialog = body(send(&app, get(uri, Some(&session), None)).await).await;
    assert!(!dialog.contains("catalog-card-by"), "{dialog}");
    assert!(
        dialog.contains(r#"<p class="card-notice" role="note">Set the name and CRB registration"#)
    );

    let named = |registration: Option<&str>| WebConfig {
        cataloguer: elzevir_app::citation::Cataloguer::of(Some("Maria Fictícia"), registration)
            .unwrap(),
        ..WebConfig::default()
    };
    let editor = Arc::new(common::Editor::default());
    let app = router(state_with_hits(
        Arc::clone(&editor),
        vec![family(1, "Dom Casmurro", true)],
        vec![hit(2)],
        named(Some("CRB-9/0000")),
    ));
    let session = signed_in(&app).await;
    let dialog = body(send(&app, get(uri, Some(&session), None)).await).await;
    let line = "Catalog card prepared by Maria Fictícia – CRB-9/0000";
    assert!(
        dialog.contains(
            r#"<p class="catalog-card-by">Catalog card prepared by Maria Fictícia – <span>CRB-9/0000</span></p>"#
        ),
        "{dialog}"
    );
    assert!(!dialog.contains("card-notice"));
    // "Copy text" ends with it.
    assert!(dialog.contains(&format!("\n\n{line}\"")), "{dialog}");

    // A name without a registration is printed alone, and the dialog still asks.
    let app = router(state_with_hits(
        editor,
        vec![family(1, "Dom Casmurro", true)],
        vec![hit(2)],
        named(None),
    ));
    let session = signed_in(&app).await;
    let dialog = body(send(&app, get(uri, Some(&session), None)).await).await;
    assert!(
        dialog
            .contains(r#"<p class="catalog-card-by">Catalog card prepared by Maria Fictícia</p>"#)
    );
    assert!(dialog.contains("card-notice"));
}
