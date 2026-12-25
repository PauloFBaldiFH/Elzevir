// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_domain::capture::{GapRequest, MissingWorkFields};
use elzevir_web::CaptureApprovalError;

struct PartialSource;

impl DraftSource for PartialSource {
    fn sources(&self) -> Vec<AskedServer> {
        Sources.sources()
    }

    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        let mut results = Sources.search(query, page);
        if let SourceOutcome::Found { drafts, .. } = &mut results.first_mut().unwrap().outcome {
            let mut record = stored(10).record;
            record.contributions.clear();
            let record = bibframe_to_marc(&record, None).into();
            drafts.push(Draft {
                origin: "sru:Exemplo".to_owned(),
                summary: DraftSummary::of(&record).unwrap(),
                record,
                original: None,
            });
        }
        results
    }

    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        self.search(query, page)
            .into_iter()
            .nth(usize::try_from(server.0).ok()?)
    }
}

const PARTIAL: &str = r#"{"kind":"source","source":0,"position":1}"#;
const PICKS: &str = r#"{"choose":{"title":"edition","contributions":"suggestion","isbns":{"replace":["0-306-40615-2"]},"edition":"omit","place":"omit","publisher":"omit","date":"omit","extent":"omit","series":"omit","languages":"omit"}}"#;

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
        Self::start(app, store).await
    }

    async fn start(app: Router, store: Arc<ReviewStore>) -> Self {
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
    let manual = r#"{"choose":{"title":"edition","contributions":"omit","isbns":"omit","edition":"omit","place":"omit","publisher":"omit","date":"omit","extent":"omit","series":"omit","languages":"omit"}}"#;
    let preview = json(s.post(&key, "previa", manual).await).await;
    assert!(preview["url"].is_string());
    assert_eq!(s.store.writes.load(Ordering::Relaxed), 0);
}

use elzevir_app::capture_usage::{AuditedProposal, CaptureAudit, Event, Outcome};

struct Audit;

impl CaptureAudit for Audit {
    type Error = CaptureApprovalError;
    fn audit_capture(&self, _: StaffId, _: [u8; 16], event: Event) -> Result<i64, Self::Error> {
        match event {
            Event::Finished {
                authorization,
                outcome: Outcome::Proposed,
                ..
            } => Ok(authorization + 1),
            _ => Err(CaptureApprovalError::Unavailable),
        }
    }
}

const PHOTO_RECEIPT: i64 = 812_345_678;
const GAP_RECEIPT: i64 = 912_345_678;

fn photo(actor: StaffId) -> Result<AuditedProposal, CaptureApprovalError> {
    AuditedProposal::record(
        &Audit,
        actor,
        [1; 16],
        PHOTO_RECEIPT - 1,
        CaptureFields {
            work_title: Some("Transcribed title".into()),
            isbns: vec!["85-359-1066-2".into()],
            ..Default::default()
        },
        None,
    )
}

async fn audited_station(scope: [u8; 16]) -> Station {
    let store = Arc::new(ReviewStore::default());
    let app = router(
        state(Arc::new(common::Editor::default()))
            .with_draft_sources(Arc::new(PartialSource))
            .with_audited_capture_suggestions(
                [1; 16],
                Arc::clone(&store),
                |actor, _| async move { photo(actor) },
                move |actor, _| async move {
                    AuditedProposal::record(
                        &Audit,
                        actor,
                        scope,
                        GAP_RECEIPT - 1,
                        CaptureFields {
                            contributions: vec![(AgentKind::Person, "Proposed author".into())],
                            ..Default::default()
                        },
                        None,
                    )
                    .map(Some)
                },
            ),
    );
    Station::start(app, store).await
}

const BOTH: &str = r#"{"choose":{"title":"photograph","contributions":"suggestion","isbns":"omit","edition":"omit","place":"omit","publisher":"omit","date":"omit","extent":"omit","series":"omit","languages":"omit"}}"#;

