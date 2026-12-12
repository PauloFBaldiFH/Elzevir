// SPDX-License-Identifier: GPL-3.0-or-later
//! The item batches screen: a list read into a report and changed
//! (docs/specs/catalog/item-batches.md, items 1 to 10, 15 to 18, 22 to 26, 30, 34 and 36).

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

const CHANGE: &str = "/equipe/acervo/exemplares/lote/alteracao";

/// The report of `000123 NOPE`, read by a cataloguer of an app over `editor`.
async fn report_page(app: &Router, ana: &str) -> String {
    let page = body(send(app, get(PAGE, Some(ana), None)).await).await;
    let token = form_token(&page);
    body(
        send(
            app,
            reading(ana, &[("csrf", &token), ("list", "000123 NOPE")], None),
        )
        .await,
    )
    .await
}

#[tokio::test]
async fn the_items_found_change_and_the_result_counts_each_one() {
    use elzevir_app::item_list::ListSet;
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let report = report_page(&app, &ana).await;
    // The form sends back the Items found and the count not found (item 8).
    assert!(report.contains(r#"action="/equipe/acervo/exemplares/lote/alteracao""#));
    assert!(report.contains(r#"<input type="hidden" name="item" value="3">"#));
    assert!(report.contains(r#"<input type="hidden" name="missing" value="1">"#));
    assert!(report.contains(r#"name="call_number-clear""#));
    assert!(report.contains(r#"<option value="none">Clear</option>"#));
    let token = form_token(&report);
    let form = format!(
        "csrf={token}&kind=barcodes&list=000123+NOPE&missing=1&item=3\
         &home_branch=&location=none&call_number=+869.3+S586+&price=12%2C50&copy_number-clear=1"
    );
    let response = send(&app, post_form(CHANGE, Some(&ana), &form)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = body(response).await;
    assert!(page.contains("1 changed, 0 unchanged, 0 refused, 1 not found"));
    assert!(page.contains("Shelving location, Call number, Copy number, Price"));
    // The list stays in the box to be read again.
    assert!(page.contains("000123 NOPE"));
    let edits = editor.0.lock().unwrap();
    let Some((_, Edit::ItemList(change))) = edits.last() else {
        panic!("no list change");
    };
    assert_eq!(change.items, [ItemId(3)]);
    assert_eq!(
        change.set,
        [
            ListSet::Location(None),
            ListSet::CallNumber(Some("869.3 S586".to_owned())),
            ListSet::CopyNumber(None),
            ListSet::Price(Some(elzevir_domain::catalog::Money(1250))),
        ]
    );
}

#[tokio::test]
async fn a_change_the_form_cannot_read_comes_back_with_the_report_and_its_values() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let report = report_page(&app, &ana).await;
    let token = form_token(&report);
    let base = format!("csrf={token}&kind=barcodes&list=000123+NOPE&missing=1&item=3");
    for (fields, message) in [
        (
            "&price=doze",
            "Check the field \"Price\": the value is not one it takes.",
        ),
        (
            "&acquired_on=9%2F3%2F2026",
            "Check the field \"Acquisition date\"",
        ),
        (
            "&call_number=869&call_number-clear=1",
            "The field \"Call number\" has a value and Clear at once; choose one.",
        ),
        ("&policy=none", "Check the field \"Circulation policy\""),
        ("", "Choose at least one field to change."),
    ] {
        let response = send(
            &app,
            post_form(CHANGE, Some(&ana), &format!("{base}{fields}")),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{fields}"
        );
        let page = body(response).await;
        assert!(
            page.contains(&message.replace('"', "&#34;")),
            "{fields}: {page}"
        );
        // The report is read again, and the form keeps what was typed.
        assert!(page.contains("Dom Casmurro"));
        assert!(page.contains(r#"<input type="hidden" name="item" value="3">"#));
    }
    let page = body(
        send(
            &app,
            post_form(CHANGE, Some(&ana), &format!("{base}&price=doze")),
        )
        .await,
    )
    .await;
    assert!(page.contains(r#"value="doze""#));
    assert!(editor.0.lock().unwrap().is_empty(), "nothing was sent");
    // An Item number that is not a number is a broken form.
    let broken = send(
        &app,
        post_form(CHANGE, Some(&ana), &format!("csrf={token}&item=x&price=1")),
    )
    .await;
    assert_eq!(broken.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn each_note_is_replaced_cleared_or_added_to() {
    use elzevir_app::item_list::ListSet;
    use elzevir_domain::item_note::NoteEdit;
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let report = report_page(&app, &ana).await;
    assert!(
        report.contains(r#"<select id="item-batch-public_note-mode" name="public_note-mode">"#)
    );
    assert!(report.contains(r#"<option value="append">Add to the end</option>"#));
    assert!(report.contains(r#"aria-label="Text for Staff note""#));
    let token = form_token(&report);
    let base = format!("csrf={token}&kind=barcodes&list=000123+NOPE&missing=1&item=3");
    let form = format!(
        "{base}&public_note-mode=append&public_note=+pelo+autor+&staff_note-mode=clear&staff_note="
    );
    let page = body(send(&app, post_form(CHANGE, Some(&ana), &form)).await).await;
    assert!(page.contains("Public note, Staff note"), "{page}");
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::ItemList(change))) = edits.last() else {
            panic!("no list change");
        };
        assert_eq!(
            change.set,
            [
                ListSet::PublicNote(NoteEdit::Append("pelo autor".to_owned())),
                ListSet::StaffNote(NoteEdit::Clear),
            ]
        );
    }
    for (fields, message) in [
        (
            "&public_note=Autografado",
            "The field \"Public note\" has a text; choose Replace with the text or Add to the end.",
        ),
        (
            "&staff_note-mode=set&staff_note=+",
            "The field \"Staff note\" needs a text to replace or add.",
        ),
        (
            "&staff_note-mode=clear&staff_note=Conferir",
            "The field \"Staff note\" has a value and Clear at once; choose one.",
        ),
        ("&public_note-mode=other", "Check the field \"Public note\""),
    ] {
        let response = send(
            &app,
            post_form(CHANGE, Some(&ana), &format!("{base}{fields}")),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{fields}"
        );
        let page = body(response).await;
        assert!(
            page.contains(&message.replace('"', "&#34;")),
            "{fields}: {page}"
        );
    }
    // A refused change keeps the choice and the text.
    let page = body(
        send(
            &app,
            post_form(
                CHANGE,
                Some(&ana),
                &format!("{base}&staff_note-mode=append&staff_note=&public_note=x"),
            ),
        )
        .await,
    )
    .await;
    assert!(page.contains(r#"<option value="append" selected>"#));
    assert!(page.contains(">x</textarea>"));
    assert_eq!(editor.0.lock().unwrap().len(), 1, "only the first was sent");
}

#[tokio::test]
async fn a_change_needs_its_token_and_the_cataloguing_permission() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    assert_eq!(
        send(&app, post_form(CHANGE, Some(&bia), "csrf=x&item=3&price=1"))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let ana = signed_in(&app).await;
    assert_eq!(
        send(
            &app,
            post_form(CHANGE, Some(&ana), "csrf=wrong&item=3&price=1")
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn the_statuses_and_returns_are_offered_only_with_the_desk_permission() {
    use elzevir_app::item_list::{ListLoans, ListSet};
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    // Item 17: a cataloguer alone sees no status field, and a request made by hand that
    // carries one, or the returns, is refused whole.
    let ana = signed_in(&app).await;
    let report = report_page(&app, &ana).await;
    assert!(!report.contains(r#"name="lost""#));
    assert!(!report.contains(r#"name="returned""#));
    let token = form_token(&report);
    for asked in ["&lost=1", "&restricted=0", "&returned=1"] {
        let form = format!("csrf={token}&item=3&price=1{asked}");
        assert_eq!(
            send(&app, post_form(CHANGE, Some(&ana), &form))
                .await
                .status(),
            StatusCode::FORBIDDEN,
            "{asked}"
        );
    }
    assert!(editor.0.lock().unwrap().is_empty(), "nothing was sent");

    // Items 15 and 18: with the desk's permission each status offers None, the generic
    // first number, and the box to mark the loans returned.
    let caio = signed_in_as(&app, "caio").await;
    let report = report_page(&app, &caio).await;
    assert!(report.contains("Statuses and loans"));
    assert!(report.contains(r#"<select name="lost">"#));
    assert!(
        report.contains(r#"<option value="0">None</option><option value="1">Lost (1)</option>"#)
    );
    assert!(report.contains(r#"<option value="1">Restricted (1)</option>"#));
    assert!(report.contains(r#"<input type="checkbox" name="returned" value="1">"#));
    let token = form_token(&report);
    let form = format!(
        "csrf={token}&kind=barcodes&list=000123+NOPE&missing=1&item=3\
         &lost=1&damaged=&not_for_loan=0&returned=1"
    );
    let response = send(&app, post_form(CHANGE, Some(&caio), &form)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = body(response).await;
    assert!(page.contains("Lost, Not for loan. The loan was marked returned."));
    let Some((_, Edit::ItemList(change))) = editor.0.lock().unwrap().last().cloned() else {
        panic!("no list change");
    };
    assert_eq!(change.set, [ListSet::Lost(1), ListSet::NotForLoan(0)]);
    assert_eq!(change.loans, ListLoans::MarkedReturned);
    assert!(change.at.is_some(), "the server gives the moment");

    // Marking returned alone is a change; a status that is not a number comes back.
    let alone = format!("csrf={token}&kind=barcodes&list=000123&item=3&returned=1");
    let response = send(&app, post_form(CHANGE, Some(&caio), &alone)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body(response)
            .await
            .contains("The loan was marked returned.")
    );
    let wrong = format!("csrf={token}&kind=barcodes&list=000123&item=3&withdrawn=x&returned=1");
    let response = send(&app, post_form(CHANGE, Some(&caio), &wrong)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let page = body(response).await;
    assert!(page.contains("Check the field &#34;Withdrawn&#34;"));
    // The box stays ticked for the correction.
    assert!(page.contains(r#"<input type="checkbox" name="returned" value="1" checked>"#));
}

#[tokio::test]
async fn the_selection_opens_as_a_batch_with_its_barcodes_read() {
    let mut families: Vec<Family> = (1..=2).map(|n| family(n, "Dom Casmurro", false)).collect();
    for (family, barcode) in families.iter_mut().zip(["000123", "LV-0002"]) {
        family.works[0].instances[0].items[0].barcode = Some(barcode.to_owned());
    }
    let app = router(state_with(Arc::new(common::Editor::default()), families));
    let ana = signed_in(&app).await;
    let listing = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(listing.contains(
        r#"<a class="selection-item-batch" href="/equipe/acervo/exemplares/lote">Open as a batch</a>"#
    ));
    // A family selected twice is read once; the box holds the barcodes in listing order.
    let uri = format!("{PAGE}?head=w1&head=w2&head=w1");
    let response = send(&app, get(&uri, Some(&ana), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = body(response).await;
    assert!(page.contains("000123\nLV-0002</textarea>"));
    assert!(page.contains(r#"value="barcodes" checked"#));
    assert!(page.contains("1 Item found, 1 not found, 0 repeated lines left out"));
    assert!(page.contains("<code>LV-0002</code>"));
    // The change form follows the report, as after a reading.
    assert!(page.contains("Change these Items"));
}

#[tokio::test]
async fn a_selection_with_an_item_without_barcode_opens_as_item_numbers() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(
        send(
            &app,
            get(&format!("{PAGE}?head=w2&head=w1"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(page.contains("2\n1</textarea>"));
    assert!(page.contains(r#"value="numbers" checked"#));
    // A selection of nothing is an empty list; unknown heads are ignored.
    let response = send(
        &app,
        get(&format!("{PAGE}?head=zz&head=w99"), Some(&ana), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(response)
            .await
            .contains("The list names no barcode or Item number.")
    );
    let bia = signed_in_as(&app, "bia").await;
    assert_eq!(
        send(&app, get(&format!("{PAGE}?head=w1"), Some(&bia), None))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&app, get(&format!("{PAGE}?head=w1"), None, None))
            .await
            .status(),
        StatusCode::SEE_OTHER
    );
}

const DELETE: &str = "/equipe/acervo/exemplares/lote/exclusao";

#[tokio::test]
async fn deleting_needs_its_permission_and_a_second_click_that_names_the_count() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    // Item 22: a cataloguer alone is not offered the deletion, and cannot send one.
    let ana = signed_in(&app).await;
    let report = report_page(&app, &ana).await;
    assert!(!report.contains(DELETE));
    let token = form_token(&report);
    let form = format!("csrf={token}&kind=barcodes&list=000123&item=3&confirm=1");
    assert_eq!(
        send(&app, post_form(DELETE, Some(&ana), &form))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    // Staff who may only delete read the list and get the deletion, not the change.
    let duda = signed_in_as(&app, "duda").await;
    let report = report_page(&app, &duda).await;
    assert!(report.contains("Delete these Items"));
    assert!(report.contains(&format!(r#"action="{DELETE}""#)));
    assert!(report.contains("Delete 1 Item…"));
    assert!(!report.contains(CHANGE));
    // Item 31: deleting the records left without Items needs cataloguing too.
    assert!(!report.contains(r#"name="delete_empty""#));
    let token = form_token(&report);
    let change = format!("csrf={token}&kind=barcodes&list=000123&item=3&price=1");
    assert_eq!(
        send(&app, post_form(CHANGE, Some(&duda), &change))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let records = format!("csrf={token}&kind=barcodes&list=000123&item=3&delete_empty=1");
    assert_eq!(
        send(&app, post_form(DELETE, Some(&duda), &records))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let wrong = "csrf=wrong&kind=barcodes&list=000123&item=3&confirm=1";
    assert_eq!(
        send(&app, post_form(DELETE, Some(&duda), wrong))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    // Item 26: the first click reads the list again and asks, naming the count.
    let first = format!("csrf={token}&kind=barcodes&list=000123+NOPE&missing=1&item=3");
    let response = send(&app, post_form(DELETE, Some(&duda), &first)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let asked = body(response).await;
    assert!(asked.contains("Delete 1 Item? This cannot be undone."));
    assert!(asked.contains("Yes, delete 1 Item"));
    assert!(asked.contains(r#"<input type="hidden" name="confirm" value="1">"#));
    assert!(asked.contains(r#"<input type="hidden" name="item" value="3">"#));
    // Cancel reads the list again, deleting nothing.
    assert!(asked.contains(r#"action="/equipe/acervo/exemplares/lote/leitura""#));
    assert!(editor.0.lock().unwrap().is_empty(), "nothing was deleted");
    // The second click deletes and reports each Item.
    let second = format!(
        "csrf={token}&kind=barcodes&list=000123+NOPE&missing=1&item=3&item=4&item=9&confirm=1"
    );
    let response = send(&app, post_form(DELETE, Some(&duda), &second)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let done = body(response).await;
    assert!(done.contains("1 deleted, 1 refused (1 on loan), 2 not found"));
    assert!(done.contains("On loan"));
    assert!(done.contains("item-batch-state-deleted"));
    let Some((actor, Edit::DeleteItems(deletion))) = editor.0.lock().unwrap().last().cloned()
    else {
        panic!("no deletion");
    };
    assert_eq!(actor, StaffId(4));
    assert_eq!(deletion.items, [ItemId(3), ItemId(4), ItemId(9)]);
    // A second click with no Item comes back with the reason.
    let empty = format!("csrf={token}&kind=barcodes&list=000123&confirm=1");
    let response = send(&app, post_form(DELETE, Some(&duda), &empty)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(response)
            .await
            .contains("The list names no barcode or Item number.")
    );
}

#[tokio::test]
async fn the_records_left_without_items_go_when_the_box_is_ticked() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    // Item 31: staff who catalogue and delete Items get the box, not ticked.
    let caio = signed_in_as(&app, "caio").await;
    let report = report_page(&app, &caio).await;
    assert!(report.contains("Also delete records left without Items"));
    assert!(report.contains(
        r#"<input type="checkbox" name="delete_empty" value="1" form="item-batch-delete-form" aria-describedby="item-batch-delete-empty-hint">"#
    ));
    let token = form_token(&report);
    // The first click keeps the box as it was sent.
    let first = format!("csrf={token}&kind=barcodes&list=000123&item=4&delete_empty=1");
    let asked = body(send(&app, post_form(DELETE, Some(&caio), &first)).await).await;
    assert!(asked.contains("Yes, delete 1 Item"));
    assert!(asked.contains(r#"aria-describedby="item-batch-delete-empty-hint" checked>"#));
    assert!(editor.0.lock().unwrap().is_empty(), "nothing was deleted");
    // The second click sends the box with the command and lists each record.
    let second = format!("csrf={token}&kind=barcodes&list=000123&item=4&delete_empty=1&confirm=1");
    let response = send(&app, post_form(DELETE, Some(&caio), &second)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let done = body(response).await;
    let Some((_, Edit::DeleteItems(deletion))) = editor.0.lock().unwrap().last().cloned() else {
        panic!("no deletion");
    };
    assert!(deletion.delete_empty);
    assert!(done.contains("Records left without Items"));
    assert!(done.contains("1 record deleted, 1 record kept"));
    assert!(done.contains("Registro fictício"));
    assert!(done.contains("Its Work went too"));
    assert!(done.contains("item-batch-state-kept"));
    assert!(done.contains("It has a subscription"));
    // Without the box, no record is looked at, and the result has no records table.
    let plain = format!("csrf={token}&kind=barcodes&list=000123&item=4&confirm=1");
    let done = body(send(&app, post_form(DELETE, Some(&caio), &plain)).await).await;
    let Some((_, Edit::DeleteItems(deletion))) = editor.0.lock().unwrap().last().cloned() else {
        panic!("no deletion");
    };
    assert!(!deletion.delete_empty);
    assert!(!done.contains("Records left without Items"));
}

const GRID: &str = "/equipe/acervo/instancia/10/exemplares";

/// The deletion of one Item from the grid, with the grid's version.
fn grid_delete(
    item: i64,
    session: Option<&str>,
    token: Option<&str>,
    version: i64,
) -> Request<Body> {
    post_json(
        &format!("{GRID}/{item}/exclusao"),
        session,
        token,
        &format!(r#"{{"version": {version}}}"#),
    )
}

#[tokio::test]
async fn the_grid_deletes_its_current_item_with_the_batch_command() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    assert_eq!(
        send(&app, grid_delete(4, None, None, 1)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    // Item 30 with item 22: a cataloguer alone is not offered "Delete Item".
    let ana = signed_in(&app).await;
    let grid = body(send(&app, get(GRID, Some(&ana), None)).await).await;
    assert!(!grid.contains(r#"data-grid="delete""#));
    let token = page_token(&app, &ana).await;
    assert_eq!(
        send(&app, grid_delete(4, Some(&ana), Some(&token), 1))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let caio = signed_in_as(&app, "caio").await;
    let grid = body(send(&app, get(GRID, Some(&caio), None)).await).await;
    assert!(grid.contains(r#"data-grid="delete">Delete Item</button>"#));
    assert!(grid.contains(r#"data-grid="delete-confirm">Delete</button>"#));
    assert_eq!(
        send(&app, grid_delete(4, Some(&caio), Some("wrong"), 1))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let token = page_token(&app, &caio).await;
    // An older version is refused before anything is sent, as saving the grid is.
    let stale = send(&app, grid_delete(4, Some(&caio), Some(&token), 4)).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(body(stale).await, r#"{"current":1}"#);
    // An Item that is not one of the record's is reported gone, and nothing is sent.
    let gone = send(&app, grid_delete(7, Some(&caio), Some(&token), 1)).await;
    assert_eq!(gone.status(), StatusCode::OK);
    assert_eq!(
        body(gone).await,
        r#"{"result":"gone","message":"This Item no longer exists in this record."}"#
    );
    assert!(editor.0.lock().unwrap().is_empty(), "nothing was sent");
    let missing = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/99/exemplares/4/exclusao",
            Some(&caio),
            Some(&token),
            r#"{"version": 1}"#,
        ),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    // The batch's refusals, for one Item.
    let refused = send(&app, grid_delete(3, Some(&caio), Some(&token), 1)).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body(refused).await,
        r#"{"result":"refused","reason":"on-loan","message":"Not deleted: On loan."}"#
    );
    let deleted = send(&app, grid_delete(4, Some(&caio), Some(&token), 1)).await;
    assert_eq!(deleted.status(), StatusCode::OK);
    assert_eq!(
        body(deleted).await,
        r#"{"result":"deleted","version":1,"message":"Item deleted."}"#
    );
    let Some((actor, Edit::DeleteItems(deletion))) = editor.0.lock().unwrap().last().cloned()
    else {
        panic!("no deletion");
    };
    assert_eq!(actor, StaffId(3));
    assert_eq!(deletion.items, [ItemId(4)]);
}

const COPIES: &str = "/equipe/acervo/exemplares/codigos";

#[tokio::test]
async fn the_grid_gets_free_barcodes_for_its_new_copies() {
    let app = app();
    let uri = format!("{COPIES}?de=000122&quantos=3");
    assert_eq!(
        send(&app, get(&uri, None, None)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    // Deleting Items alone is not cataloguing.
    let duda = signed_in_as(&app, "duda").await;
    assert_eq!(
        send(&app, get(&uri, Some(&duda), None)).await.status(),
        StatusCode::FORBIDDEN
    );
    let ana = signed_in(&app).await;
    // The grid's "+N rows" asks this route for the first barcode's run (item 34).
    let grid = body(
        send(
            &app,
            get("/equipe/acervo/instancia/10/exemplares", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(grid.contains(r#" data-barcodes="/equipe/acervo/exemplares/codigos""#));
    assert!(grid.contains(r#"<input type="text" class="grid-add-barcode" maxlength="64""#));
    // The stub holds 000123 and 000124, which are passed over (item 36).
    let response = send(&app, get(&uri, Some(&ana), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let answer: serde_json::Value = serde_json::from_str(&body(response).await).unwrap();
    assert_eq!(
        answer["barcodes"],
        serde_json::json!(["000122", "000125", "000126"])
    );
    assert_eq!(answer["skipped"], 2);
    assert!(
        answer["message"].as_str().unwrap().contains('2'),
        "{answer}"
    );
    let free = send(
        &app,
        get(&format!("{COPIES}?de=X9&quantos=1"), Some(&ana), None),
    )
    .await;
    let answer: serde_json::Value = serde_json::from_str(&body(free).await).unwrap();
    assert_eq!(answer["skipped"], 0);
    assert_eq!(answer["message"], "");
    for (query, reason) in [
        ("de=ABC&quantos=2", "no-number"),
        ("de=&quantos=2", "bad-start"),
        ("de=A1&quantos=0", "bad-count"),
        ("de=A1&quantos=501", "bad-count"),
        ("de=A1&quantos=dez", "bad-count"),
    ] {
        let response = send(&app, get(&format!("{COPIES}?{query}"), Some(&ana), None)).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}"
        );
        let answer: serde_json::Value = serde_json::from_str(&body(response).await).unwrap();
        assert_eq!(answer["reason"], reason, "{query}");
        assert!(!answer["message"].as_str().unwrap().is_empty(), "{query}");
    }
}
