// SPDX-License-Identifier: GPL-3.0-or-later
//! The plan of linking catalog headings to authority records, and its confirmation
//! (docs/specs/catalog/authority-merge.md, item 33).

use elzevir_app::authority_linking::{HeadingLink, RecordLinking};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::catalog::AgentId;

use super::*;

const PAGE: &str = "/equipe/acervo/autoridades/ligar";

fn field(page: &str, name: &str) -> String {
    page.split(&format!(r#"name="{name}" value=""#))
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_page_shows_the_plan_before_anything_is_written() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(PAGE, Some(&ana), None)).await).await;
    assert!(page.contains("Link headings to authority records"));
    assert!(page.contains(
        "3 record authorities compared · 1 heading to link · 1 ambiguous · 2 records found nothing"
    ));
    assert!(page.contains("Ribeyro, Lia</span> <span aria-hidden=\"true\">→</span>"));
    assert!(page.contains("Ribeiro, Lia, 1950-</span> <span class=\"muted\">· 3 Works"));
    assert!(page.contains(
        "Silva, José</span> <span class=\"muted\">· Silva, José, 1900-1970 · Silva, José, 1950-"
    ));
    assert!(page.contains("Link 1 heading"));
    assert_eq!(field(&page, "stamp").len(), 64);
    assert!(editor.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_page_needs_a_session_and_the_cataloguing_permission() {
    let app = app();
    let anonymous = send(&app, get(PAGE, None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    let bia = signed_in_as(&app, "bia").await;
    let reader = send(&app, get(PAGE, Some(&bia), None)).await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
    let token = page_token(&app, &bia).await;
    let denied = send(
        &app,
        post_form(PAGE, Some(&bia), &format!("csrf={token}&stamp=x")),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn confirming_sends_the_plan_shown_and_a_changed_plan_is_shown_again() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(PAGE, Some(&ana), None)).await).await;
    let (token, stamp) = (field(&page, "csrf"), field(&page, "stamp"));

    let wrong = send(
        &app,
        post_form(PAGE, Some(&ana), &format!("csrf=x&stamp={stamp}")),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let changed = send(
        &app,
        post_form(PAGE, Some(&ana), &format!("csrf={token}&stamp=0000")),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::CONFLICT);
    assert!(
        body(changed)
            .await
            .contains("The catalog changed since this plan was shown")
    );
    assert!(editor.0.lock().unwrap().is_empty());

    let done = send(
        &app,
        post_form(PAGE, Some(&ana), &format!("csrf={token}&stamp={stamp}")),
    )
    .await;
    assert_eq!(done.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        done.headers()[header::LOCATION],
        format!("{PAGE}?ligadas=1")
    );
    let (_, edit) = editor.0.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        edit,
        Edit::LinkToRecords(Box::new(
            RecordLinking::new(vec![HeadingLink {
                from: LinkedAuthority::Agent(AgentId(21)),
                from_version: 1,
                into: LinkedAuthority::Agent(AgentId(20)),
                into_version: 1,
            }])
            .unwrap()
        ))
    );
    let after = body(send(&app, get(&format!("{PAGE}?ligadas=1"), Some(&ana), None)).await).await;
    assert!(after.contains("One heading linked."));
    let hub = body(send(&app, get("/equipe/modulo/autoridades", Some(&ana), None)).await).await;
    assert!(hub.contains(&format!(r#"href="{PAGE}""#)));
    // The hub counts what the list links as it opens, and not the ambiguous heading.
    assert!(hub.contains("1 heading to link to its authority record"));
}
