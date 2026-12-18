// SPDX-License-Identifier: GPL-3.0-or-later
//! Evidence on the source page, before approval.

use elzevir_domain::catalog::SubjectKind;

use super::*;

pub(super) fn namesakes() -> SourceResult<AuthorityDraft> {
    let person = |name: &str, dates: &str, number: &str| AuthorityDraft {
        origin: "sru:Nomes".to_owned(),
        heading: AuthorityHeading {
            kind: SubjectKind::Person,
            heading: format!("{name}, {dates}"),
            subdivisions: Vec::new(),
            dates: Some(dates.to_owned()),
            identifier: Some(number.to_owned()),
            variants: vec!["Lia".to_owned(), "<script>fake()</script>".to_owned()],
        },
    };
    SourceResult {
        source: "Nomes".to_owned(),
        outcome: SourceOutcome::Found {
            total: 2,
            drafts: vec![
                person("Vale, Lía", "1901-1980", "(XX)n  7"),
                person("Vale, Lia", "1937-", "(XX)n 7"),
            ],
            skipped: 0,
        },
    }
}

#[tokio::test]
async fn authority_review_keeps_each_approval_with_its_source_values() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_authority_sources(Arc::new(Authorities)));
    let ana = signed_in(&app).await;
    let url = "/equipe/acervo/fontes-de-autoridade/0?name=Lia&class=person";
    let page = body(send(&app, get(url, Some(&ana), None)).await).await;
    assert!(!page.contains("<script>"));
    let rows: Vec<_> = page.split(r#"<li class="draft">"#).skip(1).collect();
    assert_eq!(rows.len(), 2);
    for (row, (heading, number)) in rows.iter().zip([
        ("Vale, Lía, 1901-1980", "(XX)n  7"),
        ("Vale, Lia, 1937-", "(XX)n 7"),
    ]) {
        let (text, approval) = row
            .split_once(r#"data-action="authority-approve""#)
            .unwrap();
        assert!(text.contains("Same name with different dates on this page."));
        assert!(text.contains("Same name with different control numbers on this page."));
        assert!(text.contains("The search matches a variant."));
        assert!(approval.contains(&format!(r#"data-heading="{heading}""#)));
        assert!(approval.contains(&format!(r#"data-identifier="{number}""#)));
    }
}
