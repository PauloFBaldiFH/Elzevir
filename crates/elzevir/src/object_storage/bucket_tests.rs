// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, Method, Uri},
    routing::any,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

fn target(endpoint: &str, bucket: &str, region: &str) -> Target {
    Target {
        endpoint: endpoint.into(),
        username: "key-id".into(),
        bucket: Some(Bucket::new(bucket, region)),
        google: None,
        copy_daily_backups: false,
        large_daily_backups: false,
    }
}

#[test]
fn a_bucket_address_is_read_as_each_service_shows_it() {
    let r2 = "https://0123abcd.r2.cloudflarestorage.com";
    let plain = target(r2, "library-backups", "");
    plain.validate().unwrap();
    // R2 shows the bucket at the end of the address. It is the same folder.
    let shown = target(&format!("{r2}/library-backups"), " /library-backups/ ", "");
    shown.validate().unwrap();
    assert_eq!(shown.binding(), plain.binding());
    assert_eq!(
        plain.label(),
        "library-backups · https://0123abcd.r2.cloudflarestorage.com"
    );
    let inside = target(r2, "library-backups/elzevir/daily", "");
    inside.validate().unwrap();
    assert_ne!(inside.binding(), plain.binding());
    // A WebDAV folder keeps the identity its receipts already carry.
    let webdav = Target {
        bucket: None,
        ..target(r2, "library-backups", "")
    };
    assert_eq!(webdav.binding(), hash(format!("{r2}\nkey-id").as_bytes()));

    for (endpoint, bucket, region) in [
        ("http://s3.example.org", "library-backups", ""),
        ("https://s3.example.org/another", "library-backups", ""),
        ("https://key:secret@s3.example.org", "library-backups", ""),
        ("https://s3.example.org", "", ""),
        ("https://s3.example.org", "Library Backups", ""),
        ("https://s3.example.org", "library-backups/../other", ""),
        ("https://s3.example.org", "library-backups/a//twice", ""),
        ("https://s3.example.org", "library-backups", "us east"),
    ] {
        assert!(
            target(endpoint, bucket, region).validate().is_err(),
            "{endpoint} {bucket} {region}"
        );
    }
}

