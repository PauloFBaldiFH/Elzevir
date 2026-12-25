// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

/// The value of the first `name="..."` in `html`.
fn attribute<'a>(html: &'a str, name: &str) -> &'a str {
    let (_, rest) = html.split_once(&format!("{name}=\"")).unwrap();
    rest.split_once('"').unwrap().0
}

/// docs/specs/catalog/copy-cataloging.md, items 23 to 24b.
#[tokio::test]
async fn each_answer_joins_the_lines_of_its_search() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_draft_sources(Arc::new(Sources)));
    let ana = signed_in(&app).await;
    let ask = async |search: &str| {
        let uri = format!("/equipe/acervo/fontes/0?isbn=9788535910667{search}");
        body(send(&app, get(&uri, Some(&ana), None)).await).await
    };
    let first = ask("").await;
    let search = attribute(&first, "data-search").to_owned();
    let line = attribute(&first, "data-line").to_owned();
    assert!(line.starts_with(&search), "{first}");
    assert!(first.contains("Completeness "), "{first}");
    assert!(!first.contains("draft-others"), "{first}");
    assert!(!first.contains("data-gone"), "{first}");

    // The same record from another page stands behind the first, in the same line.
    let second = ask(&format!("&page=2&search={search}")).await;
    assert_eq!(attribute(&second, "data-search"), search);
    assert_eq!(attribute(&second, "data-line"), line);
    assert!(second.contains("2 records from 1 source"), "{second}");
    let keys = second.matches(r#"data-action="draft-approve""#).count();
    assert_eq!(
        keys,
        2 * first.matches(r#"data-action="draft-approve""#).count()
    );

    // Asked again, the page takes the place of what it had brought.
    let again = ask(&format!("&page=2&again=1&search={search}")).await;
    assert!(again.contains("2 records from 1 source"), "{again}");

    // A search nobody keeps is a new one.
    let other = ask("&search=nobody").await;
    assert_ne!(attribute(&other, "data-search"), "nobody");
    assert_ne!(attribute(&other, "data-search"), search);
}

/// One server, whose record is the stored "Dom Casmurro" without its numbers and with
/// these languages.
struct Casmurro(&'static str);

impl DraftSource for Casmurro {
    fn sources(&self) -> Vec<AskedServer> {
        asked(&["Exemplo"])
    }

    fn search_one(&self, _: ServerId, _: &DraftQuery, _: u32) -> Option<SourceResult> {
        let mut found = stored(10).record;
        found.instance.identifiers.clear();
        "Dom Casmurro".clone_into(&mut found.instance.title);
        "Dom Casmurro".clone_into(&mut found.work_title);
        found.languages = vec![self.0.to_owned()];
        let record = bibframe_to_marc(&found, None).into();
        Some(SourceResult {
            source: "Exemplo".to_owned(),
            outcome: SourceOutcome::Found {
                kept: None,
                loosened: Vec::new(),
                total: 1,
                drafts: vec![Draft {
                    origin: "sru:Exemplo".to_owned(),
                    summary: DraftSummary::of(&record).unwrap(),
                    record,
                    original: None,
                }],
                skipped: 0,
                missing: 0,
            },
        })
    }
}

/// The library that has "Dom Casmurro", its server finding the book in `language`, and what
/// the search answered.
async fn casmurro(language: &'static str) -> (Router, Arc<common::Editor>, String, String) {
    let editor = Arc::new(common::Editor::default());
    let found = SearchHit {
        instance: InstanceId(10),
        work: WorkId(1),
        title: "Dom Casmurro".to_owned(),
        main_contributor: Some("Assis, Machado de, 1839-1908".to_owned()),
        ..hit(1)
    };
    let state = state_with_hits(
        Arc::clone(&editor),
        vec![family(1, "Dom Casmurro", false)],
        vec![found],
        WebConfig::default(),
    );
    let app = router(state.with_draft_sources(Arc::new(Casmurro(language))));
    let ana = signed_in(&app).await;
    let uri = "/equipe/acervo/fontes/0?title=casmurro";
    let answer = body(send(&app, get(uri, Some(&ana), None)).await).await;
    (app, editor, ana, answer)
}

/// docs/specs/catalog/copy-cataloging.md, items 26a to 27c.
#[tokio::test]
async fn only_the_instance_of_a_record_goes_into_the_stored_work() {
    let (app, editor, ana, answer) = casmurro("por").await;
    assert!(
        answer.contains("Same title, author and language:"),
        "{answer}"
    );
    assert!(
        answer.contains("Only the Instance, in this Work"),
        "{answer}"
    );
    assert!(answer.contains("data-likely"), "{answer}");
    let offered = answer
        .split_once(r#"data-action="draft-instance""#)
        .unwrap()
        .1;
    let (draft, work) = (
        attribute(offered, "data-draft"),
        attribute(offered, "data-work"),
    );

    let uri = format!("/equipe/acervo/obra/{work}/nova-instancia");
    let form = send(
        &app,
        get(&format!("{uri}?rascunho={draft}"), Some(&ana), None),
    )
    .await;
    assert_eq!(form.status(), StatusCode::OK);
    let form = body(form).await;
    assert!(form.contains(&format!(r#"data-draft="{draft}""#)), "{form}");
    assert!(form.contains("which does not change"), "{form}");
    let gone = send(&app, get(&format!("{uri}?rascunho=nope"), Some(&ana), None)).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    let uri = format!("/equipe/acervo/obra/{work}/instancias");
    let token = page_token(&app, &ana).await;
    let sent = format!(r#"{{"changes": [{{"Title": "Dom Casmurro"}}], "draft": "{draft}"}}"#);
    let created = send(&app, post_json(&uri, Some(&ana), Some(&token), &sent)).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    {
        let edits = editor.0.lock().unwrap();
        let Some((_, Edit::NewInstance(new))) = edits.last() else {
            panic!("no new Instance");
        };
        assert_eq!(new.work.0.to_string(), work);
        assert_eq!(new.instance.origin.as_deref(), Some("sru:Exemplo"));
        assert!(new.source.as_ref().is_some_and(|source| !source.is_empty()));
    }
    let stale = sent.replace(draft, "nope");
    let refused = send(&app, post_json(&uri, Some(&ana), Some(&token), &stale)).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body(refused).await.contains("draft-expired"));
}

/// docs/specs/catalog/copy-cataloging.md, items 26a and 28: the record in another language
/// is another Work of the family.
#[tokio::test]
async fn a_translation_is_offered_as_another_work_of_the_family() {
    let (app, _, ana, answer) = casmurro("eng").await;
    assert!(answer.contains("in another language:"), "{answer}");
    assert!(
        !answer.contains(r#"data-action="draft-instance""#),
        "{answer}"
    );
    let offered = answer
        .split_once(r#"data-action="draft-expression""#)
        .unwrap()
        .1;
    let (draft, beside) = (
        attribute(offered, "data-draft"),
        attribute(offered, "data-beside"),
    );
    let uri = format!("/equipe/acervo/instancia/{beside}/nova-obra?rascunho={draft}");
    let form = send(&app, get(&uri, Some(&ana), None)).await;
    assert_eq!(form.status(), StatusCode::OK);
    let form = body(form).await;
    assert!(form.contains(r#"value="Dom Casmurro""#), "{form}");
    assert!(form.contains("Draft from Exemplo"), "{form}");
}

/// docs/specs/catalog/copy-cataloging.md, items 25 to 25b and 29.
#[tokio::test]
async fn the_marked_parts_complete_the_stored_work() {
    let (app, editor, ana, answer) = casmurro("por").await;
    let offered = answer
        .split_once(r#"data-action="draft-compare""#)
        .unwrap()
        .1;
    let draft = attribute(offered, "data-draft");
    let comparison = attribute(offered, "data-comparison");
    assert_eq!(comparison, "/equipe/acervo/instancia/10/comparar?so=obra");
    let uri = format!("{comparison}&rascunho={draft}");
    let bia = signed_in_as(&app, "bia").await;
    let refused = send(&app, get(&uri, Some(&bia), None)).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let page = body(send(&app, get(&uri, Some(&ana), None)).await).await;
    assert!(page.contains(r#"data-block="work""#), "{page}");
    assert!(
        !page.contains(r#"data-block="instance""#),
        "another edition: {page}"
    );
    let whole = uri.replace("so=obra&", "");
    let page = body(send(&app, get(&whole, Some(&ana), None)).await).await;
    assert!(page.contains(r#"data-block="instance""#), "{page}");
    let gone = whole.replace(draft, "nope");
    let gone = send(&app, get(&gone, Some(&ana), None)).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);

    // What the record found lacks is only here, and nothing is offered for it.
    assert!(page.contains("Only in this catalog"), "{page}");
    let uri = "/equipe/acervo/instancia/10/completar";
    let token = page_token(&app, &ana).await;
    let before = editor.0.lock().unwrap().len();
    let nothing = serde_json::json!({"draft": draft, "block": "work", "version": 1,
        "parts": ["title", "price"]});
    for (sent, says) in [
        (nothing.to_string(), "draft-complete-nothing"),
        (nothing.to_string().replace(draft, "nope"), "draft-expired"),
    ] {
        let refused = send(&app, post_json(uri, Some(&ana), Some(&token), &sent)).await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body(refused).await.contains(says));
    }
    assert_eq!(editor.0.lock().unwrap().len(), before);
}
