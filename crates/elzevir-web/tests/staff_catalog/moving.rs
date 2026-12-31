// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving Items and Instances from the canvas (docs/specs/catalog/moving.md).

use elzevir_app::instance_move::EmptiedWork;

use super::*;

#[tokio::test]
async fn an_item_moves_to_another_record_from_its_dialog() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(r#"<dialog class="move-dialog" aria-labelledby="move-title"></dialog>"#));
    assert!(page.contains(r#"draggable="true""#));
    assert!(page.contains(r#"data-action="move-item""#));

    // Typed or dropped: the destination is read and both records are named.
    let uri = "/equipe/acervo/exemplar/3/mover";
    let dialog = body(
        send(
            &app,
            get(&format!("{uri}?para=bf:Instance/11"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(dialog.contains(
        r#"data-endpoint="/equipe/acervo/exemplar/3/mover" data-version="1" data-to="11""#
    ));
    assert!(dialog.contains("<strong>000123</strong>"));
    assert!(dialog.contains("Dom Casmurro (2a ed.)"));
    assert!(dialog.contains("Garnier, 1900"));
    assert!(dialog.contains("1 hold names this item and moves with it."));
    assert!(dialog.contains(r#"<button type="button" class="move-confirm" autofocus>"#));
    // Its own barcode names its own record; an unknown code names none.
    let same = body(send(&app, get(&format!("{uri}?para=000123"), Some(&ana), None)).await).await;
    assert!(same.contains("The item already belongs to this record."));
    assert!(same.contains(r#"class="move-confirm" disabled"#));
    let unknown = body(
        send(
            &app,
            get(&format!("{uri}?para=bf:Instance/99"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(unknown.contains("Nothing matches. Try other words from the title or the author."));
    let empty = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(empty.contains("drop the item on a record"));
    assert!(!empty.contains("move-problem\" role=\"alert\">No"));
    let gone = send(
        &app,
        get("/equipe/acervo/exemplar/99/mover", Some(&ana), None),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let moved = send(
        &app,
        post_json(uri, Some(&ana), Some(&token), r#"{"version": 1, "to": 11}"#),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    assert_eq!(body(moved).await, r#"{"from":10,"to":11,"holds":1}"#);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::MoveItem(movement))) if movement.item == ItemId(3) && movement.to == InstanceId(11) && movement.version == 1
    ));
    let stale = send(
        &app,
        post_json(uri, Some(&ana), Some(&token), r#"{"version": 0, "to": 11}"#),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn readers_cannot_move_an_item() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    // The dialog's frame is there for the read-only Works dialog (authorities.md,
    // item 28), but nothing opens a move in it.
    assert!(!page.contains(r#"data-action="move-instance""#));
    assert!(!page.contains(r#"draggable="true""#));
    assert!(!page.contains(r#"data-action="move-item""#));
    let dialog = send(
        &app,
        get("/equipe/acervo/exemplar/3/mover", Some(&bia), None),
    )
    .await;
    assert_eq!(dialog.status(), StatusCode::FORBIDDEN);
    let token = page_token(&app, &bia).await;
    let moved = send(
        &app,
        post_json(
            "/equipe/acervo/exemplar/3/mover",
            Some(&bia),
            Some(&token),
            r#"{"version": 1, "to": 11}"#,
        ),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_instance_moves_to_another_work_from_its_dialog() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(r#"data-action="move-instance" data-instance="#));
    assert!(page.contains(r#"<div class="card-top" draggable="true">"#));

    // A Work of two Instances: no question, and the destination's family is opened after.
    let uri = "/equipe/acervo/instancia/10/mover";
    let dialog = body(
        send(
            &app,
            get(&format!("{uri}?para=bf:Work/2"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(dialog.contains(
        r#"data-endpoint="/equipe/acervo/instancia/10/mover" data-version="1" data-to="2" data-family="/equipe/acervo?at="#
    ));
    assert!(dialog.contains("#f-w2"));
    assert!(dialog.contains("Memórias póstumas de Brás Cubas"));
    assert!(dialog.contains("Work 2"));
    assert!(dialog.contains("It has no items."));
    assert!(!dialog.contains("Remove the Work?"));
    assert!(dialog.contains(r#"<button type="button" class="move-confirm" autofocus>"#));
    // A barcode names the Work of its Instance: here its own.
    let same = body(send(&app, get(&format!("{uri}?para=000123"), Some(&ana), None)).await).await;
    assert!(same.contains("The Instance already belongs to this Work."));
    assert!(same.contains(r#"class="move-confirm" disabled"#));
    let unknown = body(
        send(
            &app,
            get(&format!("{uri}?para=bf:Work/99"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(unknown.contains("Nothing matches. Try other words from the title or the author."));
    let gone = send(
        &app,
        get("/equipe/acervo/instancia/99/mover", Some(&ana), None),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    // The last Instance of its Work: "Remove the Work?", unanswered, holds "Move" back.
    let last = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/12/mover?para=000123",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(last.contains(r#"data-to="1""#));
    assert!(last.contains(r#"data-ask="1" data-ready="1""#));
    assert!(last.contains("<legend>Delete the Work?</legend>"));
    assert!(last.contains(r#"<input type="radio" name="emptied" value="Remove">"#));
    assert!(last.contains(r#"<input type="radio" name="emptied" value="Keep">"#));
    assert!(last.contains(r#"<button type="button" class="move-confirm" disabled>"#));

    let token = page_token(&app, &ana).await;
    let moved = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/12/mover",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "to": 1, "emptied": "Remove"}"#,
        ),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    assert_eq!(body(moved).await, r#"{"from":2,"to":1,"removed":true}"#);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::MoveInstance(movement)))
            if movement.instance == InstanceId(12)
                && movement.to == WorkId(1)
                && movement.emptied == EmptiedWork::Remove
    ));
    // Without an answer the Work stays.
    let kept = send(
        &app,
        post_json(uri, Some(&ana), Some(&token), r#"{"version": 1, "to": 2}"#),
    )
    .await;
    assert_eq!(body(kept).await, r#"{"from":2,"to":2,"removed":false}"#);
    let stale = send(
        &app,
        post_json(uri, Some(&ana), Some(&token), r#"{"version": 0, "to": 2}"#),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_work_without_instances_gets_a_first_one_from_its_own_form() {
    let app = app();
    let ana = signed_in(&app).await;
    let form = body(
        send(
            &app,
            get("/equipe/acervo/obra/2/nova-instancia", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(r#"data-endpoint="/equipe/acervo/obra/2/instancias""#));
    assert!(form.contains("Memórias póstumas de Brás Cubas"));
    let gone = send(
        &app,
        get("/equipe/acervo/obra/99/nova-instancia", Some(&ana), None),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn readers_cannot_move_an_instance() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!page.contains(r#"data-action="move-instance""#));
    for uri in [
        "/equipe/acervo/instancia/10/mover",
        "/equipe/acervo/obra/2/nova-instancia",
    ] {
        let refused = send(&app, get(uri, Some(&bia), None)).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    let token = page_token(&app, &bia).await;
    let moved = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10/mover",
            Some(&bia),
            Some(&token),
            r#"{"version": 1, "to": 2}"#,
        ),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_title_or_an_author_lists_destinations_to_choose_from() {
    let app = app();
    let ana = signed_in(&app).await;
    // The search finds Instance 20 of Work 2 (the fake index's one hit).
    let works = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/mover?para=Mem%C3%B3rias",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(
        works.contains(r#"<button type="button" class="move-choice" data-choose="bf:Work/2">"#)
    );
    assert!(works.contains("Memórias póstumas de Brás Cubas"));
    assert!(works.contains("Choose one of those found below."));
    assert!(!works.contains("Nothing matches"));
    assert!(works.contains(r#"placeholder="Title or author""#));
    // Its own Work is left out: from Work 2 nothing else is found.
    let own = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/12/mover?para=Mem%C3%B3rias",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(!own.contains("move-choice"));
    assert!(own.contains("Nothing matches. Try other words from the title or the author."));

    let records = body(
        send(
            &app,
            get(
                "/equipe/acervo/exemplar/3/mover?para=Mem%C3%B3rias",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(records.contains(r#"data-choose="bf:Instance/20""#));
    assert!(records.contains("record 20"));
}

#[tokio::test]
async fn a_work_moves_to_another_hub_or_out_of_its_own_from_its_dialog() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(r#"data-action="move-work" data-work="#));
    let dialog = async |uri: &str| body(send(&app, get(uri, Some(&ana), None)).await).await;

    // Opened by its button: nothing chosen, and the way out of the Hub is one press away.
    let uri = "/equipe/acervo/obra/202/mover";
    let opened = dialog(uri).await;
    assert!(opened.contains("Diary of a wimpy kid"));
    assert!(
        opened.contains(r#"class="move-choice" data-choose="bf:Hub/none">Take it out of the Hub<"#)
    );
    assert!(opened.contains(r#"class="move-confirm" disabled"#));

    let out = dialog(&format!("{uri}?para=bf:Hub/none")).await;
    assert!(out.contains("#f-w202"));
    assert!(!out.contains("data-to="));
    assert!(!out.contains("Take it out of the Hub"));
    assert!(!out.contains("What happens to the Hub?"));
    assert!(out.contains(r#"class="move-confirm" autofocus"#));

    let same = dialog(&format!("{uri}?para=bf:Hub/16")).await;
    assert!(same.contains("The Work is already there."));
    assert!(same.contains(r#"class="move-confirm" disabled"#));
    let unknown = dialog(&format!("{uri}?para=bf:Hub/99")).await;
    assert!(unknown.contains("Nothing matches."));

    // A Work in none goes into a Hub; it has nothing to be taken out of.
    let into = dialog("/equipe/acervo/obra/1/mover?para=bf:Hub/16").await;
    assert!(into.contains(r#"data-to="16""#));
    assert!(into.contains("#f-h16"));
    assert!(into.contains("In no Hub"));
    assert!(!into.contains("bf:Hub/none"));

    // The last Work of its Hub: the question holds "Move" back.
    let last = dialog("/equipe/acervo/obra/204/mover?para=bf:Hub/none").await;
    assert!(last.contains("What happens to the Hub?"));
    assert!(last.contains(r#"<input type="radio" name="emptied" value="Remove">"#));
    assert!(last.contains(r#"class="move-confirm" disabled"#));

    let gone = send(&app, get("/equipe/acervo/obra/99/mover", Some(&ana), None)).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    let token = page_token(&app, &ana).await;
    let post = async |sent: &str| send(&app, post_json(uri, Some(&ana), Some(&token), sent)).await;
    let moved = post(r#"{"version": 1, "to": null, "emptied": "Remove"}"#).await;
    assert_eq!(body(moved).await, r#"{"from":16,"to":null,"removed":true}"#);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::MoveWork(movement)))
            if movement.work == WorkId(202) && movement.to.is_none()
    ));
    let stale = post(r#"{"version": 0, "to": 16}"#).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn readers_cannot_move_a_work() {
    let app = app();
    let bia = signed_in_as(&app, "bia").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&bia), None)).await).await;
    assert!(!page.contains(r#"data-action="move-work""#));
    let uri = "/equipe/acervo/obra/202/mover";
    let refused = send(&app, get(uri, Some(&bia), None)).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let token = page_token(&app, &bia).await;
    let sent = r#"{"version": 1, "to": null}"#;
    let moved = send(&app, post_json(uri, Some(&bia), Some(&token), sent)).await;
    assert_eq!(moved.status(), StatusCode::FORBIDDEN);
}
