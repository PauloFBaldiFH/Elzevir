// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_domain::capture::{GapRequest, MissingWorkFields};
use elzevir_web::CaptureApprovalError;

struct PartialSource;

impl DraftSource for PartialSource {
    fn sources(&self) -> Vec<String> {
        Sources.sources()
    }

    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        let mut results = Sources.search(query, page);
        if let SourceOutcome::Found { drafts, .. } = &mut results.first_mut().unwrap().outcome {
            let mut record = stored(10).record;
            record.contributions.clear();
            let record = bibframe_to_marc(&record, None);
            drafts.push(Draft {
                origin: "sru:Exemplo".to_owned(),
                summary: DraftSummary::of(&record).unwrap(),
                record,
            });
        }
        results
    }

    fn search_one(&self, index: usize, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        self.search(query, page).into_iter().nth(index)
    }
}

const PARTIAL: &str = r#"{"kind":"source","source":0,"position":1}"#;
const PICKS: &str = r#"{"choose":{"title":"edition","contributions":"suggestion","isbns":{"replace":["0-306-40615-2"]}}}"#;

fn text_field(object: &Value, key: &str) -> String {
    object.get(key).and_then(Value::as_str).unwrap().to_owned()
}

struct Station {
    app: Router,
    cookie: String,
    csrf: String,
    reading: String,
    page: String,
    store: Arc<ReviewStore>,
}

