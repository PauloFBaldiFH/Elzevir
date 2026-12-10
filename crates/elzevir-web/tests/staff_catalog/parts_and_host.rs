// SPDX-License-Identifier: GPL-3.0-or-later
//! The "In:" lines of an Instance block and the parts dialog of a host, the "Contained
//! in" field, "New part" and the OPAC record (docs/specs/catalog/parts-and-host.md, items
//! 19 to 24).

use std::collections::BTreeMap;

use elzevir_app::catalog::{CatalogReadError, InstanceChange};
use elzevir_app::host_editing::{HostDescription, HostTarget};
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
        opac_hidden: false,
    }
}

/// `linked`, hidden from the OPAC.
fn hidden(linked: LinkedInstance) -> LinkedInstance {
    LinkedInstance {
        opac_hidden: true,
        ..linked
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
                        HostEntry {
                            relationship: None,
                            host: ShownHost::Linked(hidden(linked(30, "Livro 003", None))),
                            place: None,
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
            hidden: 1,
            parts: vec![
                PartEntry {
                    part: linked(10, "Dom Casmurro", None),
                    place: Some("v. 1, p. 3-9".to_owned()),
                },
                PartEntry {
                    part: hidden(linked(40, "Livro 004", Some((HubId(7), "Obra reunida")))),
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
    // The staff search by the host's number finds them all, by title (item 25).
    assert!(dialog.contains(
        r#"<a href="/equipe/acervo?q=20&#38;in=host&#38;sort=title">Search every part of this record</a>"#
    ), "{dialog}");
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

#[tokio::test]
async fn the_instance_form_has_a_contained_in_field_with_a_record_chooser() {
    let app = app();
    let ana = signed_in(&app).await;
    let form = body(
        send(
            &app,
            get(
                "/equipe/acervo/instancia/10/campos?level=instance",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    // The field opens the relations (item 21).
    let (_, relations) = form
        .split_once(r#"class="form-section-heading">Relations<"#)
        .unwrap();
    let (hosts, _) = relations.split_once("</fieldset>").unwrap();
    assert!(
        hosts.contains(r#"data-change="Hosts" data-error="hosts""#),
        "{hosts}"
    );
    assert!(hosts.contains("<legend>Contained in</legend>"));
    assert!(hosts.contains(r#"data-action="choose-host">Choose a record…</button>"#));
    assert!(hosts.contains(r#"data-name="record" data-type="number""#));
    assert!(hosts.contains(r#"placeholder="Place in it (v. 2, p. 10-19)""#));
}

#[tokio::test]
async fn contained_in_rows_become_the_hosts_change_or_come_back_refused_by_row() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let rows = r#"{"version": 1, "changes": [{"Hosts": [
        {"kept": "0", "place": "v. 3"},
        {"kept": null, "record": 11, "title": null, "author": null, "publication": null, "issn": null, "isbn": null, "place": "p. 4"},
        {"kept": null, "record": null, "title": "Revista inventada", "author": null, "publication": "Cidade, 2024", "issn": "1234-5679", "isbn": null, "place": null}
    ]}]}"#;
    let saved = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10",
            Some(&ana),
            Some(&token),
            rows,
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::Instance(update))) = edits.last() else {
            panic!("not an Instance edit");
        };
        let [InstanceChange::Hosts(choices)] = update.changes.as_slice() else {
            panic!("not the hosts: {:?}", update.changes);
        };
        assert_eq!(
            choices.iter().map(|c| c.host.clone()).collect::<Vec<_>>(),
            [
                HostTarget::Kept(0),
                HostTarget::Record(InstanceId(11)),
                HostTarget::Described(HostDescription {
                    title: Some("Revista inventada".to_owned()),
                    publication: Some("Cidade, 2024".to_owned()),
                    issn: Some("1234-5679".to_owned()),
                    ..HostDescription::default()
                }),
            ]
        );
        assert_eq!(choices[1].place.as_deref(), Some("p. 4"));
    }
    // A description with no title and no identifier is refused before the store.
    let empty = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Hosts": [{"kept": null, "record": null, "author": "Só autor"}]}]}"#,
        ),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(empty)
            .await
            .contains(r#""field":"hosts","key":"edit-error-host-empty""#)
    );
    // The store's refusal names the row (item 22).
    let gone = send(
        &app,
        post_json(
            "/equipe/acervo/instancia/10",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Hosts": [{"kept": "0"}, {"kept": null, "record": 404}]}]}"#,
        ),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let gone = body(gone).await;
    assert!(
        gone.contains(r#""field":"hosts","key":"edit-error-host-unknown","message":"Row 2: This host is not in the catalog any more.","row":1"#),
        "{gone}"
    );
    // A Work has no host.
    let work = send(
        &app,
        post_json(
            "/equipe/acervo/obra/1",
            Some(&ana),
            Some(&token),
            r#"{"version": 1, "changes": [{"Hosts": [{"kept": "0"}]}]}"#,
        ),
    )
    .await;
    assert_eq!(work.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_host_dialog_finds_a_record_but_never_the_one_being_edited() {
    let app = app();
    let anonymous = send(
        &app,
        get("/equipe/acervo/instancia/10/obra-principal", None, None),
    )
    .await;
    assert_ne!(anonymous.status(), StatusCode::OK);
    let ana = signed_in(&app).await;
    let uri = "/equipe/acervo/instancia/10/obra-principal";
    let found = body(
        send(
            &app,
            get(&format!("{uri}?para=bf:Instance/11"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(found.contains(r#"class="move-form host-form" data-endpoint="/equipe/acervo/instancia/10/obra-principal" data-to="11" data-title="Dom Casmurro (2a ed.)""#), "{found}");
    assert!(
        found.contains(r#"<button type="button" class="host-confirm" autofocus>Choose</button>"#)
    );
    let itself = body(
        send(
            &app,
            get(&format!("{uri}?para=bf:Instance/10"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(itself.contains("A record cannot be contained in itself."));
    assert!(itself.contains(r#"class="host-confirm" disabled"#));
    let empty = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(empty.contains("No record chosen yet."));
    let gone = send(
        &app,
        get(
            "/equipe/acervo/instancia/99/obra-principal",
            Some(&ana),
            None,
        ),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn new_part_opens_a_new_family_already_contained_in_the_host() {
    let app = app();
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(r#"data-action="new-part" data-from="10" title="New record contained in this one">+ New part</button>"#), "{page}");
    let form = body(
        send(
            &app,
            get("/equipe/acervo/nova?parte_de=11", Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(form.contains(">New part<"), "{form}");
    let (_, hosts) = form.split_once(r#"data-change="Hosts""#).unwrap();
    let (hosts, _) = hosts.split_once("</fieldset>").unwrap();
    // The row names the host, chosen, with its place still to type (item 23).
    assert!(
        hosts.contains(r#"data-name="record" data-type="number" value="11""#),
        "{hosts}"
    );
    assert!(hosts.contains(
        r#"<span class="cell cell-host host-chosen"><button type="button" class="row-up""#
    ));
    assert!(hosts.contains(r#"<span class="host-label">Dom Casmurro (2a ed.)</span>"#));
    assert!(hosts.contains(r#"data-action="choose-host" hidden>"#));
    // Every new family has the field, without rows.
    let blank = body(send(&app, get("/equipe/acervo/nova", Some(&ana), None)).await).await;
    let (_, hosts) = blank.split_once(r#"data-change="Hosts""#).unwrap();
    let (rows, _) = hosts.split_once("<template>").unwrap();
    assert!(!rows.contains("cell-host"), "{rows}");
    // An unknown host is not found; a reader has no form.
    let gone = send(
        &app,
        get("/equipe/acervo/nova?parte_de=99", Some(&ana), None),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    let bia = signed_in_as(&app, "bia").await;
    let reader = send(
        &app,
        get("/equipe/acervo/nova?parte_de=11", Some(&bia), None),
    )
    .await;
    assert_eq!(reader.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_family_with_hosts_is_created_as_a_new_part_in_one_edit() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let family = |hosts: &str| {
        format!(
            r#"{{"work": [{{"Title": "Capítulo inventado"}}, {{"Classes": [{{"class": "Text"}}]}}], "instance": [{{"Hosts": [{hosts}]}}]}}"#
        )
    };
    let created = send(
        &app,
        post_json(
            "/equipe/acervo/nova",
            Some(&ana),
            Some(&token),
            &family(r#"{"kept": null, "record": 11, "place": " p. 11-30 "}"#),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::NewPart(part))) = edits.last() else {
            panic!("not a new part");
        };
        assert_eq!(part.record.work_title, "Capítulo inventado");
        assert_eq!(part.hosts[0].host, HostTarget::Record(InstanceId(11)));
        assert_eq!(part.hosts[0].place.as_deref(), Some("p. 11-30"));
    }
    // Without rows it stays an ordinary new family.
    let plain = send(
        &app,
        post_json("/equipe/acervo/nova", Some(&ana), Some(&token), &family("")),
    )
    .await;
    assert_eq!(plain.status(), StatusCode::CREATED);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::NewRecord(_)))
    ));
    // A host gone since the form was read comes back beside the field, by row.
    let gone = send(
        &app,
        post_json(
            "/equipe/acervo/nova",
            Some(&ana),
            Some(&token),
            &family(r#"{"kept": null, "record": 404}"#),
        ),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(gone).await.contains(
        r#""field":"hosts","key":"edit-error-host-unknown","message":"Row 1: This host is not in the catalog any more.","row":0"#
    ));
}

#[tokio::test]
async fn the_host_dialog_of_a_new_family_leaves_out_no_record() {
    let app = app();
    let ana = signed_in(&app).await;
    let found = body(
        send(
            &app,
            get(
                "/equipe/acervo/nova/obra-principal?para=bf:Instance/10",
                Some(&ana),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(
        found.contains(r#"data-endpoint="/equipe/acervo/nova/obra-principal" data-to="10""#),
        "{found}"
    );
    assert!(
        found.contains(r#"<button type="button" class="host-confirm" autofocus>Choose</button>"#)
    );
    let anonymous = send(&app, get("/equipe/acervo/nova/obra-principal", None, None)).await;
    assert_ne!(anonymous.status(), StatusCode::OK);
}

/// [`Hosts`], with Instance 11, which the OPAC catalog has, as the host of Instance 20's
/// parts.
struct PublicHosts;

impl HostReader for PublicHosts {
    fn hosts_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, InstanceHosts>, CatalogReadError> {
        let mut found = Hosts.hosts_of(instances)?;
        if instances.contains(&InstanceId(11)) {
            found.insert(
                InstanceId(11),
                InstanceHosts {
                    entries: Vec::new(),
                    parts: 2,
                },
            );
        }
        Ok(found)
    }

    fn parts_of(&self, host: InstanceId) -> Result<Option<HostParts>, CatalogReadError> {
        if host == InstanceId(11) {
            Hosts.parts_of(InstanceId(20))
        } else {
            Ok(None)
        }
    }
}

#[tokio::test]
async fn the_opac_record_shows_its_hosts_and_its_public_parts() {
    let app = router(state(Arc::new(common::Editor::default())).with_hosts(Arc::new(PublicHosts)));
    let part = body(send(&app, get("/record/10", None, None)).await).await;
    // A public host links to its OPAC record, with the place in it (item 24).
    assert!(
        part.contains(
            r#"<a href="/record/20">Livro 002</a> <span class="host-place">· v. 1, p. 3-9</span>"#
        ),
        "{part}"
    );
    assert!(part.contains(r#"<span class="field-label">Separata de</span>"#));
    assert!(part.contains(
        "Revista inventada <span class=\"muted\">· Sociedade Fictícia · Cidade, 2020</span>"
    ));
    // A host hidden from the OPAC is named, never linked.
    assert!(part.contains(r#"<span class="field-value">Livro 003</span>"#));
    assert!(!part.contains(r#"href="/record/30""#));
    // A host lists its parts visible in the OPAC, each linked to its record.
    let host = body(send(&app, get("/record/11", None, None)).await).await;
    assert!(
        host.contains("<summary class=\"field-label\">Parts (1)</summary>"),
        "{host}"
    );
    assert!(host.contains(r#"<li><a href="/record/10">Dom Casmurro</a> <span class="host-place">· v. 1, p. 3-9</span></li>"#));
    assert!(!host.contains("Livro 004"));
}

#[tokio::test]
async fn the_api_record_carries_its_public_hosts_and_its_public_part_count() {
    // docs/specs/catalog/parts-and-host.md, item 26.
    let app = router(state(Arc::new(common::Editor::default())).with_hosts(Arc::new(PublicHosts)));
    let path = "/api/v1/instances/{id}";
    let part = send(&app, get("/api/v1/instances/10", None, None)).await;
    assert_eq!(part.status(), StatusCode::OK);
    let part: serde_json::Value = serde_json::from_str(&body(part).await).unwrap();
    contract::check(path, "get", 200, &part);
    let host = |instance: Option<i64>, title: Option<&str>| {
        serde_json::json!({
            "instance": instance,
            "title": title,
            "author": null,
            "publication": null,
            "numbers": [],
            "relationship": null,
            "place": null,
        })
    };
    let mut linked = host(Some(20), Some("Livro 002"));
    linked["place"] = "v. 1, p. 3-9".into();
    let mut described = host(None, Some("Revista inventada"));
    described["author"] = "Sociedade Fictícia".into();
    described["publication"] = "Cidade, 2020".into();
    described["relationship"] = "Separata de".into();
    let mut numbers = host(None, None);
    numbers["numbers"] = serde_json::json!(["(XX-Ficticia)900", "901"]);
    numbers["place"] = "v. 2".into();
    // A host hidden from the OPAC is named by its title, without its number.
    let hidden = host(None, Some("Livro 003"));
    assert_eq!(
        part["hosts"],
        serde_json::json!([linked, described, numbers, hidden])
    );
    assert_eq!(part["parts"], 0);
    // The host counts every part the OPAC shows: 302 less the hidden one.
    let journal = send(&app, get("/api/v1/instances/11", None, None)).await;
    let journal: serde_json::Value = serde_json::from_str(&body(journal).await).unwrap();
    contract::check(path, "get", 200, &journal);
    assert_eq!(journal["hosts"], serde_json::json!([]));
    assert_eq!(journal["parts"], 301);
}
