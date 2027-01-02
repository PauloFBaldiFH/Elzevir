// SPDX-License-Identifier: GPL-3.0-or-later
//! What a MARC export leaves out, in the export menu and on its page
//! (docs/specs/catalog/marc-left-out.md, items 7 to 12).

use super::*;

const NOTE: &str = "/equipe/acervo/instancia/10/fora-do-marc";
const PAGE: &str = "/equipe/acervo/fora-do-marc";

#[tokio::test]
async fn the_export_menu_says_what_does_not_go_when_it_opens() {
    let app = app();
    let anonymous = send(&app, get(NOTE, None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let session = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
    assert!(listing.contains(
        r#"<details class="export-menu" data-left-out="/equipe/acervo/instancia/10/fora-do-marc">"#
    ));
    // Until the answer comes, and when it does not, the link to the page is there.
    assert!(listing.contains(
        r#"<li class="hint left-out-note" aria-live="polite"><a href="/equipe/acervo/fora-do-marc?instancia=10">"#
    ));
    assert!(
        listing.contains(r#"<a class="selection-left-out" href="/equipe/acervo/fora-do-marc">"#)
    );
    let note = body(send(&app, get(NOTE, Some(&session), None)).await).await;
    assert_eq!(note.matches("left-out-line").count(), 3, "{note}");
    assert!(note.contains("MARC21: does not take"), "{note}");
    // No code of the library and no number of its own (item 13a).
    assert!(note.contains("goes with no number of its own"), "{note}");
    assert!(
        note.contains(r#"href="/equipe/acervo/fora-do-marc?instancia=10&#38;format=unimarc""#)
            || note
                .contains(r#"href="/equipe/acervo/fora-do-marc?instancia=10&amp;format=unimarc""#),
        "{note}"
    );
    let missing = NOTE.replace("10", "999");
    let missing = send(&app, get(&missing, Some(&session), None)).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_page_lists_each_record_with_what_it_loses() {
    let app = app();
    let session = signed_in(&app).await;
    let one = format!("{PAGE}?instancia=10");
    let anonymous = send(&app, get(&one, None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    let page = body(send(&app, get(&one, Some(&session), None)).await).await;
    assert!(
        page.contains("This record has something that does not go."),
        "{page}"
    );
    assert!(
        page.contains("Dom Casmurro") && page.contains("Prêmio Fictício"),
        "{page}"
    );
    assert!(page.contains("1 record goes with no number"), "{page}");
    // The selection keeps its families from one format to the other.
    let some = format!("{PAGE}?format=unimarc&head=w1&head=w2");
    let page = body(send(&app, get(&some, Some(&session), None)).await).await;
    assert!(
        page.contains(r#"aria-current="page">UNIMARC</a>"#),
        "{page}"
    );
    assert!(page.contains("format=marc21") && page.contains("head=w1") && page.contains("head=w2"));
    // Without a record the page says how to choose one, and an unknown format is no format.
    let nothing = body(send(&app, get(PAGE, Some(&session), None)).await).await;
    assert!(nothing.contains("No record was chosen."), "{nothing}");
    let unknown = format!("{one}&format=pdf");
    let unknown = send(&app, get(&unknown, Some(&session), None)).await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
}
