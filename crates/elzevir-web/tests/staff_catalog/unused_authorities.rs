// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities no Work names, with Delete (docs/specs/catalog/authority-merge.md,
//! items 23 to 27), and the headings without an authority record (items 50 to 53).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_domain::catalog::{AgentId, SubjectId};

use super::*;

const LIST: &str = "/equipe/acervo/autoridades/sem-uso";

fn list_token(page: &str) -> String {
    page.split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_list_reads_by_heading_and_names_what_a_record_keeps() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(LIST, Some(&ana), None)).await).await;
    assert!(page.contains("Authorities no Work names"));
    assert!(page.contains("3 unused authorities"));
    assert!(page.contains("One more has its own authority record"));
    let order: Vec<_> = ["Botelho, Ana", "Cardoso, Rui", "Pomares"]
        .iter()
        .map(|heading| page.find(heading).unwrap())
        .collect();
    assert!(order.is_sorted());
    assert!(page.contains("Agent · 2 variant forms"));
    assert!(page.contains("Subject · lcsh"));
    assert!(page.contains(
        r#"name="key" value="a5.1" form="unused-selected" aria-label="Select Botelho, Ana""#
    ));
    assert!(page.contains(r#"<form id="unused-selected""#));
    assert!(page.contains(r#"name="one" value="s4.1""#));
    assert!(page.contains("Delete selected"));
    assert!(!page.contains("pagina=2"));
}

#[tokio::test]
async fn those_with_a_record_have_a_list_of_their_own_that_deletes_the_record_too() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let recorded = format!("{LIST}?registro=sim");
    let bare = body(send(&app, get(LIST, Some(&ana), None)).await).await;
    assert!(bare.contains(&format!(r#"<a href="{recorded}">See them</a>"#)));
    assert!(!bare.contains("Dantas, Eva"));

    let page = body(send(&app, get(&recorded, Some(&ana), None)).await).await;
    assert!(page.contains("Authorities with a record that no Work names"));
    assert!(page.contains("cannot be undone here"));
    assert!(page.contains("One unused authority"));
    assert!(page.contains("Dantas, Eva") && !page.contains("Pomares"));
    assert!(page.contains(&format!(
        r#"<a href="{LIST}">Authorities without a record</a>"#
    )));
    assert_eq!(
        page.matches(r#"<input type="hidden" name="registro" value="sim">"#)
            .count(),
        2
    );

    let token = list_token(&page);
    let form = format!("csrf={token}&registro=sim&pagina=1&one=a9.1");
    let done = send(&app, post_form(LIST, Some(&ana), &form)).await;
    assert_eq!(done.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        done.headers()["location"],
        format!("{LIST}?registro=sim&pagina=1&excluidas=1")
    );
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, elzevir_app::editing::Edit::DeleteUnused(deletion)))
            if deletion.with_records && deletion.authorities[0].heading == "Dantas, Eva"
    ));
}

#[tokio::test]
async fn the_authorities_hub_counts_the_list_as_it_opens() {
    let app = app();
    let ana = signed_in(&app).await;
    let hub = body(send(&app, get("/equipe/modulo/autoridades", Some(&ana), None)).await).await;
    assert!(
        hub.contains(&format!(
            r#"<a href="{LIST}">3 authorities no Work names</a>"#
        )),
        "{hub}"
    );
}

#[tokio::test]
async fn the_list_needs_a_session_and_the_cataloguing_permission() {
    let app = app();
    let anonymous = send(&app, get(LIST, None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    let bia = signed_in_as(&app, "bia").await;
    let reader = send(&app, get(LIST, Some(&bia), None)).await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let bia_token = page_token(&app, &bia).await;
    let denied = send(
        &app,
        post_form(LIST, Some(&bia), &format!("csrf={bia_token}&one=a5.1")),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn delete_sends_the_rows_with_their_headings_and_answers_each_refusal() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = list_token(&body(send(&app, get(LIST, Some(&ana), None)).await).await);

    let wrong = send(&app, post_form(LIST, Some(&ana), "csrf=x&one=a5.1")).await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let unreadable = send(
        &app,
        post_form(LIST, Some(&ana), &format!("csrf={token}&key=x5.1")),
    )
    .await;
    assert_eq!(unreadable.status(), StatusCode::BAD_REQUEST);
    let nothing = send(
        &app,
        post_form(LIST, Some(&ana), &format!("csrf={token}&pagina=1")),
    )
    .await;
    assert_eq!(nothing.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(nothing)
            .await
            .contains("Select at least one authority")
    );
    assert!(editor.0.lock().unwrap().is_empty());

    let selected = send(
        &app,
        post_form(
            LIST,
            Some(&ana),
            &format!("csrf={token}&pagina=1&key=a5.1&key=s4.1"),
        ),
    )
    .await;
    assert_eq!(selected.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        selected.headers()[header::LOCATION],
        format!("{LIST}?pagina=1&excluidas=2")
    );
    let (_, edit) = editor.0.lock().unwrap().last().cloned().unwrap();
    let deleted = |authority, heading: &str| DeletedAuthority {
        authority,
        version: 1,
        heading: heading.to_owned(),
    };
    assert_eq!(
        edit,
        Edit::DeleteUnused(Box::new(
            AuthorityDeletion::new(vec![
                deleted(LinkedAuthority::Agent(AgentId(5)), "Botelho, Ana"),
                deleted(LinkedAuthority::Subject(SubjectId(4)), "Pomares"),
            ])
            .unwrap()
        ))
    );
    let done = body(
        send(
            &app,
            get(&format!("{LIST}?pagina=1&excluidas=2"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(done.contains("2 authorities deleted."));

    // A Work named Cardoso since the list was read: nothing goes, and the list says why.
    let in_use = send(
        &app,
        post_form(LIST, Some(&ana), &format!("csrf={token}&key=a5.1&key=a7.1")),
    )
    .await;
    assert_eq!(in_use.status(), StatusCode::CONFLICT);
    let in_use = body(in_use).await;
    assert!(in_use.contains("A Work now names “Cardoso, Rui”. Nothing was deleted."));
    assert!(in_use.contains("3 unused authorities"));

    // A version the list no longer has: the list was out of date.
    let stale = send(
        &app,
        post_form(LIST, Some(&ana), &format!("csrf={token}&one=a5.0")),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert!(body(stale).await.contains("The list was out of date"));
    assert_eq!(editor.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_authorities_hub_links_the_list_for_catalogers() {
    let app = app();
    let ana = signed_in(&app).await;
    let hub = body(send(&app, get("/equipe/modulo/autoridades", Some(&ana), None)).await).await;
    assert!(hub.contains(r#"href="/equipe/acervo/autoridades/sem-uso""#));
}

const UNRECORDED: &str = "/equipe/acervo/autoridades/sem-registro";

#[tokio::test]
async fn the_headings_without_a_record_are_listed_by_page_with_their_works_and_merge() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(UNRECORDED, Some(&ana), None)).await).await;
    assert!(page.contains("<h1>Headings without an authority record</h1>"));
    assert!(page.contains("102 headings, page 1 of 2"));
    assert!(page.contains("Botelho, Ana"));
    assert!(page.contains("Agent · 9 Works"));
    assert!(page.contains(r#"data-works="/equipe/acervo/autoridade/5/obras""#));
    assert!(page.contains(r#"data-merge="/equipe/acervo/autoridade/5/fundir""#));
    assert!(page.contains(r#"<a href="/equipe/acervo/autoridades/ligar">"#));
    assert!(
        page.contains(
            r#"<a href="/equipe/acervo/autoridades/sem-registro?pagina=2" rel="next">Next"#
        )
    );
    // A page past the end shows the last one, which has no next.
    let last = body(
        send(
            &app,
            get(&format!("{UNRECORDED}?pagina=9"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(last.contains("102 headings, page 2 of 2"));
    assert!(last.contains("Subject · lcsh · 1 Work"));
    assert!(!last.contains("pagina=3"));
    // The hub counts what the list holds.
    let hub = body(send(&app, get("/equipe/modulo/autoridades", Some(&ana), None)).await).await;
    assert!(hub.contains("102 headings without an authority record"));
}

#[tokio::test]
async fn the_headings_without_a_record_need_the_cataloguing_permission() {
    let app = app();
    let outside = send(&app, get(UNRECORDED, None, None)).await;
    assert_eq!(outside.status(), StatusCode::SEE_OTHER);
    let bia = signed_in_as(&app, "bia").await;
    let refused = send(&app, get(UNRECORDED, Some(&bia), None)).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}
