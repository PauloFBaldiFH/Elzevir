// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_app::capture_confirmation::{
    ApprovalTicket, CaptureWriter, Confirmation, CreatedFamily, DispatchError, PrepareError,
};
use elzevir_app::capture_lookup::{CaptureLookup, IsbnEvidence, LocalCandidates, SourceCandidate};
use elzevir_app::capture_matches::{CaptureMatches, FinalIsbns, MatchSnapshot};
use elzevir_app::capture_selection::{Choice, FieldChoices};
use elzevir_app::drafts::{DraftSummary, SourceOutcome, SourceResult};
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_web::CaptureApprovalError;

use elzevir_domain::capture::CaptureFields;

struct Candidates;
impl CaptureMatches for Candidates {
    fn capture_matches(
        &self,
        keys: &FinalIsbns,
    ) -> Result<MatchSnapshot, elzevir_app::catalog::CatalogReadError> {
        assert_eq!(keys.keys(), &["9780306406157"]);
        Ok(MatchSnapshot {
            isbns: keys.clone(),
            candidates: vec![elzevir_app::capture_matches::ReviewedMatch {
                instance: InstanceId(5),
                work: WorkId(4),
                work_revision: 1,
                instance_revision: 1,
                title: "Duplicate".into(),
            }],
            truncated: false,
        })
    }
}

fn build(ticket: ApprovalTicket) -> Result<Confirmation, PrepareError> {
    let isbn = "9780306406157";
    let fields = CaptureFields {
        work_title: Some("<script>capture</script>".into()),
        isbns: vec![isbn.into()],
        ..Default::default()
    };
    CaptureLookup {
        isbn: isbn.into(),
        local: LocalCandidates::default(),
        sources: vec![SourceResult {
            source: "North".into(),
            outcome: SourceOutcome::Found {
                total: 1,
                skipped: 0,
                missing: 0,
                drafts: vec![SourceCandidate {
                    origin: "sru:North".into(),
                    summary: DraftSummary::default(),
                    description: Some(fields.clone()),
                    evidence: IsbnEvidence::Exact,
                }],
            },
        }],
    }
    .review_source(fields, 0, 0)
    .unwrap()
    .match_selection(
        FieldChoices {
            title: Choice::Edition,
            contributions: Choice::Omit,
            isbns: Choice::Photograph,
        },
        None,
        &Candidates,
    )?
    .confirm(ticket, true)
}

#[derive(Default)]
struct Writer(std::sync::Mutex<Vec<[u8; 32]>>);
impl CaptureWriter for Writer {
    fn dispatch(&self, actor: StaffId, c: &Confirmation) -> Result<CreatedFamily, DispatchError> {
        assert_eq!(actor, StaffId(1));
        let mut seen = self.0.lock().unwrap();
        seen.push(*c.fingerprint());
        if seen.len() == 1 {
            return Err(DispatchError::Unavailable);
        }
        Ok(CreatedFamily {
            work: WorkId(7),
            instance: InstanceId(8),
        })
    }
}

async fn login(app: &Router) -> (String, String) {
    sign_in(app, "ana").await
}

async fn sign_in(app: &Router, username: &str) -> (String, String) {
    let form = send(app, get("/equipe/login", None)).await;
    let cookie = set_cookie(&form, "elzevir_login_csrf").unwrap();
    let token = hidden_csrf(&body(form).await);
    let ok = send(
        app,
        post(
            "/equipe/login",
            &cookie,
            &format!("login={username}&password=s3cret&csrf={token}"),
        ),
    )
    .await;
    let session = set_cookie(&ok, "elzevir_session").unwrap();
    let bar = body(send(app, get("/equipe/barra", Some(&session))).await).await;
    (session, hidden_csrf(&bar))
}

