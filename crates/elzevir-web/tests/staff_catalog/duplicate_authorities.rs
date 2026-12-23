// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of likely duplicate authorities (docs/specs/catalog/authority-merge.md,
//! items 17 and 18).

use elzevir_app::authority_duplicates::DistinctAuthorities;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::catalog::AgentId;

use super::*;

const LIST: &str = "/equipe/acervo/autoridades/duplicadas";

fn list_token(page: &str) -> String {
    page.split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_list_groups_spellings_and_shared_identifiers_and_offers_the_merge() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get(LIST, Some(&ana), None)).await).await;
    assert!(page.contains("Likely duplicate authorities"));
    assert!(page.contains("2 groups"));
    // The agents first: four Works name them, three the subjects.
    let agents = page.find("Same heading").unwrap();
    let subjects = page
        .find("Same identifier http://id.loc.gov/authorities/subjects/sh0001")
        .unwrap();
    assert!(agents < subjects);
    // The most used is kept; the other opens the merge dialog with it chosen.
    assert!(
        page.contains(
            r#"data-merge="/equipe/acervo/autoridade/2/fundir" data-choose="bf:Agent/1""#
        )
    );
    assert!(
        page.contains(r#"data-merge="/equipe/acervo/assunto/1/fundir" data-choose="bf:Subject/2""#)
    );
    assert!(!page.contains(r#"data-merge="/equipe/acervo/autoridade/1/fundir""#));
    assert_eq!(page.matches("Most used").count(), 2);
    assert!(page.contains("Agent · 3 Works"));
    // A subject's vocabulary tells two equal headings apart.
    assert!(page.contains("Subject · lcsh · 1 Work"));
    // An organization of the same words is another kind and stays out.
    assert!(!page.contains("data-merge=\"/equipe/acervo/autoridade/3/fundir\""));
    assert!(page.contains(r#"name="one" value="a2""#));
    assert!(page.contains(r#"name="others" value="a2""#));
    assert!(page.contains(r#"name="others" value="s2""#));
    assert!(page.contains(r#"<dialog class="move-dialog""#));
    // One page holds every group, so there is no next page.
    assert!(!page.contains("pagina=2"));
}

#[tokio::test]
async fn the_list_needs_a_session_and_the_cataloguing_permission() {
    let app = app();
    let anonymous = send(&app, get(LIST, None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    let bia = signed_in_as(&app, "bia").await;
    let reader = send(&app, get(LIST, Some(&bia), None)).await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn not_the_same_keeps_an_authority_apart_from_its_group() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = list_token(&body(send(&app, get(LIST, Some(&ana), None)).await).await);

    let wrong = send(
        &app,
        post_form(LIST, Some(&ana), "csrf=x&pagina=1&one=a2&others=a1"),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let unreadable = send(
        &app,
        post_form(
            LIST,
            Some(&ana),
            &format!("csrf={token}&pagina=1&one=a2&others=x1"),
        ),
    )
    .await;
    assert_eq!(unreadable.status(), StatusCode::BAD_REQUEST);
    assert!(editor.0.lock().unwrap().is_empty());

    let marked = send(
        &app,
        post_form(
            LIST,
            Some(&ana),
            &format!("csrf={token}&pagina=2&one=a2&others=a1%2Ca5"),
        ),
    )
    .await;
    assert_eq!(marked.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        marked.headers()[header::LOCATION],
        "/equipe/acervo/autoridades/duplicadas?pagina=2"
    );
    let (_, edit) = editor.0.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        edit,
        Edit::Distinct(Box::new(DistinctAuthorities {
            one: LinkedAuthority::Agent(AgentId(2)),
            others: vec![
                LinkedAuthority::Agent(AgentId(1)),
                LinkedAuthority::Agent(AgentId(5))
            ],
        }))
    );

    // An authority merged away since the list was read.
    let gone = send(
        &app,
        post_form(
            LIST,
            Some(&ana),
            &format!("csrf={token}&pagina=1&one=a404&others=a1"),
        ),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    assert!(body(gone).await.contains("no longer exists"));

    let bia = signed_in_as(&app, "bia").await;
    let bia_token = page_token(&app, &bia).await;
    let reader = send(
        &app,
        post_form(
            LIST,
            Some(&bia),
            &format!("csrf={bia_token}&one=a2&others=a1"),
        ),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_same_identifier_is_a_list_of_its_own_that_the_hub_counts() {
    let app = app();
    let ana = signed_in(&app).await;
    let hub = body(send(&app, get("/equipe/modulo/autoridades", Some(&ana), None)).await).await;
    let href = "/equipe/acervo/autoridades/duplicadas?motivo=identificador";
    assert!(hub.contains(href), "{hub}");
    assert!(hub.contains("1 group of authorities with the same identifier"));
    let page = body(send(&app, get(href, Some(&ana), None)).await).await;
    assert!(page.contains("1 group<"), "{page}");
    assert!(page.contains(r#"data-merge="/equipe/acervo/assunto/1/fundir""#));
    assert!(!page.contains("Same heading"));
    assert!(page.contains(&format!(r#"<a href="{href}" aria-current="page">"#)));

    // "Not the same" comes back to the same list.
    let token = list_token(&page);
    let marked = send(
        &app,
        post_form(
            LIST,
            Some(&ana),
            &format!("csrf={token}&pagina=1&motivo=identificador&one=s1&others=s2"),
        ),
    )
    .await;
    assert_eq!(marked.headers()[header::LOCATION], href);
}
