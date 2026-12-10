// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works dialog of an authority (docs/specs/catalog/authorities.md, items 28 to 32).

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