impl Station {
    async fn new<R>(suggest: impl Fn(StaffId, GapRequest) -> R + Send + Sync + 'static) -> Self
    where
        R: Future<Output = Result<Option<CaptureFields>, CaptureApprovalError>> + Send + 'static,
    {
        let store = Arc::new(ReviewStore::default());
        let app = router(
            state(Arc::new(common::Editor::default()))
                .with_draft_sources(Arc::new(PartialSource))
                .with_capture_photo_suggestions(
                    [1; 16],
                    Arc::clone(&store),
                    |_, _| async {
                        Ok(CaptureFields {
                            isbns: vec!["85-359-1066-2".into()],
                            ..Default::default()
                        })
                    },
                    suggest,
                ),
        );
        let cookie = signed_in(&app).await;
        let csrf = page_token(&app, &cookie).await;
        let reading = text_field(&upload(&app, &cookie, &csrf).await, "id");
        let path = format!("{ROOT}/{reading}/isbn/0");
        let lookup = post_json(&path, Some(&cookie), Some(&csrf), "");
        let page = json(send(&app, lookup).await).await;
        Self {
            app,
            cookie,
            csrf,
            reading,
            page: text_field(&page, "page"),
            store,
        }
    }

    async fn post(&self, key: &str, action: &str, input: &str) -> Response<Body> {
        let url = format!("{ROOT}/{key}/{action}");
        let request = post_json(&url, Some(&self.cookie), Some(&self.csrf), input);
        send(&self.app, request).await
    }

    async fn compare(&self, selection: &str) -> String {
        let review = json(self.post(&self.page, "comparar", selection).await).await;
        if selection == PARTIAL {
            assert_eq!(text_field(&review, "suggest"), "9788535910667");
        } else {
            assert!(review.get("suggest").is_none());
        }
        text_field(&review, "comparison")
    }
}

#[tokio::test]
async fn only_explicit_requests_for_a_real_gap_can_supply_a_preview() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let s = Station::new(move |actor, gap| {
        assert_eq!(actor, StaffId(1));
        counter.fetch_add(1, Ordering::Relaxed);
        async move {
            assert_eq!(gap.isbn(), "9788535910667");
            assert_eq!(gap.fields(), MissingWorkFields::Contributions);
            Ok(Some(CaptureFields {
                contributions: vec![(AgentKind::Person, "<img> Author".into())],
                ..Default::default()
            }))
        }
    })
    .await;
    let complete = s.compare(SOURCE).await;
    assert_eq!(
        s.post(&complete, "sugerir", "").await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let key = s.compare(PARTIAL).await;
    assert_eq!(
        s.post(&key, "previa", PICKS).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let old = json(
        s.post(&key, "previa", &PICKS.replace("suggestion", "omit"))
            .await,
    )
    .await;
    let stale = serde_json::json!({"distinct":old["decision"]});
    let reply = json(s.post(&key, "sugerir", "").await).await;
    assert_eq!(
        s.post(&key, "previa", &stale.to_string()).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(reply["contributions"][0], "<img> Author (person)");
    assert_eq!(
        s.post(&key, "sugerir", "").await.status(),
        StatusCode::CONFLICT
    );
    let matches = json(s.post(&key, "previa", PICKS).await).await;
    let accept = serde_json::json!({"distinct":matches["decision"]});
    let ready = json(s.post(&key, "previa", &accept.to_string()).await).await;
    let html = body(
        send(
            &s.app,
            get(ready["url"].as_str().unwrap(), Some(&s.cookie), None),
        )
        .await,
    )
    .await;
    assert!(html.contains("Suggested by the model"));
    assert!(html.contains("&#60;img&#62; Author") || html.contains("&lt;img&gt; Author"));
    assert!(!html.contains("<img> Author"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(s.store.writes.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn authorization_and_the_live_comparison_guard_both_sides_of_the_exchange() {
    use tokio::sync::Notify;
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let pair = (Arc::clone(&started), Arc::clone(&release));
    let s = Station::new(move |_, _| {
        let (start, finish) = pair.clone();
        async move {
            start.notify_one();
            tokio::time::timeout(std::time::Duration::from_secs(5), finish.notified())
                .await
                .unwrap();
            Ok(None)
        }
    })
    .await;
    let old = s.compare(PARTIAL).await;
    let key = s.compare(PARTIAL).await;
    let url = format!("{ROOT}/{key}/sugerir");
    let other = signed_in(&s.app).await;
    let token = page_token(&s.app, &other).await;
    let reader = signed_in_as(&s.app, "bia").await;
    let reader_token = page_token(&s.app, &reader).await;
    for (request, status) in [
        (post_json(&url, None, None, ""), StatusCode::UNAUTHORIZED),
        (
            post_json(&url, Some(&reader), Some(&reader_token), ""),
            StatusCode::FORBIDDEN,
        ),
        (
            post_json(&url, Some(&s.cookie), None, ""),
            StatusCode::FORBIDDEN,
        ),
        (
            post_json(&url, Some(&other), Some(&token), ""),
            StatusCode::CONFLICT,
        ),
        (
            post_json(&url, Some(&s.cookie), Some(&s.csrf), "{}"),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            post_json(
                &format!("{ROOT}/{old}/sugerir"),
                Some(&s.cookie),
                Some(&s.csrf),
                "",
            ),
            StatusCode::CONFLICT,
        ),
    ] {
        assert_eq!(send(&s.app, request).await.status(), status);
    }
    let (response, ()) = tokio::join!(s.post(&key, "sugerir", ""), async {
        tokio::time::timeout(std::time::Duration::from_secs(5), started.notified())
            .await
            .unwrap();
        assert_eq!(
            s.post(&key, "sugerir", "").await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            s.post(&s.reading, "descartar", "").await.status(),
            StatusCode::NO_CONTENT
        );
        release.notify_one();
    });
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(s.store.writes.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn invalid_answers_abstention_and_outages_preserve_manual_review() {
    let attempts = AtomicUsize::new(0);
    let s = Station::new(move |_, _| {
        let n = attempts.fetch_add(1, Ordering::Relaxed);
        async move {
            match n {
                0 => Ok(Some(CaptureFields {
                    work_title: Some("Outside request".into()),
                    contributions: vec![(AgentKind::Person, "Must also be rejected".into())],
                    ..Default::default()
                })),
                1 => Ok(Some(CaptureFields {
                    isbns: vec!["9780306406157".into()],
                    ..Default::default()
                })),
                2 => Err(CaptureApprovalError::Unavailable),
                _ => Ok(None),
            }
        }
    })
    .await;
    for _ in 0..3 {
        let key = s.compare(PARTIAL).await;
        let response = s.post(&key, "sugerir", "").await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(!body(response).await.contains("Outside request"));
        assert_eq!(
            s.post(&key, "previa", PICKS).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let key = s.compare(PARTIAL).await;
    let answer = json(s.post(&key, "sugerir", "").await).await;
    assert_eq!(answer, serde_json::json!({"title":[], "contributions":[]}));
    let manual = r#"{"choose":{"title":"edition","contributions":"omit","isbns":"omit"}}"#;
    let preview = json(s.post(&key, "previa", manual).await).await;
    assert!(preview["url"].is_string());
    assert_eq!(s.store.writes.load(Ordering::Relaxed), 0);
}
