// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved searches in the strip's menu and the panel's "Save search"
//! (docs/specs/catalog/advanced-search.md, items 54 and 55).

use super::*;

const SAVE: &str = "/equipe/acervo/buscas";

fn location(response: &axum::response::Response) -> &str {
    response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_strip_opens_a_saved_search_that_the_panel_can_change() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    // The menu has the lists and then the searches; a search opens with the panel.
    assert!(page.contains(r#"<li class="facet-options-head">Searches</li>"#));
    assert!(page.contains(
        r#"<a href="/equipe/acervo?q=&#38;f=genre%3APoesia&#38;advanced=1&#38;saved=5">Poesia do sul</a>"#
    ));
    // A cataloguer's panel saves the search shown, under a new name only.
    assert!(page.contains(
        r#"<form id="saved-search-form" method="post" action="/equipe/acervo/buscas" hidden>"#
    ));
    assert!(page.contains(r#"<input type="hidden" name="address" value="q=">"#));
    assert!(page.contains(r#"value="create">Save</button>"#));
    assert!(!page.contains(r#"value="replace""#));
    // Opened from the saved search, the menu is titled by it and the panel can update,
    // rename or delete it; the panel's own form keeps it while searching again.
    let opened = body(
        send(
            &app,
            get(
                "/equipe/acervo?q=&f=genre%3APoesia&advanced=1&saved=5",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(opened.contains("<summary>Poesia do sul</summary>"));
    assert!(opened.contains("<strong>Poesia do sul</strong>"));
    assert!(
        opened.contains(r#"<input type="hidden" name="address" value="q=&#38;f=genre%3APoesia">"#)
    );
    assert_eq!(
        opened
            .matches(r#"<input type="hidden" name="saved" value="5">"#)
            .count(),
        2,
        "one in the panel, one in the saving form"
    );
    assert!(
        opened.contains(
            r#"name="name" form="saved-search-form" maxlength="100" value="Poesia do sul""#
        )
    );
    assert!(opened.contains(r#"value="replace">Update “Poesia do sul”</button>"#));
    assert!(opened.contains(r#"value="create">Save as new</button>"#));
    assert!(opened.contains(r#"value="delete" data-confirm="Delete this saved search?""#));
    // Someone who only reads opens saved searches but cannot save one.
    let bia = signed_in_as(&app, "bia").await;
    let read_only = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(read_only.contains(">Poesia do sul</a>"));
    assert!(!read_only.contains("saved-search-form") && !read_only.contains("advanced-save"));
}

#[tokio::test]
async fn saving_needs_a_cataloguer_and_returns_to_the_listing() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let post = |session: &str, form: String| post_form(SAVE, Some(session), &form);
    let created = send(
        &app,
        post(
            &ana,
            format!("csrf={token}&action=create&name=Mar&address=q%3Dmar%26sort%3Dtitle"),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        location(&created),
        "/equipe/acervo?q=mar&sort=title&advanced=1&saved=7"
    );
    // A refusal comes back to the search shown, with the panel saying why.
    let name_taken = send(
        &app,
        post(
            &ana,
            format!("csrf={token}&action=create&name=Taken&address=q%3Dmar"),
        ),
    )
    .await;
    assert_eq!(
        location(&name_taken),
        "/equipe/acervo?q=mar&advanced=1&saved_error=taken"
    );
    let told = body(send(&app, get(location(&name_taken), Some(&ana), None)).await).await;
    assert!(told.contains(r#"<details class="facet-menu advanced-save" open>"#));
    assert!(told.contains(
        r#"<p class="advanced-save-error" role="alert">Another saved search has this name.</p>"#
    ));
    let gone = send(
        &app,
        post(
            &ana,
            format!("csrf={token}&action=delete&saved=404&address=q%3D"),
        ),
    )
    .await;
    assert_eq!(
        location(&gone),
        "/equipe/acervo?q=&advanced=1&saved=404&saved_error=unknown"
    );
    // Deleting leaves the search shown, no longer opened from a saved one.
    let deleted = send(
        &app,
        post(
            &ana,
            format!("csrf={token}&action=delete&saved=5&address=q%3D%26f%3Dgenre%253APoesia"),
        ),
    )
    .await;
    assert_eq!(
        location(&deleted),
        "/equipe/acervo?q=&f=genre%3APoesia&advanced=1"
    );
    // Updating or renaming needs the saved search; an unknown action is refused.
    for action in ["replace", "rename", "delete", "share"] {
        let bad = send(
            &app,
            post(
                &ana,
                format!("csrf={token}&action={action}&name=X&address=q%3D"),
            ),
        )
        .await;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST, "{action}");
    }
    let no_token = send(
        &app,
        post(&ana, "action=create&name=Mar&address=q%3D".to_owned()),
    )
    .await;
    assert_eq!(no_token.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let wrong_token = send(
        &app,
        post(
            &ana,
            "csrf=x&action=create&name=Mar&address=q%3D".to_owned(),
        ),
    )
    .await;
    assert_eq!(wrong_token.status(), StatusCode::FORBIDDEN);
    let bia = signed_in_as(&app, "bia").await;
    let bia_token = page_token(&app, &bia).await;
    let reader = send(
        &app,
        post(
            &bia,
            format!("csrf={bia_token}&action=create&name=Mar&address=q%3D"),
        ),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let signed_out = send(&app, post_form(SAVE, None, "csrf=x&action=create")).await;
    assert_eq!(signed_out.status(), StatusCode::UNAUTHORIZED);
}
