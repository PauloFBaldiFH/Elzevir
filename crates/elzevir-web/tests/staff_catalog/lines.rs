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
