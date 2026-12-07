// SPDX-License-Identifier: GPL-3.0-or-later
//! The "In:" lines of an Instance block and the parts dialog of a host
//! (docs/specs/catalog/parts-and-host.md, items 19 and 20).

use std::collections::BTreeMap;

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::host_view::{
    DescribedHost, HostEntry, HostParts, HostReader, InstanceHosts, LinkedInstance, PartEntry,
    ShownHost,
};
use elzevir_domain::catalog::HubId;

use super::*;

/// Instance 10 ("Dom Casmurro") is in Instance 20 and in a journal described only; a
/// fourth entry names nothing but control numbers. Instance 20 has two parts.
struct Hosts;

fn linked(id: i64, title: &str, hub: Option<(HubId, &str)>) -> LinkedInstance {
    LinkedInstance {
        instance: InstanceId(id),
        title: title.to_owned(),
        work: WorkId(id / 10),
        work_title: title.to_owned(),
        hub: hub.map(|(hub, title)| (hub, title.to_owned())),
    }
}

impl HostReader for Hosts {
    fn hosts_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, InstanceHosts>, CatalogReadError> {
        let mut found = BTreeMap::new();
        if instances.contains(&InstanceId(10)) {
            found.insert(
                InstanceId(10),
                InstanceHosts {
                    entries: vec![
                        HostEntry {
                            relationship: None,
                            host: ShownHost::Linked(linked(20, "Livro 002", None)),
                            place: Some("v. 1, p. 3-9".to_owned()),
                        },
                        HostEntry {
                            relationship: Some("Separata de".to_owned()),
                            host: ShownHost::Described(DescribedHost {
                                title: Some("Revista inventada".to_owned()),
                                author: Some("Sociedade Fictícia".to_owned()),
                                publication: Some("Cidade, 2020".to_owned()),
                                numbers: Vec::new(),
                            }),
                            place: None,
                        },
                        HostEntry {
                            relationship: None,
                            host: ShownHost::Described(DescribedHost {
                                numbers: vec!["(XX-Ficticia)900".to_owned(), "901".to_owned()],
                                ..DescribedHost::default()
                            }),
                            place: Some("v. 2".to_owned()),
                        },
                    ],
                    parts: 0,
                },
            );
        }
        if instances.contains(&InstanceId(20)) {
            found.insert(
                InstanceId(20),
                InstanceHosts {
                    entries: Vec::new(),
                    parts: 2,
                },
            );
        }
        Ok(found)
    }

    fn parts_of(&self, host: InstanceId) -> Result<Option<HostParts>, CatalogReadError> {
        if host != InstanceId(20) {
            return Ok(None);
        }
        Ok(Some(HostParts {
            host: linked(20, "Livro 002", None),
            total: 302,
            parts: vec![
                PartEntry {
                    part: linked(10, "Dom Casmurro", None),
                    place: Some("v. 1, p. 3-9".to_owned()),
                },
                PartEntry {
                    part: linked(40, "Livro 004", Some((HubId(7), "Obra reunida"))),
                    place: None,
                },
            ],
        }))
    }
}

fn hosted_app() -> Router {
    router(state(Arc::new(common::Editor::default())).with_hosts(Arc::new(Hosts)))
}

#[tokio::test]
async fn an_instance_block_shows_its_hosts_and_a_host_its_parts_button() {
    let app = hosted_app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    // A linked host links to its family, with the place in it (item 19).
    assert!(
        page.contains(r#"<span class="field-label">In</span>"#),
        "{page}"
    );
    assert!(
        page.contains(r#"#f-w2">Livro 002</a> <span class="host-place">· v. 1, p. 3-9</span>"#)
    );
    // A described host shows its title, author and publication as text, under its
    // relationship text.
    assert!(page.contains(r#"<span class="field-label">Separata de</span>"#));
    assert!(page.contains(
        r#"<span class="field-value">Revista inventada <span class="muted">· Sociedade Fictícia · Cidade, 2020</span></span>"#
    ));
    // An entry without a title shows its control numbers.
    assert!(page.contains("(XX-Ficticia)900, 901 <span class=\"host-place\">· v. 2</span>"));
    // A host has its parts button (item 20).
    assert!(
        page.contains(
            r#"data-action="host-parts" data-parts="/equipe/acervo/instancia/20/partes""#
        )
    );
    assert!(page.contains("Parts (2)"));
    assert_eq!(page.matches(r#"data-action="host-parts""#).count(), 1);
}

#[tokio::test]
async fn the_parts_dialog_lists_parts_by_title_with_their_places_and_counts_the_rest() {
    let app = hosted_app();
    let ana = signed_in(&app).await;
    let dialog = body(
        send(
            &app,
            get("/equipe/acervo/instancia/20/partes", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(dialog.contains("Parts of the record"));
    assert!(dialog.contains("Livro 002"));
    assert!(dialog.contains("· 302 parts"));
    assert!(dialog.contains(r#"#f-w1" class="move-title">Dom Casmurro</a> <span class="muted">· v. 1, p. 3-9</span>"#), "{dialog}");
    // A part whose Work is in a Hub opens the Hub's family.
    assert!(dialog.contains("#f-h7\""));
    assert!(dialog.contains("300 more parts are not listed"));
}

#[tokio::test]
async fn the_parts_dialog_needs_a_session_and_a_known_host() {
    let app = hosted_app();
    let anonymous = send(&app, get("/equipe/acervo/instancia/20/partes", None, None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
    let ana = signed_in(&app).await;
    let unknown = send(
        &app,
        get("/equipe/acervo/instancia/99/partes", Some(&ana), None),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    // Without hosts the canvas shows none and the dialog is not there.
    let plain = super::app();
    let ana = signed_in(&plain).await;
    let page = body(send(&plain, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(!page.contains("host-entry"));
    let none = send(
        &plain,
        get("/equipe/acervo/instancia/20/partes", Some(&ana), None),
    )
    .await;
    assert_eq!(none.status(), StatusCode::NOT_FOUND);
}