#[tokio::test]
async fn capture_requires_the_displayed_revision_and_retries_the_same_command() {
    let writer = Arc::new(Writer::default());
    let s = state().with_capture_writer(Arc::clone(&writer) as _);
    let app = router(s.clone());
    let (cookie, csrf) = login(&app).await;
    let headers = get("/", Some(&cookie)).headers().clone();
    let prepare = || {
        s.prepare_capture_page(&headers, &csrf, [1; 16], None, build)
            .unwrap()
    };
    let path = prepare();
    let page = send(&app, get(&path, Some(&cookie))).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()[header::CACHE_CONTROL], "private, no-store");
    let html = body(page).await;
    assert!(
        html.contains("Duplicate") && html.contains("sru:North") && html.contains("Photograph")
    );
    assert!(!html.contains("<script>capture</script>"));
    let (other, _) = login(&app).await;
    assert_eq!(
        send(&app, get(&path, Some(&other))).await.status(),
        StatusCode::CONFLICT
    );
    let approve = format!("{path}/aprovar");
    assert_eq!(
        send(&app, post(&approve, &cookie, "csrf=forged"))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&app, post(&approve, &cookie, &format!("csrf={csrf}")))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let form = format!("csrf={csrf}&distinct=yes");
    let uncertain = send(&app, post(&approve, &cookie, &form)).await;
    assert_eq!(uncertain.status(), StatusCode::SERVICE_UNAVAILABLE);
    let retry = body(uncertain).await;
    assert!(retry.contains("Retry confirmation"));
    assert!(!retry.contains("/descartar"));
    let result = send(&app, post(&approve, &cookie, &form)).await;
    assert_eq!(result.status(), StatusCode::SEE_OTHER);
    assert!(location(&result).starts_with("/equipe/acervo"));
    assert_eq!(
        send(&app, post(&approve, &cookie, &form)).await.status(),
        StatusCode::SEE_OTHER
    );
    let path2 = prepare();
    let cancel = format!("{path2}/descartar");
    assert_eq!(
        send(&app, post(&cancel, &cookie, &form)).await.status(),
        StatusCode::SEE_OTHER
    );
    assert_eq!(
        send(&app, get(&path2, Some(&cookie))).await.status(),
        StatusCode::CONFLICT
    );
    let seen = writer.0.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|f| f == &seen[0]));
}

