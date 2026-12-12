// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_app::capture_lookup::{CaptureCatalog, LocalCandidate, LocalCandidates};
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
    fn sources(&self) -> Vec<String> {
        Sources.sources()
    }

    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Sources.search(query, page)
    }

    fn search_one(&self, index: usize, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        Sources.search_one(index, query, page)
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
    let upload = Request::post(ROOT)
        .header(header::COOKIE, &cookie)
        .header("x-elzevir-csrf", &token)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=b")
        .body(Body::from(&b"--b\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"a.jpg\"\r\n\r\n\xff\xd8\xfftest\r\n--b--\r\n"[..])).unwrap();
    let reading = json(send(&app, upload).await).await;
    let id = reading["id"].as_str().unwrap();
    let post = |url: &str, input: &str| post_json(url, Some(&cookie), Some(&token), input);
    let check = || post(&format!("{ROOT}/{id}/isbn/0"), "");
    let found = json(send(&app, check()).await).await;
    assert_eq!(found["sources"][0]["records"][0]["selectable"], true);
    let url = |page: &Value| format!("{ROOT}/{}/comparar", page["page"].as_str().unwrap());
    let first = url(&found);
    let compared = json(send(&app, post(&first, SOURCE)).await).await;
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