#[test]
fn old_settings_without_a_bucket_still_open() {
    let old: Target =
        serde_json::from_str(r#"{"endpoint":"https://example.org","username":"library"}"#).unwrap();
    assert!(old.bucket.is_none());
    assert!(!serde_json::to_string(&old).unwrap().contains("bucket"));
}

/// What a local service did with each request.
#[derive(Default)]
struct Service {
    objects: BTreeMap<String, Bytes>,
    requests: Vec<(Method, String, Option<String>)>,
    /// Answers 501 to a conditional PUT, as services without the condition do.
    unconditional: bool,
    refused: bool,
}

fn answer(
    state: &Mutex<Service>,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: Bytes,
) -> (StatusCode, [(&'static str, String); 1], Bytes) {
    let mut service = state.lock().unwrap();
    let header = |name: &str| headers.get(name).map(|v| v.to_str().unwrap().to_owned());
    let path = uri.path().to_owned();
    let condition = header("if-none-match");
    service
        .requests
        .push((method.clone(), path.clone(), condition.clone()));
    let signed = header("authorization").unwrap_or_default();
    let reply = |status, body: Bytes| (status, [("etag", "\"fixture\"".to_owned())], body);
    if service.refused || !signed.contains("Credential=key-id/") {
        return reply(StatusCode::FORBIDDEN, Bytes::new());
    }
    assert!(signed.contains("/us-east-1/s3/aws4_request"), "{signed}");
    match *method {
        Method::PUT if condition.is_some() && service.unconditional => {
            reply(StatusCode::NOT_IMPLEMENTED, Bytes::new())
        }
        Method::PUT if condition.is_some() && service.objects.contains_key(&path) => {
            reply(StatusCode::PRECONDITION_FAILED, Bytes::new())
        }
        Method::PUT => {
            service.objects.insert(path, body);
            reply(StatusCode::OK, Bytes::new())
        }
        Method::GET if uri.query().is_some_and(|q| q.contains("list-type=2")) => {
            if path.trim_end_matches('/') != "/library-backups" {
                return reply(
                    StatusCode::NOT_FOUND,
                    Bytes::from_static(b"<Error><Code>NoSuchBucket</Code></Error>"),
                );
            }
            reply(
                StatusCode::OK,
                Bytes::from_static(
                    b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
                ),
            )
        }
        _ => service.objects.get(&path).cloned().map_or_else(
            || reply(StatusCode::NOT_FOUND, Bytes::new()),
            |body| reply(StatusCode::OK, body),
        ),
    }
}

async fn serve() -> (Arc<Mutex<Service>>, String) {
    let state = Arc::new(Mutex::new(Service::default()));
    let shared = Arc::clone(&state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(any(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            std::future::ready(answer(&shared, &method, &uri, &headers, body))
        },
    ));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (state, endpoint)
}

fn operator(endpoint: &str, bucket: &str) -> Operator {
    drop(rustls::crypto::ring::default_provider().install_default());
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let service = Bucket::new(bucket, "").service(endpoint, "key-id", "fictional-secret");
    let op = Operator::new(service).unwrap();
    let ctx = op.context().with_http_transport(HttpTransporter::new(
        opendal_http_transport_reqwest::ReqwestTransport::new(client),
    ));
    op.with_context(ctx)
}

#[tokio::test]
async fn a_copy_stays_in_the_chosen_folder_and_is_never_replaced() {
    let (state, endpoint) = serve().await;
    let op = operator(&endpoint, "library-backups/elzevir");
    let bytes = b"managed archive".to_vec();
    let digest = hash(&bytes);
    put(&op, bytes.clone(), &digest).await.unwrap();
    put(&op, bytes.clone(), &digest).await.unwrap();
    let object = format!("/library-backups/elzevir/{digest}");
    {
        let service = state.lock().unwrap();
        assert_eq!(service.objects.keys().collect::<Vec<_>>(), [&object]);
        let uploads: Vec<_> = service
            .requests
            .iter()
            .filter(|(method, ..)| *method == Method::PUT)
            .collect();
        assert_eq!(uploads.len(), 1);
        assert_eq!(uploads[0].2.as_deref(), Some("*"));
    }
    // Another writer took the name with other bytes: kept as it is, and not confirmed.
    let other = Bytes::from_static(b"another writer");
    state
        .lock()
        .unwrap()
        .objects
        .insert(object.clone(), other.clone());
    assert_eq!(bucket::write_new(&op, &digest, bytes.clone()).await, Ok(()));
    assert_eq!(
        put(&op, bytes, &digest).await.unwrap_err(),
        damaged(&digest)
    );
    assert_eq!(state.lock().unwrap().objects[&object], other);
}

#[tokio::test]
async fn a_service_without_conditional_writes_still_receives_the_copy_once() {
    let (state, endpoint) = serve().await;
    state.lock().unwrap().unconditional = true;
    let op = operator(&endpoint, "library-backups");
    let bytes = b"managed archive".to_vec();
    let digest = hash(&bytes);
    put(&op, bytes.clone(), &digest).await.unwrap();
    put(&op, bytes, &digest).await.unwrap();
    let service = state.lock().unwrap();
    let uploads: Vec<_> = service
        .requests
        .iter()
        .filter(|(method, ..)| *method == Method::PUT)
        .map(|(.., condition)| condition.is_some())
        .collect();
    assert_eq!(uploads, [true, false]);
}

#[tokio::test]
async fn setup_finds_a_wrong_bucket_or_a_refused_key() {
    let (state, endpoint) = serve().await;
    bucket::check(&operator(&endpoint, "library-backups"))
        .await
        .unwrap();
    assert_eq!(
        bucket::check(&operator(&endpoint, "missing-bucket"))
            .await
            .unwrap_err(),
        MISSING
    );
    state.lock().unwrap().refused = true;
    assert_eq!(
        bucket::check(&operator(&endpoint, "library-backups"))
            .await
            .unwrap_err(),
        DENIED
    );
    // Reading the folder never writes in it.
    assert!(
        state
            .lock()
            .unwrap()
            .requests
            .iter()
            .all(|(method, ..)| *method == Method::GET)
    );
}
