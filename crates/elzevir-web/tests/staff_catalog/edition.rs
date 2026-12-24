// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_app::capture_confirmation::{
    CaptureWriter, Confirmation, CreatedFamily, DispatchError,
};
use elzevir_app::capture_lookup::{CaptureCatalog, LocalCandidate, LocalCandidates};
use elzevir_app::capture_matches::{CaptureMatches, FinalIsbns, MatchSnapshot, ReviewedMatch};
use elzevir_app::catalog::CatalogReadError;
use elzevir_domain::capture::CaptureFields;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};

const ROOT: &str = "/equipe/acervo/captura/fotos";
const SOURCE: &str = r#"{"kind":"source","source":0,"position":0}"#;

struct Books(AtomicUsize);

impl CaptureCatalog for Books {
    fn isbn_candidates(&self, _: &str) -> Result<LocalCandidates, CatalogReadError> {
        Ok(LocalCandidates {
            records: vec![LocalCandidate {
                instance: InstanceId(10),
                title: "Previous title".into(),
            }],
            has_more: false,
        })
    }
}

impl DraftSource for Books {
    fn sources(&self) -> Vec<AskedServer> {
        Sources.sources()
    }

    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Sources.search(query, page)
    }

    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        Sources.search_one(server, query, page)
    }
}

async fn json(response: Response<Body>) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    serde_json::from_str(&body(response).await).unwrap()
}

fn upload_request(cookie: &str, token: &str) -> Request<Body> {
    Request::post(ROOT)
        .header(header::COOKIE, cookie)
        .header("x-elzevir-csrf", token)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=b")
        .body(Body::from(&b"--b\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"a.jpg\"\r\n\r\n\xff\xd8\xfftest\r\n--b--\r\n"[..])).unwrap()
}

async fn upload(app: &Router, cookie: &str, token: &str) -> Value {
    json(send(app, upload_request(cookie, token)).await).await
}

