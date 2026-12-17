// SPDX-License-Identifier: GPL-3.0-or-later
//! Field checks in the staff Instance form.

use super::*;

#[tokio::test]
async fn the_isbn_field_is_checked_by_the_server_s_rule() {
    let app = app();
    let anonymous = send(&app, get("/equipe/acervo/isbn?q=8560342013", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let session = signed_in(&app).await;
    let check = |typed: &'static str| {
        let app = app.clone();
        let session = session.clone();
        async move {
            body(
                send(
                    &app,
                    get(
                        &format!("/equipe/acervo/isbn?q={typed}"),
                        Some(&session),
                        None,
                    ),
                )
                .await,
            )
            .await
        }
    };
    assert_eq!(check("").await, "{}");
    assert_eq!(
        check("85-60342-01-3").await,
        r#"{"error":"Invalid ISBN 8560342013. If the preceding digits are correct, the check digit is X. Compare 856034201X with the full number on the publication."}"#
    );
    assert_eq!(
        check("85-60342-01-x").await,
        r#"{"value":"9788560342013","note":"Converted from the ISBN-10 856034201X."}"#
    );
    assert_eq!(
        check("978-85-60342-01-3").await,
        r#"{"value":"9788560342013","note":"ISBN-10: 856034201X"}"#
    );
}

const ISSN: &str = "/equipe/acervo/issn";

fn review(session: &str, token: &str, text: &str) -> Request<Body> {
    Request::post(ISSN)
        .header(header::COOKIE, session)
        .header("x-elzevir-csrf", token)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(text.to_owned()))
        .unwrap()
}

#[tokio::test]
async fn issn_review_is_private_and_never_supplies_a_replacement_or_writes() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let session = signed_in(&app).await;
    let token = page_token(&app, &session).await;
    for (typed, expected) in [
        ("", "{}"),
        ("0378-5955", "{}"),
        ("2434 561x", "{}"),
        (
            "24345610",
            r#"{"error":"Invalid ISSN 2434-5610. If the first seven digits are correct, the check character is X. Compare 2434-561X with the full number on the serial."}"#,
        ),
        (
            "0000-0000",
            r#"{"note":"0000-0000 is a placeholder. Check the ISSN on the serial."}"#,
        ),
        (
            "0000-0001",
            r#"{"error":"This ISSN is not valid: check the digits."}"#,
        ),
        (
            "<img>03785956",
            r#"{"error":"This ISSN is not valid: check the digits."}"#,
        ),
    ] {
        let response = send(&app, review(&session, &token, typed)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(body(response).await, expected, "{typed:?}");
    }
    assert!(editor.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn issn_review_requires_the_cataloguer_and_token_and_bounds_the_request() {
    let app = app();
    let ana = signed_in(&app).await;
    let bia = signed_in_as(&app, "bia").await;
    let token = page_token(&app, &ana).await;
    let other = page_token(&app, &bia).await;
    for (request, expected) in [
        (review("", "", "03785956"), StatusCode::UNAUTHORIZED),
        (review(&bia, &other, "03785956"), StatusCode::FORBIDDEN),
        (review(&ana, &other, "03785956"), StatusCode::FORBIDDEN),
        (review(&ana, "", "03785956"), StatusCode::FORBIDDEN),
        (
            review(&ana, &token, &"9".repeat(65)),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        assert_eq!(send(&app, request).await.status(), expected);
    }
}