#[tokio::test]
async fn a_definitive_writer_refusal_closes_the_revision() {
    struct Stale;
    impl CaptureWriter for Stale {
        fn dispatch(&self, _: StaffId, _: &Confirmation) -> Result<CreatedFamily, DispatchError> {
            Err(DispatchError::Stale)
        }
    }
    let state = state().with_capture_writer(Arc::new(Stale));
    let app = router(state.clone());
    let (cookie, csrf) = login(&app).await;
    let path = state
        .prepare_capture_page(
            get("/", Some(&cookie)).headers(),
            &csrf,
            [1; 16],
            None,
            build,
        )
        .unwrap();
    assert_eq!(
        send(&app, get(&path, None)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let approve = format!("{path}/aprovar");
    let rejected = send(
        &app,
        post(&approve, &cookie, &format!("csrf={csrf}&distinct=yes")),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    assert_eq!(
        send(&app, get(&path, Some(&cookie))).await.status(),
        StatusCode::CONFLICT
    );
}

const PHOTOS: &str = "/equipe/acervo/captura/fotos";

fn upload(cookie: &str, csrf: &str, images: &[&[u8]]) -> Request<Body> {
    let mut body = Vec::new();
    for image in images {
        body.extend_from_slice(b"--capture\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"private.jpeg\"\r\nContent-Type: image/jpeg\r\n\r\n");
        body.extend_from_slice(image);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(b"--capture--\r\n");
    Request::post(PHOTOS)
        .header(header::COOKIE, cookie)
        .header("x-elzevir-csrf", csrf)
        .header(
            header::CONTENT_TYPE,
            "multipart/form-data; boundary=capture",
        )
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn photo_upload_checks_access_and_limits_before_calling_the_reader() {
    let app = router(state().with_capture_photos([1; 16], |_, _| async {
        Err(CaptureApprovalError::Unavailable)
    }));
    let (cookie, csrf) = login(&app).await;
    let (limited, token) = sign_in(&app, "leo").await;
    let jpeg = b"\xff\xd8\xffsample";
    assert_eq!(
        send(&app, upload(&limited, &token, &[jpeg])).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&app, upload("", &csrf, &[jpeg])).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&app, upload(&cookie, "wrong", &[jpeg])).await.status(),
        StatusCode::FORBIDDEN
    );
    for images in [vec![], vec![b"not jpeg".as_slice()]] {
        assert_eq!(
            send(&app, upload(&cookie, &csrf, &images)).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let mut large = vec![0; 2 * 1024 * 1024 + 1];
    large[..3].copy_from_slice(&jpeg[..3]);
    let full = &large[..large.len() - 1];
    for images in [
        vec![jpeg.as_slice(); 4],
        vec![large.as_slice()],
        vec![full, full, jpeg],
    ] {
        assert_eq!(
            send(&app, upload(&cookie, &csrf, &images)).await.status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
    assert_eq!(
        send(&app, upload(&cookie, &csrf, &[jpeg])).await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

fn photo_action(cookie: &str, csrf: &str, discard: Option<&str>) -> Request<Body> {
    let request = match discard {
        None => Request::get(PHOTOS),
        Some(id) => Request::post(format!("{PHOTOS}/{id}/descartar")),
    };
    request
        .header(header::COOKIE, cookie)
        .header("x-elzevir-csrf", csrf)
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn photos_resume_only_in_the_owning_session_until_discard() {
    let disabled = app();
    assert_eq!(
        send(&disabled, get("/static/elzevir-capture.js", None))
            .await
            .status(),
        StatusCode::OK
    );
    let (cookie, csrf) = login(&disabled).await;
    assert_eq!(
        send(&disabled, photo_action(&cookie, &csrf, None))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert!(
        !body(send(&disabled, get("/equipe/acervo/nova", Some(&cookie))).await)
            .await
            .contains("photo-open")
    );

    let app = router(
        state().with_capture_photos([1; 16], |actor, images| async move {
            assert_eq!(actor, StaffId(1));
            assert_eq!(images.len(), 2);
            assert_eq!(images[0][3], 1);
            assert_eq!(images[1][3], 2);
            Ok(CaptureFields {
                work_title: Some("<img src=x>".into()),
                isbns: vec!["0306406152".into()],
                ..Default::default()
            })
        }),
    );
    let (cookie, csrf) = login(&app).await;
    let form = body(send(&app, get("/equipe/acervo/nova", Some(&cookie))).await).await;
    assert!(form.contains("photo-open"));
    assert!(!form.contains("draft-open"));
    let mut first = vec![1; 2 * 1024 * 1024];
    first[..3].copy_from_slice(b"\xff\xd8\xff");
    let mut second = first.clone();
    second[3] = 2;
    let response = send(&app, upload(&cookie, &csrf, &[&first, &second])).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let text = body(response).await;
    assert!(!text.contains("private.jpeg"));
    let reading: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(reading["title"], "<img src=x>");
    let id = reading["id"].as_str().unwrap();
    assert_eq!(reading["lookup"], false);
    assert_eq!(
        send(&app, check_isbn(&cookie, &csrf, id, 0)).await.status(),
        StatusCode::NOT_FOUND
    );
    let (other, token) = login(&app).await;
    assert_eq!(
        send(&app, photo_action(&other, &token, None))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, photo_action(&other, &token, Some(id)))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(&app, photo_action(&cookie, "wrong", Some(id)))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        body(send(&app, photo_action(&cookie, &csrf, None)).await).await,
        text
    );
    assert_eq!(
        send(&app, photo_action(&cookie, &csrf, Some(id)))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, photo_action(&cookie, &csrf, None))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn photo_reader_is_exclusive_and_an_empty_result_can_be_retried() {
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let app = router(state().with_capture_photos([1; 16], {
        let started = Arc::clone(&started);
        let release = Arc::clone(&release);
        move |_, _| {
            let started = Arc::clone(&started);
            let release = Arc::clone(&release);
            async move {
                started.notify_one();
                release.notified().await;
                Ok(CaptureFields::default())
            }
        }
    }));
    let (cookie, csrf) = login(&app).await;
    let request = || upload(&cookie, &csrf, &[b"\xff\xd8\xffimage"]);
    let (first, ()) = tokio::join!(send(&app, request()), async {
        tokio::time::timeout(std::time::Duration::from_secs(10), started.notified())
            .await
            .unwrap();
        assert_eq!(
            send(&app, request()).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        release.notify_one();
    });
    assert_eq!(first.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        send(&app, photo_action(&cookie, &csrf, None))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
}

fn check_isbn(cookie: &str, csrf: &str, id: &str, index: usize) -> Request<Body> {
    Request::post(format!("{PHOTOS}/{id}/isbn/{index}"))
        .header(header::COOKIE, cookie)
        .header("x-elzevir-csrf", csrf)
        .body(Body::empty())
        .unwrap()
}

struct Catalog<F>(F);
impl<F> elzevir_app::capture_lookup::CaptureCatalog for Catalog<F>
where
    F: Fn(&str) -> Result<LocalCandidates, elzevir_app::catalog::CatalogReadError>,
{
    fn isbn_candidates(
        &self,
        isbn: &str,
    ) -> Result<LocalCandidates, elzevir_app::catalog::CatalogReadError> {
        (self.0)(isbn)
    }
}

async fn reading(app: &Router, cookie: &str, csrf: &str) -> String {
    #[derive(serde::Deserialize)]
    struct Reading {
        id: String,
        lookup: bool,
    }
    let response = send(app, upload(cookie, csrf, &[b"\xff\xd8\xffphoto"])).await;
    assert_eq!(response.status(), StatusCode::OK);
    let data: Reading = serde_json::from_str(&body(response).await).unwrap();
    assert!(data.lookup);
    data.id
}

#[tokio::test]
async fn staff_check_only_the_selected_isbn_in_their_own_reading() {
    use elzevir_app::capture_lookup::LocalCandidate;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let catalog = Catalog(move |key: &str| {
        count.fetch_add(1, Ordering::Relaxed);
        assert_eq!(key, "9780306406157");
        Ok(LocalCandidates {
            records: vec![LocalCandidate {
                instance: InstanceId(i64::MAX),
                title: "<img src=x>".into(),
            }],
            has_more: true,
        })
    });
    let app = router(
        state().with_capture_photo_lookup([1; 16], Arc::new(catalog), |_, _| async {
            Ok(CaptureFields {
                isbns: vec!["9780140328721".into(), "0306406152".into()],
                ..Default::default()
            })
        }),
    );
    let (cookie, csrf) = login(&app).await;
    let (other, token) = login(&app).await;
    let id = reading(&app, &cookie, &csrf).await;
    for (request, expected) in [
        (check_isbn(&cookie, "wrong", &id, 1), StatusCode::FORBIDDEN),
        (check_isbn(&other, &token, &id, 1), StatusCode::CONFLICT),
        (check_isbn(&cookie, &csrf, &id, 2), StatusCode::CONFLICT),
        (check_isbn(&cookie, &csrf, "bad", 1), StatusCode::NOT_FOUND),
    ] {
        assert_eq!(send(&app, request).await.status(), expected);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let result = send(&app, check_isbn(&cookie, &csrf, &id, 1)).await;
    assert_eq!(result.status(), StatusCode::OK);
    assert_eq!(result.headers()[header::CACHE_CONTROL], "private, no-store");
    let page: serde_json::Value = serde_json::from_str(&body(result).await).unwrap();
    assert_eq!(page["isbn"], "9780306406157");
    assert_eq!(page["local"][0]["id"], i64::MAX.to_string());
    assert_eq!(page["local"][0]["title"], "<img src=x>");
    assert_eq!(page["more"], true);
    assert_eq!(page["sources"], serde_json::json!([]));
    assert_eq!(
        send(&app, photo_action(&cookie, &csrf, Some(&id)))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, check_isbn(&cookie, &csrf, &id, 1))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

struct Sources;
impl elzevir_app::drafts::DraftSource for Sources {
    fn sources(&self) -> Vec<String> {
        vec!["North".into(), "South".into()]
    }
    fn search(&self, query: &elzevir_app::drafts::DraftQuery, page: u32) -> Vec<SourceResult> {
        assert_eq!(
            query,
            &elzevir_app::drafts::DraftQuery {
                isbn: Some("9780306406157".into()),
                ..Default::default()
            }
        );
        assert_eq!(page, 1);
        vec![
            SourceResult {
                source: "North".into(),
                outcome: SourceOutcome::Refused("private diagnostic".into()),
            },
            SourceResult {
                source: "South".into(),
                outcome: SourceOutcome::NoResponse,
            },
        ]
    }
    fn search_one(
        &self,
        _: usize,
        _: &elzevir_app::drafts::DraftQuery,
        _: u32,
    ) -> Option<SourceResult> {
        None
    }
}

#[tokio::test]
async fn catalog_failure_keeps_the_reading_and_source_diagnostics_stay_private() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let offline = AtomicBool::new(true);
    let catalog = Catalog(move |_: &str| {
        if offline.swap(false, Ordering::Relaxed) {
            return Err(elzevir_app::catalog::CatalogReadError(
                "private error".into(),
            ));
        }
        Ok(LocalCandidates::default())
    });
    let app = router(
        state()
            .with_draft_sources(Arc::new(Sources))
            .with_capture_photo_lookup([1; 16], Arc::new(catalog), |_, _| async {
                Ok(CaptureFields {
                    work_title: Some("private title".into()),
                    isbns: vec!["0306406152".into()],
                    ..Default::default()
                })
            }),
    );
    let (cookie, csrf) = login(&app).await;
    let id = reading(&app, &cookie, &csrf).await;
    let check = || check_isbn(&cookie, &csrf, &id, 0);
    let failure = send(&app, check()).await;
    assert_eq!(failure.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(!body(failure).await.contains("private"));
    let data = body(send(&app, check()).await).await;
    assert!(!data.contains("private"));
    let page: serde_json::Value = serde_json::from_str(&data).unwrap();
    assert_eq!(page["sources"][0]["name"], "North");
    assert_ne!(page["sources"][0]["status"], page["sources"][1]["status"]);
    assert_eq!(page["local"], serde_json::json!([]));
}

#[tokio::test]
async fn discarding_during_a_lookup_prevents_a_late_result() {
    let (release, wait) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    let started = Arc::new(tokio::sync::Notify::new());
    let signal = Arc::clone(&started);
    let catalog = Catalog(move |_: &str| {
        signal.notify_one();
        wait.lock().unwrap().recv().unwrap();
        Ok(LocalCandidates::default())
    });
    let app = router(
        state().with_capture_photo_lookup([1; 16], Arc::new(catalog), |_, _| async {
            Ok(CaptureFields {
                isbns: vec!["0306406152".into()],
                ..Default::default()
            })
        }),
    );
    let (cookie, csrf) = login(&app).await;
    let id = reading(&app, &cookie, &csrf).await;
    let check = || check_isbn(&cookie, &csrf, &id, 0);
    let concurrent = async {
        started.notified().await;
        assert_eq!(
            send(&app, check()).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            send(&app, photo_action(&cookie, &csrf, Some(&id)))
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
        release.send(()).unwrap();
    };
    let (late, ()) = tokio::join!(send(&app, check()), concurrent);
    assert_eq!(late.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn discovery_clues_report_an_outage_without_index_diagnostics() {
    let app = app();
    let (session, token) = login(&app).await;
    let request = Request::post("/equipe/ia/pistas")
        .header(header::COOKIE, session)
        .header("x-elzevir-csrf", token)
        .body(Body::from("offlinefixture"))
        .unwrap();
    let response = send(&app, request).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert!(body(response).await.is_empty());
}

#[tokio::test]
async fn contextual_help_omits_deposit_links_without_a_staff_desk() {
    let app = app();
    let (session, token) = login(&app).await;
    let request = Request::get("/equipe/ia/ajuda/deposit")
        .header(header::COOKIE, session)
        .header("x-elzevir-csrf", token)
        .body(Body::empty())
        .unwrap();
    let response = send(&app, request).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert!(body(response).await.is_empty());
}

#[tokio::test]
async fn catalog_chat_authorizes_before_parsing_and_fails_closed() {
    let app = app();
    let (session, token) = login(&app).await;
    let ask = |cookie: &str, csrf: &str, text: &str| {
        Request::post("/equipe/ia/conversa")
            .header(header::COOKIE, cookie)
            .header("x-elzevir-csrf", csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(text.to_owned()))
            .unwrap()
    };
    for (cookie, csrf, text, status) in [
        ("", "", "broken", 401),
        (session.as_str(), "wrong", "broken", 403),
        (
            &session,
            &token,
            r#"{"message":"winter","url":"private"}"#,
            422,
        ),
        (&session, &token, r#"{"message":"the second one"}"#, 422),
        (&session, &token, r#"{"message":"offlinefixture"}"#, 503),
    ] {
        let response = send(&app, ask(cookie, csrf, text)).await;
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert!(body(response).await.is_empty());
    }
    assert_eq!(
        send(&app, ask(&session, &token, &"x".repeat(4097)))
            .await
            .status(),
        413
    );
}
