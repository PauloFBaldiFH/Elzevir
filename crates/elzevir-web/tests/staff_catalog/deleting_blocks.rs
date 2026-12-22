// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a block from the canvas (docs/specs/catalog/record-bin.md, items 23 to 30).

use elzevir_app::block_deletion::{
    BlockVersion, DeletionPreview, Emptied, EmptiedAbove, KeptFor, Neighbor, Obstacle,
};
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::*;

const WORK: &str = "/equipe/acervo/obra/2/exclusao";

fn block(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

/// Work 2, the last of Hub 7, with Instance 12 and an Item; Instance 13, which Work 2 names
/// and a subscription keeps.
fn previews() -> Vec<DeletionPreview> {
    let read = |entity, id| BlockVersion {
        block: block(entity, id),
        version: 1,
    };
    let work = DeletionPreview {
        block: block(EntityKind::Work, 2),
        title: "Brás Cubas <rascunho>".to_owned(),
        read: vec![read(EntityKind::Work, 2), read(EntityKind::Instance, 12)],
        items: 1,
        holds: 2,
        lists: 1,
        obstacles: Vec::new(),
        emptied: vec![Emptied {
            block: block(EntityKind::Hub, 7),
            title: "Brás Cubas".to_owned(),
            kept_by: None,
        }],
    };
    let kept = DeletionPreview {
        block: block(EntityKind::Instance, 13),
        read: vec![read(EntityKind::Instance, 13)],
        items: 0,
        holds: 0,
        lists: 0,
        obstacles: vec![
            Obstacle {
                block: block(EntityKind::Instance, 13),
                title: "Revista".to_owned(),
                why: KeptFor::Subscription(5),
            },
            Obstacle {
                block: block(EntityKind::Instance, 13),
                title: "Revista".to_owned(),
                why: KeptFor::Linked(Neighbor {
                    block: block(EntityKind::Work, 2),
                    title: "Brás Cubas".to_owned(),
                }),
            },
        ],
        emptied: Vec::new(),
        ..work.clone()
    };
    vec![work, kept]
}

fn deleting(editor: Arc<common::Editor>) -> Router {
    let catalog = catalog_with_record();
    *catalog.deletions.lock().unwrap() = previews();
    router(state_with_catalog(
        editor,
        vec![family(1, "Dom Casmurro", false)],
        Vec::new(),
        WebConfig::default(),
        catalog,
    ))
}

#[tokio::test]
async fn a_block_is_deleted_from_its_dialog() {
    let editor = Arc::new(common::Editor::default());
    let app = deleting(Arc::clone(&editor));
    let caio = signed_in_as(&app, "caio").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&caio), None)).await).await;
    for address in ["obra/1", "instancia/10"] {
        assert!(page.contains(&format!(
            r#"data-action="delete-block" data-delete="/equipe/acervo/{address}/exclusao""#
        )));
    }

    let preview = send(&app, get(WORK, Some(&caio), None)).await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview = body(preview).await;
    assert!(preview.contains("Delete Work"));
    assert!(preview.contains("Brás Cubas &#60;rascunho&#62;"));
    for line in [
        "<li>1 Work</li>",
        "<li>1 Instance</li>",
        "<li>1 Item</li>",
        "2 holds are cancelled, and do not come back with a restore.",
        "It leaves 1 place in a list, which comes back with a restore.",
        "This is the last Work of the Hub “Brás Cubas”. What happens to the Hub?",
        r#"<input type="radio" name="emptied" value="Stay">"#,
        r#"<input type="radio" name="emptied" value="Hub">"#,
        // The question holds the deletion back, and the focus starts on Cancel.
        r#"<button type="button" class="move-confirm" disabled>Delete</button>"#,
        r#"value="cancel" formnovalidate autofocus>Cancel</button>"#,
        r#"data-items="1" data-ready="1""#,
    ] {
        assert!(preview.contains(line), "{line} is not in {preview}");
    }

    let token = page_token(&app, &caio).await;
    let sent = r#"{"read":[{"block":{"entity":"Work","id":2},"version":1},{"block":{"entity":"Instance","id":12},"version":1}],"with_items":true,"emptied":"Stay"}"#;
    let deleted = send(&app, post_json(WORK, Some(&caio), Some(&token), sent)).await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let deleted = body(deleted).await;
    for line in [
        r#"class="delete-done""#,
        "Sent to the bin",
        "<p>1 Work</p>",
        "<p>1 hold cancelled</p>",
        "<p>Hub 7 stayed in the catalog.</p>",
    ] {
        assert!(deleted.contains(line), "{line} is not in {deleted}");
    }
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((StaffId(3), Edit::DeleteBlock(deletion)))
            if deletion.block == block(EntityKind::Work, 2)
                && deletion.with_items
                && deletion.read.len() == 2
                && deletion.emptied == Some(EmptiedAbove::Stay)
    ));
}

