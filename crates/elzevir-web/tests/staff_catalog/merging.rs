// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging an authority into another from its block (docs/specs/catalog/
//! authority-merge.md, items 7 and 12 to 16).

use elzevir_app::authority_merge::MergedPair;
use elzevir_domain::catalog::{AgentId, SubjectId};

use super::*;

#[tokio::test]
async fn the_merge_dialog_finds_an_authority_of_the_same_class_and_shows_the_decision() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let page = body(send(&app, get("/equipe/acervo", Some(&ana), None)).await).await;
    assert!(page.contains(
        r#"data-action="merge-authority" data-merge="/equipe/acervo/autoridade/1/fundir""#
    ));

    // Nothing chosen: the field waits, and "Merge" too.
    let uri = "/equipe/acervo/autoridade/1/fundir";
    let empty = body(send(&app, get(uri, Some(&ana), None)).await).await;
    assert!(
        empty.contains(r#"data-endpoint="/equipe/acervo/autoridade/1/fundir" data-version="1""#)
    );
    assert!(empty.contains("Assis, Machado de, 1839-1908"));
    assert!(empty.contains("3 Works · 4 records"));
    // The likely duplicates are there before any search, with the total.
    assert!(empty.contains("1 likely duplicate of this authority:"));
    assert!(empty.contains(r#"data-choose="bf:Agent/2""#));
    assert!(!empty.contains(r#"data-choose="bf:Agent/3""#));
    assert!(empty.contains("Choose the authority to keep below."));
    assert!(empty.contains(r#"<button type="button" class="move-confirm" disabled>"#));

    // The search suggests the other agents of the class, never the one removed.
    let found = body(send(&app, get(&format!("{uri}?para=Ass"), Some(&ana), None)).await).await;
    assert!(found.contains(r#"data-choose="bf:Agent/2""#));
    assert!(!found.contains("likely duplicate"));
    assert!(!found.contains(r#"data-choose="bf:Agent/1""#));
    assert!(found.contains("Choose the authority to keep below."));
    let nothing = body(send(&app, get(&format!("{uri}?para=Zz"), Some(&ana), None)).await).await;
    assert!(nothing.contains("No authority of the same class starts with that."));

    // Chosen: both sides, what changes, the variant, and "Swap".
    let chosen = body(
        send(
            &app,
            get(&format!("{uri}?para=bf%3AAgent%2F2"), Some(&ana), None),
        )
        .await,
    )
    .await;
    assert!(chosen.contains(r#"data-to="2" data-to-version="1""#));
    assert!(chosen.contains("Assunção, Maria"));
    assert!(chosen.contains("3 Works and 4 records change."));
    assert!(chosen.contains("1 Work names both and keeps one link."));
    assert!(chosen.contains("<p>3 as author · 1 as subject</p>"));
    // Both have a record: what happens to them, and the other half that merges too.
    assert!(chosen.contains("Both have an authority record."));
    assert!(chosen.contains("an authority that 3 Works name, which merges too"));
    assert!(chosen.contains("The merge can be undone."));
    assert!(
        chosen
            .contains("“Assis, Machado de, 1839-1908” becomes a variant form of “Assunção, Maria”")
    );
    assert!(chosen.contains(
        r#"class="quiet merge-swap" data-endpoint="/equipe/acervo/autoridade/2/fundir" data-choose="bf:Agent/1""#
    ));
    assert!(chosen.contains(r#"<button type="button" class="move-confirm" autofocus>"#));
    assert!(chosen.contains(r#"name="para" value="""#));

    // An authority with no likely duplicate says so, and the search waits.
    let alone = "/equipe/acervo/autoridade/3/fundir";
    let alone = body(send(&app, get(alone, Some(&ana), None)).await).await;
    assert!(alone.contains("No likely duplicate of this authority."));
    assert!(alone.contains("None chosen yet"));
    assert!(!alone.contains("move-choice\""));

    // An organization is another class; the authority itself cannot be kept.
    for (choose, message) in [
        ("bf%3AAgent%2F3", "Only authorities of the same class merge"),
        (
            "bf%3AAgent%2F1",
            "Choose another authority: this is the same one.",
        ),
        (
            "bf%3AAgent%2F8",
            "No authority of the same class starts with that.",
        ),
    ] {
        let refused =
            body(send(&app, get(&format!("{uri}?para={choose}"), Some(&ana), None)).await).await;
        assert!(refused.contains(message), "{choose}");
        assert!(refused.contains(r#"<button type="button" class="move-confirm" disabled>"#));
    }
    let gone = send(
        &app,
        get("/equipe/acervo/autoridade/8/fundir", Some(&ana), None),
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn merging_sends_both_versions_and_answers_refusals_in_words() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    let token = page_token(&app, &ana).await;
    let uri = "/equipe/acervo/autoridade/1/fundir";
    let post = |json: &'static str| post_json(uri, Some(&ana), Some(&token), json);

    let merged = send(
        &app,
        post(r#"{"into": 2, "from_version": 1, "into_version": 1}"#),
    )
    .await;
    assert_eq!(merged.status(), StatusCode::OK);
    assert_eq!(
        body(merged).await,
        r#"{"works":1,"kept":"/equipe/acervo/autoridade/2/campos"}"#
    );
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::Merge(merge)))
            if merge.pair == MergedPair::Agents { from: AgentId(1), into: AgentId(2) }
                && merge.into_version == 1
    ));
    let stale = send(
        &app,
        post(r#"{"into": 2, "from_version": 0, "into_version": 1}"#),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let records = send(
        &app,
        post(r#"{"into": 2, "from_version": 1, "into_version": 9}"#),
    )
    .await;
    assert_eq!(records.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(records)
            .await
            .contains("Only authorities of the same class merge")
    );

    let subject = send(
        &app,
        post_json(
            "/equipe/acervo/assunto/1/fundir",
            Some(&ana),
            Some(&token),
            r#"{"into": 5, "from_version": 1, "into_version": 1}"#,
        ),
    )
    .await;
    assert_eq!(subject.status(), StatusCode::OK);
    assert!(matches!(
        editor.0.lock().unwrap().last(),
        Some((_, Edit::Merge(merge)))
            if merge.pair == MergedPair::Subjects { from: SubjectId(1), into: SubjectId(5) }
    ));

    // Without a token, nothing is sent.
    let forged = send(
        &app,
        post_json(
            uri,
            Some(&ana),
            None,
            r#"{"into": 2, "from_version": 1, "into_version": 1}"#,
        ),
    )
    .await;
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_block_of_a_removed_authority_leads_to_the_kept_one() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(Arc::clone(&editor)));
    let ana = signed_in(&app).await;
    for (removed, kept) in [
        (
            "/equipe/acervo/autoridade/9/campos",
            "/equipe/acervo/autoridade/1/campos",
        ),
        (
            "/equipe/acervo/assunto/9/campos",
            "/equipe/acervo/assunto/1/campos",
        ),
    ] {
        let answer = send(&app, get(removed, Some(&ana), None)).await;
        assert_eq!(answer.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(answer.headers()["location"], kept);
        // The merge can be undone, and then the address is of its own block again.
        assert_eq!(answer.headers()["cache-control"], "private, no-cache");
    }
}
