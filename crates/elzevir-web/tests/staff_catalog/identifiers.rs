// SPDX-License-Identifier: GPL-3.0-or-later
//! Field checks in the staff Work and Instance forms.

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

const BATCH: &str = "/equipe/acervo/lote/identificadores";

#[tokio::test]
async fn selected_identifiers_keep_positions_and_versions_without_applying_candidates() {
    let catalog = catalog_with_record();
    let editor = Arc::new(common::Editor::default());
    {
        let mut records = catalog.records.lock().unwrap();
        let edition = &mut records.get_mut(&10).unwrap().1;
        edition.title = "<img> Test edition".into();
        edition.identifiers = vec![
            (IdentifierKind::Lccn, "private".into()),
            (IdentifierKind::Isbn, "85-60342-01-3".into()),
            (IdentifierKind::Issn, "24345610".into()),
            (IdentifierKind::Issn, "0000-0000".into()),
            (IdentifierKind::Isbn, "9788560342013".into()),
            (IdentifierKind::Issn, "<img>private".into()),
        ];
    }
    let app = router(state_with_catalog(
        Arc::clone(&editor),
        vec![family(1, "Title", false)],
        vec![],
        WebConfig::default(),
        catalog,
    ));
    let session = signed_in(&app).await;
    let token = page_token(&app, &session).await;
    let request = || post_json(BATCH, Some(&session), Some(&token), r#"["w1","w1"]"#);
    for _ in 0..2 {
        let result = send(&app, request()).await;
        assert_eq!(result.status(), StatusCode::OK);
        assert_eq!(result.headers()[header::CACHE_CONTROL], "private, no-store");
        let text = body(result).await;
        assert!(!text.contains("private"));
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["instances"], 1);
        assert_eq!(json["checked"], 5);
        let rows = json["findings"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        for (row, position) in rows.iter().zip([2, 3, 4, 6]) {
            assert_eq!(row["position"], position);
            assert_eq!(row["instance"], "10");
            assert_eq!(row["version"], "1");
            assert_eq!(row["title"], "<img> Test edition");
            assert!(row["href"].as_str().unwrap().ends_with("#f-w1"));
        }
        assert!(text.contains("856034201X") && text.contains("2434-561X"));
        assert!(text.contains("placeholder"));
    }
    assert!(editor.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn selected_identifiers_reject_stale_or_invalid_requests_in_full() {
    let app = app();
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let bia = signed_in_as(&app, "bia").await;
    let other = page_token(&app, &bia).await;
    let heads = r#"["w1"]"#;
    let post = |input: &str| post_json(BATCH, Some(&ana), Some(&token), input);
    for (request, expected) in [
        (
            post_json(BATCH, None, None, heads),
            StatusCode::UNAUTHORIZED,
        ),
        (
            post_json(BATCH, Some(&bia), Some(&other), heads),
            StatusCode::FORBIDDEN,
        ),
        (
            post_json(BATCH, Some(&ana), Some(&other), heads),
            StatusCode::FORBIDDEN,
        ),
        (post("[]"), StatusCode::BAD_REQUEST),
        (post(r#"["w1","bad"]"#), StatusCode::BAD_REQUEST),
        (post(r#"["w1","w99"]"#), StatusCode::CONFLICT),
        (post(r#"["w1","w2"]"#), StatusCode::CONFLICT),
        (
            post(&serde_json::to_string(&vec!["w1"; 31]).unwrap()),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (post(&" ".repeat(4097)), StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        assert_eq!(send(&app, request).await.status(), expected);
    }
    let clean = send(&app, post(heads)).await;
    assert_eq!(clean.status(), StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body(clean).await).unwrap();
    assert_eq!(json["findings"], serde_json::json!([]));
}

#[test]
fn selected_identifiers_require_matching_revisions_and_bound_the_whole_review() {
    use elzevir_app::batch::identifiers::{ReviewError, review as inspect};
    use elzevir_domain::catalog::HubId;

    let catalog = catalog_with_record();
    let mut listing = common::Families(vec![family(1, "A", false)]);
    let review =
        |listing: &common::Families, name: &str| inspect(listing, &catalog, &[name.into()]);
    for name in ["w0", "w01", "h0", "w-1"] {
        assert!(matches!(review(&listing, name), Err(ReviewError::Invalid)));
    }
    listing.0[0].works[0].instances[0].version += 1;
    assert!(matches!(review(&listing, "w1"), Err(ReviewError::Stale)));
    listing.0[0].works[0].instances[0].version -= 1;
    listing.0[0].cursor.head = FamilyHead::Hub(HubId(9));
    assert!(matches!(review(&listing, "h9"), Err(ReviewError::Stale)));
    let set_rows = |kind, count| {
        let mut records = catalog.records.lock().unwrap();
        let view = &mut records.get_mut(&10).unwrap().1;
        view.hub = Some(HubId(9));
        view.identifiers = vec![(kind, "bad".into()); count];
    };
    set_rows(IdentifierKind::Lccn, 1000);
    assert_eq!(review(&listing, "h9").unwrap().checked, 0);
    set_rows(IdentifierKind::Lccn, 1001);
    assert!(matches!(review(&listing, "h9"), Err(ReviewError::TooLarge)));
    set_rows(IdentifierKind::Issn, 101);
    assert!(matches!(review(&listing, "h9"), Err(ReviewError::TooLarge)));
    set_rows(IdentifierKind::Issn, 100);
    assert_eq!(review(&listing, "h9").unwrap().findings.len(), 100);
    set_rows(IdentifierKind::Issn, 0);
    let instances = &mut listing.0[0].works[0].instances;
    instances.resize(61, instances[0].clone());
    assert!(matches!(review(&listing, "h9"), Err(ReviewError::TooLarge)));
}

#[tokio::test]
async fn identifier_proposal_is_session_bound_and_only_approved_once() {
    const URL: &str = "/equipe/acervo/lote/identificadores/proposta";
    let catalog = catalog_with_record();
    catalog
        .records
        .lock()
        .unwrap()
        .get_mut(&10)
        .unwrap()
        .1
        .identifiers = vec![(IdentifierKind::Isbn, "85-60342-01-3".into())];
    let editor = Arc::new(common::Editor::default());
    let app = router(state_with_catalog(
        Arc::clone(&editor),
        vec![family(1, "A", false)],
        vec![],
        WebConfig::default(),
        catalog,
    ));
    let session = signed_in(&app).await;
    let csrf = page_token(&app, &session).await;
    let other = signed_in(&app).await;
    let other_csrf = page_token(&app, &other).await;
    let post = |data: &str| post_json(URL, Some(&session), Some(&csrf), data);
    let preview = r#"{"action":"preview","instance":"10","version":"1","position":1,"value":"978-85-359-1066-7"}"#;
    for (request, status) in [
        (post_json(URL, None, None, preview), 401),
        (
            post_json(URL, Some(&session), Some(&other_csrf), preview),
            403,
        ),
        (post(&preview.replace("978-85-359-1066-7", "bad")), 422),
        (
            post(&preview.replace(r#""version":"1""#, r#""version":"2""#)),
            409,
        ),
        (post(&" ".repeat(1025)), 413),
    ] {
        assert_eq!(send(&app, request).await.status(), status);
    }
    let prepare = || async {
        let reply = send(&app, post(preview)).await;
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "private, no-store");
        let json: serde_json::Value = serde_json::from_str(&body(reply).await).unwrap();
        assert_eq!(json["before"], "85-60342-01-3");
        assert_eq!(json["after"], "9788535910667");
        serde_json::json!({"action":"approve","token":json["token"]}).to_string()
    };
    let first = prepare().await;
    let second = prepare().await;
    assert_eq!(send(&app, post(&first)).await.status(), 409);
    assert_eq!(
        send(&app, post(&second.replace("approve", "reject")))
            .await
            .status(),
        204
    );
    assert_eq!(send(&app, post(&second)).await.status(), 409);
    let approval = prepare().await;
    assert_eq!(
        send(
            &app,
            post_json(URL, Some(&other), Some(&other_csrf), &approval)
        )
        .await
        .status(),
        409
    );
    assert_eq!(
        send(&app, post(&approval.replace('}', r#","value":"other"}"#)))
            .await
            .status(),
        422
    );
    assert!(editor.0.lock().unwrap().is_empty());
    let (a, b) = tokio::join!(send(&app, post(&approval)), send(&app, post(&approval)));
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(editor.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn selected_transcriptions_share_one_comparison_and_one_decision() {
    use serde_json::{Value, json};
    let catalog = catalog_with_record();
    let editor = Arc::new(common::Editor::default());
    {
        let mut records = catalog.records.lock().unwrap();
        for id in [10, 11, 12] {
            records.get_mut(&id).unwrap().1.identifiers = vec![
                (IdentifierKind::Isbn, "85-60342-01-3".into()),
                (IdentifierKind::Issn, "24345610".into()),
            ];
        }
    }
    let app = router(state_with_catalog(
        Arc::clone(&editor),
        vec![family(1, "A", false)],
        vec![],
        WebConfig::default(),
        catalog,
    ));
    let session = signed_in(&app).await;
    let csrf = page_token(&app, &session).await;
    let post = |data: Value| {
        post_json(
            "/equipe/acervo/lote/identificadores/proposta",
            Some(&session),
            Some(&csrf),
            &data.to_string(),
        )
    };
    let first = json!({"instance":"10","version":"1","position":1,"value":"85-60342-01-x"});
    let last = json!({"instance":"12","version":"1","position":2,"value":"2434561x"});
    let batch = |rows: Value| post(json!({"action":"batch","rows":rows}));
    let prepare = || async {
        let reply = send(&app, batch(json!([first, last]))).await;
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "private, no-store");
        let data: Value = serde_json::from_str(&body(reply).await).unwrap();
        let rows = data["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(data["summary"].as_str().unwrap().contains('2'));
        assert_eq!(rows[0]["title"], "Dom Casmurro");
        assert_eq!(rows[0]["before"], "85-60342-01-3");
        // Storage keeps the transcribed ISBN-10. Only matching uses its ISBN-13 key.
        assert_eq!(rows[0]["after"], "856034201X");
        assert!(rows[1]["label"].as_str().unwrap().contains("12"));
        assert_eq!(rows[1]["scheme"], "ISSN");
        assert_eq!(rows[1]["after"], "2434-561X");
        data["token"].clone()
    };
    let token = prepare().await;
    for rows in [
        json!([]),
        json!([first, first]),
        json!(vec![first.clone(); 6]),
    ] {
        assert_eq!(send(&app, batch(rows)).await.status(), 422);
    }
    let mut stale = last.clone();
    stale["version"] = json!("2");
    assert_eq!(send(&app, batch(json!([first, stale]))).await.status(), 409);
    let approve = |token: &Value| post(json!({"action":"approve","token":token}));
    assert_eq!(
        send(&app, post(json!({"action":"reject","token":token})))
            .await
            .status(),
        204
    );
    assert_eq!(send(&app, approve(&token)).await.status(), 409);
    assert!(editor.0.lock().unwrap().is_empty());
    let token = prepare().await;
    assert_eq!(send(&app, approve(&token)).await.status(), 200);
    assert_eq!(send(&app, approve(&token)).await.status(), 409);
    let edits = editor.0.lock().unwrap();
    let [(_, Edit::ConfirmIdentifiers(changes))] = edits.as_slice() else {
        panic!("expected one batch decision");
    };
    assert_eq!(
        changes.iter().map(|c| c.instance.0).collect::<Vec<_>>(),
        [10, 12]
    );
}

/// The word a title is put in order by (docs/specs/catalog/title-order.md, items 17 and 19).
#[tokio::test]
async fn the_work_form_offers_the_words_its_title_can_be_ordered_by() {
    let app = app();
    let ana = signed_in(&app).await;
    let path = "/equipe/acervo/instancia/10/campos?level=work";
    let form = body(send(&app, get(path, Some(&ana), None)).await).await;
    let field = form
        .split(r#"data-change="TitleOrder" data-error="title-order""#)
        .nth(1)
        .unwrap()
        .split("</select>")
        .next()
        .unwrap();
    assert!(field.contains("In lists, order the title by"));
    assert!(field.contains(r#"<option value="auto" selected>Automatic: “Dom Casmurro”</option>"#));
    assert!(field.contains(r#"<option value="0">From “Dom Casmurro”</option>"#));
    assert!(field.contains(r#"<option value="4">From “Casmurro”</option>"#));
}
