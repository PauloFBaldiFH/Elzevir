// SPDX-License-Identifier: GPL-3.0-or-later
//! Evidence on the source page, before approval.

use std::sync::{Mutex, mpsc};
use std::time::Duration;

use elzevir_app::authority_sources::{AuthorityDraft, AuthorityQuery, AuthoritySource};
use elzevir_app::marc_mapping::AuthorityHeading;
use elzevir_domain::catalog::SubjectKind;
use tokio::sync::Notify;

use super::*;

const URL: &str = "/equipe/acervo/fontes-de-autoridade/0?name=Lia&class=person";

#[derive(Default)]
struct Namesakes {
    started: Notify,
    resume: Option<Mutex<mpsc::Receiver<()>>>,
}

impl AuthoritySource for Namesakes {
    fn authority_sources(&self) -> Vec<AskedServer> {
        asked(&["Nomes"])
    }

    fn search_one_authority(
        &self,
        server: ServerId,
        _: &AuthorityQuery,
        _: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        assert_eq!(server, ServerId(0));
        self.started.notify_one();
        if let Some(resume) = &self.resume {
            resume
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
        }
        Some(namesakes())
    }
}

fn namesakes() -> SourceResult<AuthorityDraft> {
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
            kept: None,
            loosened: Vec::new(),
            total: 2,
            drafts: vec![
                person("Vale, Lía", "1901-1980", "(XX)n  7"),
                person("Vale, Lia", "1937-", "(XX)n 7"),
            ],
            skipped: 0,
            missing: 0,
        },
    }
}

#[tokio::test]
async fn authority_review_keeps_each_approval_with_its_source_values() {
    let editor = Arc::new(common::Editor::default());
    let app = router(state(editor).with_authority_sources(Arc::new(Namesakes::default())));
    let ana = signed_in(&app).await;
    let response = send(&app, get(URL, Some(&ana), None)).await;
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    let page = body(response).await;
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

#[tokio::test]
async fn authority_review_discards_a_response_after_logout() {
    let (resume, wait) = mpsc::channel();
    let source = Arc::new(Namesakes {
        resume: Some(Mutex::new(wait)),
        ..Namesakes::default()
    });
    let app = router(
        state(Arc::new(common::Editor::default()))
            .with_authority_sources(Arc::<Namesakes>::clone(&source)),
    );
    let ana = signed_in(&app).await;
    let csrf = page_token(&app, &ana).await;
    let request = get(URL, Some(&ana), None);
    let client = app.clone();
    let pending = tokio::spawn(async move { send(&client, request).await });
    tokio::time::timeout(Duration::from_secs(10), source.started.notified())
        .await
        .unwrap();
    let logout = post_form("/equipe/logout", Some(&ana), &format!("csrf={csrf}"));
    assert_eq!(send(&app, logout).await.status(), StatusCode::SEE_OTHER);
    resume.send(()).unwrap();
    let response = pending.await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(!body(response).await.contains("Vale"));
}

/// docs/specs/catalog/copy-cataloging.md, item 15b.
#[tokio::test]
async fn a_search_says_nothing_more_after_logout() {
    let (resume, wait) = mpsc::channel();
    let source = Arc::new(Namesakes {
        resume: Some(Mutex::new(wait)),
        ..Namesakes::default()
    });
    let app = router(
        state(Arc::new(common::Editor::default()))
            .with_authority_sources(Arc::<Namesakes>::clone(&source)),
    );
    let ana = signed_in(&app).await;
    let csrf = page_token(&app, &ana).await;
    let url = "/equipe/acervo/fontes-de-autoridade?name=Lia&class=person";
    let search = send(&app, get(url, Some(&ana), None)).await;
    assert_eq!(search.status(), StatusCode::OK);
    tokio::time::timeout(Duration::from_secs(10), source.started.notified())
        .await
        .unwrap();
    let logout = post_form("/equipe/logout", Some(&ana), &format!("csrf={csrf}"));
    assert_eq!(send(&app, logout).await.status(), StatusCode::SEE_OTHER);
    resume.send(()).unwrap();
    let told = events(&body(search).await);
    let names: Vec<_> = told.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(names, ["servers", "started"], "{told:?}");
}