#[tokio::test]
async fn what_stands_in_the_way_is_listed_with_its_link_and_nothing_is_offered() {
    let app = deleting(Arc::new(common::Editor::default()));
    let caio = signed_in_as(&app, "caio").await;
    let uri = "/equipe/acervo/instancia/13/exclusao";
    let preview = body(send(&app, get(uri, Some(&caio), None)).await).await;
    for line in [
        "It cannot be deleted yet: 2 things stand in the way",
        r#"It has a subscription <a href="/equipe/periodicos/assinaturas/5">Open the subscription</a>"#,
        "Another description links to this record (Brás Cubas) <a href=\"/equipe/acervo?after=",
    ] {
        assert!(preview.contains(line), "{line} is not in {preview}");
    }
    assert!(!preview.contains("move-confirm"));
    assert!(!preview.contains("data-ready"));

    // A command sent anyway comes back with the obstacles read again.
    let token = page_token(&app, &caio).await;
    let refused = send(
        &app,
        post_json(
            uri,
            Some(&caio),
            Some(&token),
            r#"{"read":[],"with_items":false}"#,
        ),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let refused = body(refused).await;
    assert!(refused.contains("Nothing was deleted. See below what stands in the way now."));
    assert!(refused.contains("Open the subscription"));
}

#[tokio::test]
async fn a_block_that_changed_is_read_again_and_one_that_is_gone_says_so() {
    let editor = Arc::new(common::Editor::default());
    let app = deleting(Arc::clone(&editor));
    let caio = signed_in_as(&app, "caio").await;
    let token = page_token(&app, &caio).await;
    let old = r#"{"read":[{"block":{"entity":"Work","id":2},"version":4}],"with_items":true}"#;
    let changed = send(&app, post_json(WORK, Some(&caio), Some(&token), old)).await;
    assert_eq!(changed.status(), StatusCode::CONFLICT);
    let changed = body(changed).await;
    assert!(changed.contains("Something here changed since you opened this window"));
    assert!(changed.contains(r#"data-read="[{&#34;block&#34;:{&#34;entity&#34;:&#34;Work&#34;"#));

    let gone = "/equipe/acervo/obra/404/exclusao";
    let preview = send(&app, get(gone, Some(&caio), None)).await;
    assert_eq!(preview.status(), StatusCode::NOT_FOUND);
    assert!(body(preview).await.contains("no longer in the catalog"));
    let late = send(
        &app,
        post_json(
            gone,
            Some(&caio),
            Some(&token),
            r#"{"read":[],"with_items":false}"#,
        ),
    )
    .await;
    assert_eq!(late.status(), StatusCode::NOT_FOUND);
    assert!(body(late).await.contains("no longer in the catalog"));
    assert!(editor.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn deleting_a_block_needs_its_permission_and_the_page_token() {
    let editor = Arc::new(common::Editor::default());
    let app = deleting(Arc::clone(&editor));
    // Cataloguing does not delete records, nor does deleting Items.
    for login in ["ana", "duda"] {
        let session = signed_in_as(&app, login).await;
        let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
        assert!(!page.contains("delete-block"));
        let preview = send(&app, get(WORK, Some(&session), None)).await;
        assert_eq!(preview.status(), StatusCode::FORBIDDEN);
        let token = page_token(&app, &session).await;
        let sent = r#"{"read":[],"with_items":false}"#;
        let refused = send(&app, post_json(WORK, Some(&session), Some(&token), sent)).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }
    let caio = signed_in_as(&app, "caio").await;
    let sent = r#"{"read":[],"with_items":false}"#;
    let without = send(&app, post_json(WORK, Some(&caio), None, sent)).await;
    assert_eq!(without.status(), StatusCode::FORBIDDEN);
    let nobody = send(&app, get(WORK, None, None)).await;
    assert_eq!(nobody.status(), StatusCode::UNAUTHORIZED);
    assert!(editor.0.lock().unwrap().is_empty());
}