#[tokio::test]
async fn both_preview_paths_keep_exact_audit_links_private_until_approval() {
    for duplicate in [false, true] {
        let s = audited_station([1; 16]).await;
        let key = s.compare(PARTIAL).await;
        let response = json(s.post(&key, "sugerir", "").await).await;
        assert_eq!(response["contributions"][0], "Proposed author (person)");
        assert!(!response.to_string().contains(&GAP_RECEIPT.to_string()));
        let picks = if duplicate {
            PICKS.replace(r#""title":"edition""#, r#""title":"photograph""#)
        } else {
            BOTH.to_owned()
        };
        let mut ready = json(s.post(&key, "previa", &picks).await).await;
        if duplicate {
            let decision = serde_json::json!({"distinct":ready["decision"]});
            ready = json(s.post(&key, "previa", &decision.to_string()).await).await;
        }
        let path = text_field(&ready, "url");
        let html = body(send(&s.app, get(&path, Some(&s.cookie), None)).await).await;
        for secret in [PHOTO_RECEIPT, GAP_RECEIPT] {
            assert!(!html.contains(&secret.to_string()));
        }
        assert!(html.contains("Transcribed title") && html.contains("Proposed author"));
        assert_eq!(s.store.reads.load(Ordering::Relaxed), 1);
        assert_eq!(s.store.writes.load(Ordering::Relaxed), 0);
        let form = format!("csrf={}&distinct=yes", s.csrf);
        for _ in 0..2 {
            let request = post_form(&format!("{path}/aprovar"), Some(&s.cookie), &form);
            assert_eq!(
                send(&s.app, request).await.status(),
                StatusCode::SERVICE_UNAVAILABLE
            );
        }
        let sent = s.store.dispatched.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], sent[1]);
        assert_eq!(sent[0].assistance().photograph, Some(PHOTO_RECEIPT));
        assert_eq!(sent[0].assistance().suggestion, Some(GAP_RECEIPT));
    }
}

#[tokio::test]
async fn mismatched_proposals_are_never_displayed_or_retained() {
    let app = router(
        state(Arc::new(common::Editor::default())).with_audited_capture_review(
            [1; 16],
            Arc::new(ReviewStore::default()),
            |_, _| async { photo(StaffId(99)) },
        ),
    );
    let cookie = signed_in(&app).await;
    let csrf = page_token(&app, &cookie).await;
    let response = send(&app, upload_request(&cookie, &csrf)).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(!body(response).await.contains("Transcribed title"));
    let mut resume = get(ROOT, Some(&cookie), None);
    resume
        .headers_mut()
        .insert("x-elzevir-csrf", csrf.parse().unwrap());
    assert_eq!(send(&app, resume).await.status(), StatusCode::NO_CONTENT);

    let s = audited_station([2; 16]).await;
    let key = s.compare(PARTIAL).await;
    let response = s.post(&key, "sugerir", "").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(!body(response).await.contains("Proposed author"));
    assert_eq!(
        s.post(&key, "previa", BOTH).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(s.store.writes.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn changing_the_comparison_discards_the_prior_audited_suggestion() {
    let s = audited_station([1; 16]).await;
    let old = s.compare(PARTIAL).await;
    assert_eq!(s.post(&old, "sugerir", "").await.status(), StatusCode::OK);
    let new = s.compare(PARTIAL).await;
    assert_eq!(
        s.post(&old, "previa", BOTH).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        s.post(&new, "previa", BOTH).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let forged = BOTH.replace(
        r#""isbns":"omit""#,
        r#""isbns":"omit","assistance":{"Suggestion":1}"#,
    );
    assert_eq!(
        s.post(&new, "previa", &forged).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let manual = BOTH.replace("suggestion", "omit");
    let ready = json(s.post(&new, "previa", &manual).await).await;
    let request = post_form(
        &format!("{}/aprovar", text_field(&ready, "url")),
        Some(&s.cookie),
        &format!("csrf={}", s.csrf),
    );
    assert_eq!(
        send(&s.app, request).await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    let sent = s.store.dispatched.lock().unwrap();
    assert_eq!(sent[0].assistance().photograph, Some(PHOTO_RECEIPT));
    assert_eq!(sent[0].assistance().suggestion, None);
}
