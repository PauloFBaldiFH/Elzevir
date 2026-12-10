// SPDX-License-Identifier: GPL-3.0-or-later
//! The item batches screen: a list read into a report
//! (docs/specs/catalog/item-batches.md, items 1 to 6).

use super::*;

const PAGE: &str = "/equipe/acervo/exemplares/lote";
const READ: &str = "/equipe/acervo/exemplares/lote/leitura";
const BOUNDARY: &str = "elzevir-test-boundary";

fn form_token(page: &str) -> String {
    page.split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

/// A multipart reading with these text fields and, when given, a file.
fn reading(session: &str, fields: &[(&str, &str)], file: Option<&[u8]>) -> Request<Body> {
    let mut bytes = Vec::new();
    for (name, value) in fields {
        bytes.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    bytes.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"lista.txt\"\r\nContent-Type: text/plain\r\n\r\n"
        )
        .as_bytes(),
    );
    bytes.extend_from_slice(file.unwrap_or_default());
    bytes.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    Request::post(READ)
        .header(header::COOKIE, session)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(bytes))
        .unwrap()
}

#[tokio::test]
async fn a_list_is_read_into_found_and_not_found_lines() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(PAGE, Some(&ana), None)).await).await;
    assert!(page.contains("Item batches"));
    assert!(page.contains(r#"enctype="multipart/form-data""#));
    let token = form_token(&page);
    // Edge cases 1 and 2: repeats are counted, case does not matter.
    let list = "000123\n000123 \t ABC\r\n\n000123 abc";
    let response = send(
        &app,
        reading(
            &ana,
            &[("csrf", &token), ("kind", "barcodes"), ("list", list)],
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = body(response).await;
    assert!(report.contains("1 Item found, 2 not found, 2 repeated lines left out"));
    assert!(report.contains("Dom Casmurro"));
    assert!(report.contains("869.3 A848d"));
    assert!(report.contains("Available"));
    assert!(report.contains("<code>ABC</code>"));
    assert!(report.contains("<code>abc</code>"));
    // The list stays in the box, so a correction reads it again.
    assert!(report.contains("000123 \t ABC"));
}

#[tokio::test]
async fn a_file_takes_the_place_of_the_box_and_must_be_utf_8() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(PAGE, Some(&ana), None)).await).await;
    let token = form_token(&page);
    let fields = [
        ("csrf", token.as_str()),
        ("kind", "barcodes"),
        ("list", "XYZ"),
    ];
    let report = body(send(&app, reading(&ana, &fields, Some(b"000123\n"))).await).await;
    assert!(report.contains("1 Item found, 0 not found"));
    assert!(!report.contains("XYZ"));
    // Edge case 4.
    let refused = send(&app, reading(&ana, &fields, Some(b"000123\xff\n"))).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(refused).await.contains("The file is not UTF-8 text."));
}

#[tokio::test]
async fn an_empty_or_long_list_is_refused_whole() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(PAGE, Some(&ana), None)).await).await;
    let token = form_token(&page);
    let empty = send(
        &app,
        reading(&ana, &[("csrf", &token), ("list", " \n ")], None),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(empty)
            .await
            .contains("The list names no barcode or Item number.")
    );
    // Edge case 3: 1,001 distinct lines.
    let long: Vec<String> = (0..=1_000).map(|n| n.to_string()).collect();
    let long = long.join("\n");
    let refused = send(
        &app,
        reading(
            &ana,
            &[("csrf", &token), ("kind", "numbers"), ("list", &long)],
            None,
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let refused = body(refused).await;
    assert!(refused.contains("The list has 1001 distinct entries; one list takes at most 1000."));
    // Item numbers stay chosen.
    assert!(refused.contains(r#"value="numbers" checked"#));
}

#[tokio::test]
async fn the_screen_needs_a_session_its_token_and_the_cataloguing_permission() {
    let app = app();
    assert_eq!(
        send(&app, get(PAGE, None, None)).await.status(),
        StatusCode::SEE_OTHER
    );
    let bia = signed_in_as(&app, "bia").await;
    assert_eq!(
        send(&app, get(PAGE, Some(&bia), None)).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            reading(&bia, &[("csrf", "x"), ("list", "000123")], None)
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let ana = signed_in(&app).await;
    assert_eq!(
        send(
            &app,
            reading(&ana, &[("csrf", "wrong"), ("list", "000123")], None)
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
}
