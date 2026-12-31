// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging two blocks from the canvas (docs/specs/catalog/record-merge.md, section 8).

use elzevir_app::block_deletion::{Emptied, EmptiedAbove};
use elzevir_app::entity_image::{
    AgentImage, ContributionImage, HubImage, InstanceImage, WorkImage,
};
use elzevir_app::record_merge::{Hindrance, MergePreview, Moves, Pair, Side};
use elzevir_app::undo::InstancePart;
use elzevir_domain::catalog::{AgentId, AgentKind, HubId, NoteKind};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};

use super::*;

const MERGE: &str = "/equipe/acervo/instancia/10/fundir";
const CHOSEN: &str = "/equipe/acervo/instancia/10/fundir?para=bf:Instance/11";

fn block(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

fn instance(id: i64, publisher: Option<&str>, notes: &[&str]) -> InstanceImage {
    InstanceImage {
        id: InstanceId(id),
        row_version: 1,
        work: WorkId(1),
        title: "Dom Casmurro".to_owned(),
        nonsort: None,
        edition: None,
        place: None,
        publisher: publisher.map(ToOwned::to_owned),
        date: None,
        extent: None,
        series: None,
        opac_hidden: false,
        identifiers: Vec::new(),
        notes: notes
            .iter()
            .map(|text| NewNote {
                kind: NoteKind::General,
                text: (*text).to_owned(),
                visibility: None,
            })
            .collect(),
        description: Description::default(),
        linking_entries_read: true,
        match_keys: Vec::new(),
        origins: Vec::new(),
        identities: Vec::new(),
        source_rows: Vec::new(),
        source_record: None,
        original_record: None,
        covers: Vec::new(),
        cover_link: None,
        cover_lookup: None,
        cover_search: None,
        lists: Vec::new(),
        suggestions: Vec::new(),
        reading_entries: Vec::new(),
        online_titles: Vec::new(),
    }
}

fn work(id: i64, hub: i64, said: &str) -> WorkImage {
    let main = ContributionImage {
        agent: AgentImage {
            id: AgentId(id),
            kind: AgentKind::Person,
            heading: format!("Autor {said}"),
            name_parts: Vec::new(),
            identity: said.to_owned(),
        },
        role: None,
        role_term: None,
        primary: true,
        identifiers: Vec::new(),
    };
    WorkImage {
        id: WorkId(id),
        row_version: 1,
        title: format!("Título {said}"),
        nonsort: None,
        hub: Some(HubId(hub)),
        classification: Some(format!("869.{id}")),
        classification_scheme: None,
        summary: Some(format!("Resumo {said}")),
        audience: Some(format!("Público {said}")),
        languages: Vec::new(),
        contributions: vec![main],
        subjects: Vec::new(),
        relations: Vec::new(),
        description: Description::default(),
        saved_lists: Vec::new(),
        reading_entries: Vec::new(),
    }
}

fn hub(id: i64, title: &str) -> HubImage {
    HubImage {
        id: HubId(id),
        row_version: 1,
        title: title.to_owned(),
        nonsort: None,
        description: Description::default(),
        saved_lists: Vec::new(),
    }
}

fn preview(pair: Pair) -> MergePreview {
    MergePreview {
        pair,
        names: Vec::new(),
        moves: Moves::default(),
        queue: Vec::new(),
        emptied: Vec::new(),
        hindrances: Vec::new(),
    }
}

/// Instance 10 into 11, with a conflict, a gain, a queue and the Work left empty; 10 into
/// 13, which the editor of these tests refuses; 10 into 12, which cannot be; and Work 1
/// into 2, with everything in conflict and two Hubs of one title.
fn previews() -> Vec<([EntityRef; 2], MergePreview)> {
    let of = |entity, ids: [i64; 2]| ids.map(|id| block(entity, id));
    let absorbed = || {
        instance(
            10,
            Some("Livraria <Garnier>"),
            &["Com ilustrações", "Capa dura"],
        )
    };
    let whole = MergePreview {
        moves: Moves {
            items: 3,
            holds: 2,
            lists: 1,
            named: 1,
            ..Moves::default()
        },
        queue: vec![Side::Kept, Side::Absorbed, Side::Absorbed],
        emptied: vec![Emptied {
            block: block(EntityKind::Work, 1),
            title: "Dom Casmurro".to_owned(),
            kept_by: None,
        }],
        ..preview(Pair::instances(
            instance(11, Some("Garnier"), &["Capa dura"]),
            absorbed(),
        ))
    };
    let refused = preview(Pair::instances(
        instance(13, Some("Garnier"), &[]),
        absorbed(),
    ));
    let hindered = MergePreview {
        hindrances: vec![Hindrance::Related, Hindrance::BothDeposited],
        ..preview(Pair::instances(instance(12, None, &[]), absorbed()))
    };
    let works = MergePreview {
        names: vec![
            (block(EntityKind::Hub, 7), "Casmurro".to_owned()),
            (block(EntityKind::Hub, 8), "Casmurro".to_owned()),
        ],
        emptied: vec![Emptied {
            block: block(EntityKind::Hub, 8),
            title: "Casmurro".to_owned(),
            kept_by: None,
        }],
        ..preview(Pair::works(work(2, 7, "de cá"), work(1, 8, "de lá")))
    };
    vec![
        (of(EntityKind::Instance, [11, 10]), whole),
        (of(EntityKind::Instance, [13, 10]), refused),
        (of(EntityKind::Instance, [12, 10]), hindered),
        (of(EntityKind::Work, [2, 1]), works),
        (
            of(EntityKind::Hub, [17, 16]),
            preview(Pair::hubs(hub(17, "Diário"), hub(16, "Diary"))),
        ),
    ]
}

fn merging(editor: Arc<common::Editor>) -> Router {
    let catalog = catalog_with_record();
    *catalog.merges.lock().unwrap() = previews();
    router(state_with_catalog(
        editor,
        vec![family(1, "Dom Casmurro", false)],
        Vec::new(),
        WebConfig::default(),
        catalog,
    ))
}

fn holds_all(page: &str, lines: &[&str]) {
    for line in lines {
        assert!(page.contains(line), "{line} is not in {page}");
    }
}

#[tokio::test]
async fn two_instances_are_compared_and_merged() {
    let editor = Arc::new(common::Editor::default());
    let app = merging(Arc::clone(&editor));
    let caio = signed_in_as(&app, "caio").await;
    let page = body(send(&app, get("/equipe/acervo", Some(&caio), None)).await).await;
    for address in ["obra/1", "instancia/10"] {
        holds_all(
            &page,
            &[&format!(
                r#"data-action="merge-record" data-merge="/equipe/acervo/{address}/fundir""#
            )],
        );
    }
    // Each is dragged by its top bar onto another of its level (item 34).
    for (card, pill) in [("work", "Work"), ("instance", "Instance")] {
        let card = page
            .split_once(&format!(r#"class="card card-{card}"#))
            .unwrap()
            .1;
        let top = card.split_once("card-top").unwrap().1;
        assert!(top.starts_with(r#"" draggable="true"><span class="entity-pill">"#));
        assert!(top.split_once("</span>").unwrap().0.contains(pill));
    }

    // Nothing is chosen yet: only the field that finds the other.
    let empty = body(send(&app, get(MERGE, Some(&caio), None)).await).await;
    holds_all(&empty, &["Merge Instance", "None chosen yet"]);
    assert!(!empty.contains("move-confirm"));

    let compared = send(&app, get(CHOSEN, Some(&caio), None)).await;
    assert_eq!(compared.status(), StatusCode::OK);
    let compared = body(compared).await;
    holds_all(
        &compared,
        &[
            r#"data-endpoint="/equipe/acervo/instancia/10/fundir" data-version="1" data-to="11" data-to-version="1""#,
            r#"class="quiet merge-swap" data-endpoint="/equipe/acervo/instancia/11/fundir" data-choose="bf:Instance/10""#,
            r#"<input type="radio" name="decide-publisher" value="kept">"#,
            r#"<input type="radio" name="decide-publisher" value="absorbed">"#,
            "Livraria &#60;Garnier&#62;",
            "<li>3 Items</li>",
            "<li>2 holds</li>",
            "<li>The place in 1 list</li>",
            "<li>1 other description that points to the block that goes</li>",
            "1 from the block that stays, 2 from the block that goes, 3 from the block that goes.",
            r#"<input type="radio" name="emptied" value="Stay">"#,
            // The answers owed hold the merge back, and the focus starts on Cancel.
            r#"<button type="button" class="move-confirm" disabled>Merge</button>"#,
            r#"value="cancel" formnovalidate autofocus>Cancel</button>"#,
        ],
    );
    let gains = compared.split_once("merge-gains-title").unwrap().1;
    let gains = gains.split_once("</section>").unwrap().0;
    assert!(gains.contains("Com ilustrações") && !gains.contains("Capa dura"));

    let token = page_token(&app, &caio).await;
    let sent = r#"{"into":11,"from_version":1,"into_version":1,"decisions":[{"part":"publisher","side":"absorbed"}],"emptied":"Stay"}"#;
    let merged = send(&app, post_json(MERGE, Some(&caio), Some(&token), sent)).await;
    assert_eq!(merged.status(), StatusCode::OK);
    holds_all(
        &body(merged).await,
        &[
            r#"class="delete-done""#,
            "Instance 10 is now part of Instance 11.",
            "Moved: 1 Item, 2 holds.",
            "Went to the bin, left with nothing in it: Work 7.",
            "Open the block that stayed",
        ],
    );
    let edits = editor.0.lock().unwrap();
    let Some((StaffId(3), Edit::MergeInstances(merge))) = edits.last() else {
        panic!("expected a merge of Instances")
    };
    assert_eq!(
        (merge.kept.id, merge.absorbed.id),
        (InstanceId(11), InstanceId(10))
    );
    assert_eq!(merge.emptied, Some(EmptiedAbove::Stay));
    let [decision] = merge.decisions.as_slice() else {
        panic!("expected one decision")
    };
    assert_eq!(
        (decision.part, decision.side),
        (InstancePart::Publisher, Side::Absorbed)
    );
}

#[tokio::test]
async fn a_refusal_draws_the_two_again_with_the_answers_given() {
    let editor = Arc::new(common::Editor::default());
    let app = merging(Arc::clone(&editor));
    let caio = signed_in_as(&app, "caio").await;
    let token = page_token(&app, &caio).await;
    for (into, version, status, why) in [
        (
            13,
            1,
            StatusCode::UNPROCESSABLE_ENTITY,
            "there is still something to choose",
        ),
        (
            11,
            4,
            StatusCode::CONFLICT,
            "Someone changed one of the two",
        ),
    ] {
        let sent = format!(
            r#"{{"into":{into},"from_version":{version},"into_version":1,"decisions":[{{"part":"publisher","side":"absorbed"}}]}}"#
        );
        let refused = send(&app, post_json(MERGE, Some(&caio), Some(&token), &sent)).await;
        assert_eq!(refused.status(), status);
        holds_all(
            &body(refused).await,
            &[
                why,
                &format!(r#"data-to="{into}""#),
                r#"name="decide-publisher" value="absorbed" checked>"#,
            ],
        );
    }
    assert!(editor.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn what_stands_in_the_way_hides_the_merge() {
    let app = merging(Arc::new(common::Editor::default()));
    let caio = signed_in_as(&app, "caio").await;
    let uri = "/equipe/acervo/instancia/10/fundir?para=bf:Instance/12";
    let hindered = body(send(&app, get(uri, Some(&caio), None)).await).await;
    holds_all(
        &hindered,
        &[
            "These two cannot be merged now",
            "One of the two is part of the other or points to it.",
            "Both have a deposit in the digital repository",
            // The two still show side by side.
            "See the two side by side",
        ],
    );
    assert!(!hindered.contains("move-confirm") && !hindered.contains("decide-"));

    for (uri, status, why) in [
        (
            "/equipe/acervo/instancia/10/fundir?para=bf:Instance/10",
            StatusCode::OK,
            "Choose another block: this is the same one.",
        ),
        (
            "/equipe/acervo/instancia/999/fundir",
            StatusCode::NOT_FOUND,
            "One of the two is no longer in the catalog",
        ),
    ] {
        let answer = send(&app, get(uri, Some(&caio), None)).await;
        assert_eq!(answer.status(), status);
        holds_all(&body(answer).await, &[why]);
    }
}

#[tokio::test]
async fn every_part_in_conflict_of_two_works_is_a_choice() {
    let editor = Arc::new(common::Editor::default());
    let app = merging(Arc::clone(&editor));
    let caio = signed_in_as(&app, "caio").await;
    let merge = "/equipe/acervo/obra/1/fundir";
    let compared = send(
        &app,
        get(&format!("{merge}?para=bf:Work/2"), Some(&caio), None),
    )
    .await;
    let compared = body(compared).await;
    let parts = [
        "title",
        "hub",
        "main_contribution",
        "classification",
        "summary",
        "audience",
    ];
    for part in parts {
        holds_all(
            &compared,
            &[&format!(r#"name="decide-{part}" value="kept""#)],
        );
    }
    assert_eq!(
        compared
            .matches("<fieldset class=\"merge-choice\">")
            .count(),
        parts.len()
    );
    holds_all(
        &compared,
        &[
            // Two Hubs of one title: the number tells them apart.
            r#"Casmurro <span class="muted">Hub 7</span>"#,
            r#"Casmurro <span class="muted">Hub 8</span>"#,
            "The two Works are in different Hubs. If you choose the other one, “Casmurro” is left without Works.",
        ],
    );

    let token = page_token(&app, &caio).await;
    let sent = r#"{"into":2,"from_version":1,"into_version":1,"decisions":[{"part":"hub","side":"absorbed"},{"part":"main_contribution","side":"kept"}],"emptied":"Hub"}"#;
    let merged = send(&app, post_json(merge, Some(&caio), Some(&token), sent)).await;
    assert_eq!(merged.status(), StatusCode::OK);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::MergeWorks(merge)))
            if merge.decisions.len() == 2 && merge.emptied == Some(EmptiedAbove::Hub)
    ));
}

#[tokio::test]
async fn two_hubs_owe_only_their_title() {
    let editor = Arc::new(common::Editor::default());
    let app = merging(Arc::clone(&editor));
    let caio = signed_in_as(&app, "caio").await;
    let merge = "/equipe/acervo/matriz/16/fundir";
    let compared = send(
        &app,
        get(&format!("{merge}?para=bf:Hub/17"), Some(&caio), None),
    )
    .await;
    holds_all(
        &body(compared).await,
        &["Merge Hub", r#"name="decide-title""#],
    );
    let token = page_token(&app, &caio).await;
    let sent = r#"{"into":17,"from_version":1,"into_version":1,"decisions":[{"part":"title","side":"absorbed"}]}"#;
    let merged = send(&app, post_json(merge, Some(&caio), Some(&token), sent)).await;
    assert_eq!(merged.status(), StatusCode::OK);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::MergeHubs(merge))) if merge.title == Some(Side::Absorbed)
    ));
}

#[tokio::test]
async fn merging_needs_its_permission_and_the_token_of_the_page() {
    let editor = Arc::new(common::Editor::default());
    let app = merging(Arc::clone(&editor));
    let nobody = send(&app, get(MERGE, None, None)).await;
    assert_eq!(nobody.status(), StatusCode::UNAUTHORIZED);
    let sent = r#"{"into":11,"from_version":1,"into_version":1}"#;
    // Cataloguing does not merge records.
    for (login, moves_blocks) in [("ana", true), ("duda", false)] {
        let session = signed_in_as(&app, login).await;
        let page = body(send(&app, get("/equipe/acervo", Some(&session), None)).await).await;
        assert!(!page.contains(r#"data-action="merge-record""#));
        let draggable = |card: &str| {
            let block = page.split_once(card).unwrap().1;
            let handle = block.split_once("entity-pill").unwrap().0;
            handle.contains("draggable")
        };
        assert!(!draggable(r#"class="card card-hub"#));
        // A cataloguer drags a Work to move it (moving.md, item 33), and nobody else does.
        assert_eq!(draggable(r#"class="card card-work"#), moves_blocks);
        let asked = send(&app, get(MERGE, Some(&session), None)).await;
        assert_eq!(asked.status(), StatusCode::FORBIDDEN);
        let token = page_token(&app, &session).await;
        let refused = send(&app, post_json(MERGE, Some(&session), Some(&token), sent)).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }
    let caio = signed_in_as(&app, "caio").await;
    let without = send(&app, post_json(MERGE, Some(&caio), None, sent)).await;
    assert_eq!(without.status(), StatusCode::FORBIDDEN);
    assert!(editor.0.lock().unwrap().is_empty());
}