#[tokio::test]
async fn comparison_is_bound_to_one_reading_and_never_repeats_a_source_query() {
    let editor = Arc::new(common::Editor::default());
    let books = Arc::new(Books(AtomicUsize::new(0)));
    let app = router(
        state(Arc::clone(&editor))
            .with_draft_sources(Arc::clone(&books) as _)
            .with_capture_photo_lookup([1; 16], Arc::clone(&books) as _, |_, _| async {
                Ok(CaptureFields {
                    work_title: Some("<img> Other title".into()),
                    isbns: vec!["85-359-1066-2".into()],
                    ..Default::default()
                })
            }),
    );
    let cookie = signed_in(&app).await;
    let token = page_token(&app, &cookie).await;
    let reading = upload(&app, &cookie, &token).await;
    let id = reading["id"].as_str().unwrap();
    let post = |url: &str, input: &str| post_json(url, Some(&cookie), Some(&token), input);
    let check = || post(&format!("{ROOT}/{id}/isbn/0"), "");
    let found = json(send(&app, check()).await).await;
    assert_eq!(found["sources"][0]["records"][0]["selectable"], true);
    let url = |page: &Value| format!("{ROOT}/{}/comparar", page["page"].as_str().unwrap());
    let first = url(&found);
    let compared = json(send(&app, post(&first, SOURCE)).await).await;
    assert!(compared.get("comparison").is_none());
    assert_eq!(compared["origin"], "sru:Exemplo");
    assert_eq!(compared["fields"][0]["photo"][0], "<img> Other title");
    assert_eq!(compared["fields"][0]["edition"][0], "Dom Casmurro");
    assert_eq!(compared["fields"][0]["status"], "Needs review");
    assert_eq!(compared["fields"][1]["status"], "Edition only");
    assert_eq!(compared["fields"][2]["status"], "Match");
    for selection in [
        r#"{"kind":"source","source":1,"position":0}"#,
        r#"{"kind":"source","source":0,"position":1}"#,
        r#"{"kind":"local","position":0}"#, // The current Instance no longer has this ISBN.
        r#"{"kind":"local","position":1}"#,
        r#"{"kind":"local","position":0,"title":"Forged"}"#,
    ] {
        assert_eq!(
            send(&app, post(&first, selection)).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(books.0.load(Ordering::Relaxed), 1);
    let other = signed_in(&app).await;
    let other_token = page_token(&app, &other).await;
    for (request, expected) in [
        (
            post_json(&first, Some(&cookie), None, SOURCE),
            StatusCode::FORBIDDEN,
        ),
        (
            post_json(&first, Some(&other), Some(&other_token), SOURCE),
            StatusCode::CONFLICT,
        ),
        (
            post(&first, &" ".repeat(257)),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        assert_eq!(send(&app, request).await.status(), expected);
    }
    let second = url(&json(send(&app, check()).await).await);
    assert_ne!(first, second);
    assert_eq!(
        send(&app, post(&first, SOURCE)).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(&app, post(&second, SOURCE)).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        send(&app, post(&format!("{ROOT}/{id}/descartar"), ""))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, post(&second, SOURCE)).await.status(),
        StatusCode::CONFLICT
    );
    assert!(editor.0.lock().unwrap().is_empty());
}

#[derive(Default)]
struct ReviewStore {
    reads: AtomicUsize,
    writes: AtomicUsize,
    dispatched: std::sync::Mutex<Vec<Confirmation>>,
}
impl CaptureCatalog for ReviewStore {
    fn isbn_candidates(&self, _: &str) -> Result<LocalCandidates, CatalogReadError> {
        Ok(LocalCandidates::default())
    }
}
impl CaptureMatches for ReviewStore {
    fn capture_matches(&self, keys: &FinalIsbns) -> Result<MatchSnapshot, CatalogReadError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        if keys.keys() == ["9780140328721"] {
            return Err(CatalogReadError("unavailable".into()));
        }
        let mut candidates = Vec::new();
        if keys.keys() == ["9780306406157"] {
            candidates.push(ReviewedMatch {
                instance: InstanceId(15),
                instance_revision: 2,
                work: WorkId(8),
                work_revision: 3,
                title: "Other edition".into(),
            });
        }
        Ok(MatchSnapshot {
            isbns: keys.clone(),
            candidates,
            truncated: keys.keys() == ["9788535910667"],
        })
    }
}
impl CaptureWriter for ReviewStore {
    fn dispatch(&self, _: StaffId, command: &Confirmation) -> Result<CreatedFamily, DispatchError> {
        self.writes.fetch_add(1, Ordering::Relaxed);
        self.dispatched.lock().unwrap().push(command.clone());
        Err(DispatchError::Unavailable)
    }
}

fn review_app() -> (Router, Arc<ReviewStore>, Arc<Books>) {
    let books = Arc::new(Books(AtomicUsize::new(0)));
    let store = Arc::new(ReviewStore::default());
    let app = router(
        state(Arc::new(common::Editor::default()))
            .with_draft_sources(Arc::clone(&books) as _)
            .with_capture_photo_review([1; 16], Arc::clone(&store), |_, _| async {
                Ok(CaptureFields {
                    work_title: Some("Photograph".into()),
                    isbns: vec!["85-359-1066-2".into()],
                    ..Default::default()
                })
            }),
    );
    (app, store, books)
}

#[tokio::test]
async fn field_preview_requires_the_current_comparison_and_an_explicit_duplicate_decision() {
    let (app, store, books) = review_app();
    let cookie = signed_in(&app).await;
    let token = page_token(&app, &cookie).await;
    let post = |url: &str, input: &str| post_json(url, Some(&cookie), Some(&token), input);
    let reading = upload(&app, &cookie, &token).await;
    let id = reading["id"].as_str().unwrap();
    let page = json(send(&app, post(&format!("{ROOT}/{id}/isbn/0"), "")).await).await;
    let select = || {
        post(
            &format!("{ROOT}/{}/comparar", page["page"].as_str().unwrap()),
            SOURCE,
        )
    };
    let compared = json(send(&app, select()).await).await;
    assert!(compared["comparison"].is_string());
    assert!(compared.get("suggest").is_none());
    let disabled = format!(
        "{ROOT}/{}/sugerir",
        compared["comparison"].as_str().unwrap()
    );
    assert_eq!(
        send(&app, post(&disabled, "")).await.status(),
        StatusCode::NOT_FOUND
    );

    let preview = |view: &Value| format!("{ROOT}/{}/previa", view["comparison"].as_str().unwrap());
    let first = preview(&compared);
    let url = preview(&json(send(&app, select()).await).await);
    let choices = r#"{"choose":{"title":"edition","contributions":{"replace":[["family","North"],["person","Alice"]]},"isbns":{"replace":["0-306-40615-2"]},"edition":"omit","place":"omit","publisher":"omit","date":"omit","extent":"omit","series":"omit","languages":"omit"}}"#;
    let another = signed_in(&app).await;
    let other = page_token(&app, &another).await;
    for (request, status) in [
        (post(&first, choices), StatusCode::CONFLICT),
        (
            post_json(&url, Some(&cookie), None, choices),
            StatusCode::FORBIDDEN,
        ),
        (
            post_json(&url, Some(&another), Some(&other), choices),
            StatusCode::CONFLICT,
        ),
        (
            post(&url, &" ".repeat(16385)),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        assert_eq!(send(&app, request).await.status(), status);
    }
    for bad in [
        choices.replace(r#""title":"edition""#, r#""title":"omit""#),
        // A decision that is missing is not a decision to leave out.
        choices.replace(r#","languages":"omit""#, ""),
        choices.replace(r#""publisher":"omit""#, r#""publisher":{"replace":" "}"#),
        choices.replace(r#""languages":"omit""#, r#""languages":{"replace":["PT"]}"#),
        choices.replace("family", "forged"),
        choices.replace("0-306-40615-2", "invalid"),
        choices.replace(
            r#""title":"edition""#,
            r#""title":"edition","title":"photograph""#,
        ),
        choices.replace(r#"["family","North"],["person","Alice"]"#, ""),
        choices.replace("title", "ticket"),
    ] {
        assert_eq!(
            send(&app, post(&url, &bad)).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(store.reads.load(Ordering::Relaxed), 0);
    let first = json(send(&app, post(&url, choices)).await).await;
    assert_eq!(first["matches"][0]["title"], "Other edition");
    assert!(first.get("url").is_none());
    let accept = |m: &Value| {
        post(
            &url,
            &serde_json::json!({"distinct":m["decision"]}).to_string(),
        )
    };
    let matches = json(send(&app, post(&url, choices)).await).await;
    assert_eq!(
        send(&app, accept(&first)).await.status(),
        StatusCode::CONFLICT
    );
    let ready = json(send(&app, accept(&matches)).await).await;
    assert_eq!(
        send(&app, accept(&matches)).await.status(),
        StatusCode::CONFLICT
    );
    check_review(&app, &cookie, &token, &ready).await;
    assert_eq!(store.reads.load(Ordering::Relaxed), 2);
    assert_eq!(store.writes.load(Ordering::Relaxed), 0);
    assert_eq!(books.0.load(Ordering::Relaxed), 1);
}

async fn check_review(app: &Router, cookie: &str, token: &str, ready: &Value) {
    let mut resume = get(ROOT, Some(cookie), None);
    resume
        .headers_mut()
        .insert("x-elzevir-csrf", token.parse().unwrap());
    assert_eq!(json(send(app, resume).await).await, *ready);
    let path = ready["url"].as_str().unwrap();
    let response = send(app, get(path, Some(cookie), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body(response).await;
    for label in [
        "Dom Casmurro",
        "sru:Exemplo",
        "Entered by staff",
        "Other edition",
        "name=\"distinct\"",
    ] {
        assert!(html.contains(label), "{label}");
    }
    assert!(html.find("North (family)").unwrap() < html.find("Alice (person)").unwrap());
}

#[tokio::test]
async fn incomplete_matches_block_a_preview_but_omission_uses_the_final_empty_set() {
    let (app, store, _) = review_app();
    let cookie = signed_in(&app).await;
    let csrf = page_token(&app, &cookie).await;
    let post = |key: &Value, suffix: &str, input: &str| {
        post_json(
            &format!("{ROOT}/{}/{suffix}", key.as_str().unwrap()),
            Some(&cookie),
            Some(&csrf),
            input,
        )
    };
    let reading = upload(&app, &cookie, &csrf).await;
    let page = json(send(&app, post(&reading["id"], "isbn/0", "")).await).await;
    let view = json(send(&app, post(&page["page"], "comparar", SOURCE)).await).await;
    let choose = |isbns: Value| {
        let input = serde_json::json!({
            "choose": {"title": "photograph", "contributions": "omit", "isbns": isbns,
                "edition": "omit", "place": "omit", "publisher": "omit", "date": "omit",
                "extent": "omit", "series": "omit", "languages": "omit"}
        });
        post(&view["comparison"], "previa", &input.to_string())
    };
    for (values, status) in [
        (
            serde_json::json!({"replace":["9780140328721"]}),
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (
            serde_json::json!("photograph"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        assert_eq!(send(&app, choose(values)).await.status(), status);
    }
    let ready = json(send(&app, choose(serde_json::json!("omit"))).await).await;
    let path = ready["url"].as_str().unwrap();
    let html = body(send(&app, get(path, Some(&cookie), None)).await).await;
    assert!(html.contains("Photograph") && html.contains("Omitted"));
    assert!(!html.contains("name=\"distinct\""));
    assert_eq!(store.reads.load(Ordering::Relaxed), 3);
    assert_eq!(store.writes.load(Ordering::Relaxed), 0);
}

mod gaps;
mod wider;
